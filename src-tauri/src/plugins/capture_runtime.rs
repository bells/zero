use std::collections::HashMap;
use std::io::{Cursor, Write};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use image::{ExtendedColorType, ImageEncoder, ImageFormat, ImageReader, Limits, RgbaImage};
use serde::Serialize;
use serde_json::{json, Value};
use tauri::{
    http::{header, HeaderValue, Request, Response},
    AppHandle, Manager, WebviewWindow, Wry,
};

use super::protocol::{
    CaptureExportAction, PluginError, PluginMethod, PluginRequest, ScreenRegion,
    ScreenStartCaptureOcrInput,
};
use super::registry::{atomic_replace_file, PluginRegistryState};
use super::session::{error, SessionOwner};
use super::web_assets::{response, WebSessions};
use super::web_runtime::{owner_from_registry, with_live_capability};
use crate::services::ocr::{OcrError, OcrPageResult, OcrRect, OcrState};

const CAPABILITY: &str = "screen.capture";
pub(crate) const CAPTURE_PATH_PREFIX: &str = "/__zero_capture/";
pub(crate) const PIN_PATH_PREFIX: &str = "/__zero_pin/";
pub(crate) const PIN_LABEL_PREFIX: &str = "plugin-pin-";
pub(crate) const MAX_CAPTURE_BYTES: usize = 32 * 1024 * 1024;
const MAX_PIXELS: u64 = 40_000_000;
const MAX_AXIS: u32 = 16_384;
const MAX_CAPTURE_VIEWS: usize = 4;
const CAPTURE_TTL: Duration = Duration::from_secs(10 * 60);
const EXPORT_TTL: Duration = Duration::from_secs(30);
// A pinned image is an independent native window. Bound how many exist and
// how many edited pixels stay in memory.
const MAX_PIN_WINDOWS: usize = 16;
const MAX_PIN_BYTES: usize = 128 * 1024 * 1024;
const PIN_TITLEBAR_HEIGHT: f64 = 30.0;
const PIN_HTML: &str = include_str!("pin/index.html");
const PIN_STYLE: &str = include_str!("pin/style.css");
const PIN_SCRIPT: &str = include_str!("pin/pin.js");
const OCR_TTL: Duration = Duration::from_secs(10 * 60);
const OCR_DEADLINE: Duration = Duration::from_secs(30);
// Recognition results must fit one Bridge response, with room to spare.
const MAX_OCR_RESPONSE_BYTES: usize = 512 * 1024;
const MAX_OCR_TEXT_BYTES: usize = 64 * 1024;

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGPreflightScreenCaptureAccess() -> bool;
    fn CGRequestScreenCaptureAccess() -> bool;
}

#[derive(Default)]
pub(crate) struct CaptureState {
    assets: Mutex<HashMap<String, ViewCapture>>,
    capturing: AtomicBool,
    exporting: AtomicBool,
    pins: Mutex<HashMap<String, Pin>>,
    ocr: Mutex<HashMap<String, CaptureOcrJob>>,
}

struct ViewCapture {
    id: String,
    width: u32,
    height: u32,
    png: Arc<[u8]>,
    expires_at: Instant,
    export: Option<ExportLease>,
    expiration_task: Option<tauri::async_runtime::JoinHandle<()>>,
}

impl Drop for ViewCapture {
    fn drop(&mut self) {
        if let Some(task) = &self.expiration_task {
            task.abort();
        }
    }
}

/// Edited pixels shown in their own always-on-top window. Keyed by that
/// window's label; it outlives the view that pinned it, but not its package.
struct Pin {
    id: String,
    png: Arc<[u8]>,
    owner: SessionOwner,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
enum OcrStatus {
    Recognizing,
    Completed,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct OcrSnapshot {
    job_id: String,
    revision: u64,
    status: OcrStatus,
    result: Option<OcrPageResult>,
    error: Option<OcrError>,
    expires_at_ms: u64,
}

/// One recognition job per view. Dropping it cancels native work and forgets
/// the recognized text.
struct CaptureOcrJob {
    snapshot: OcrSnapshot,
    owner: SessionOwner,
    cancel: Arc<AtomicBool>,
    expiration_task: Option<tauri::async_runtime::JoinHandle<()>>,
}

impl Drop for CaptureOcrJob {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
        if let Some(task) = &self.expiration_task {
            task.abort();
        }
    }
}

struct ExportLease {
    id: String,
    action: CaptureExportAction,
    expires_at: Instant,
}

struct ExportClaim {
    capture_id: String,
    action: CaptureExportAction,
    width: u32,
    height: u32,
}

struct Permit<'a>(&'a AtomicBool);

impl Drop for Permit<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

fn permit(flag: &AtomicBool) -> Result<Permit<'_>, PluginError> {
    flag.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .map_err(|_| PluginError {
            retryable: true,
            ..error("screen.busy")
        })?;
    Ok(Permit(flag))
}

impl CaptureState {
    pub(crate) fn close_window(&self, caller: &str) {
        if let Ok(mut views) = self.assets.lock() {
            views.remove(caller);
        }
        if let Ok(mut pins) = self.pins.lock() {
            pins.remove(caller);
        }
        if let Ok(mut jobs) = self.ocr.lock() {
            jobs.remove(caller);
        }
    }

    fn clear_capture(&self, caller: &str, capture_id: &str) -> Result<bool, PluginError> {
        let mut views = self.assets.lock().map_err(|_| error("screen.state"))?;
        if views
            .get(caller)
            .is_some_and(|asset| asset.id != capture_id)
        {
            return Ok(false);
        }
        views.remove(caller);
        Ok(true)
    }

    fn clear_expired(&self, owner_window: &WebviewWindow, id: &str) {
        if let Ok(mut views) = self.assets.lock() {
            let caller = owner_window.label();
            if views.get(caller).is_some_and(|asset| asset.id == id) {
                let _ = owner_window.set_always_on_top(false);
                views.remove(caller);
            }
        }
    }

    fn publish(
        &self,
        caller: &str,
        capture: ViewCapture,
        now: Instant,
    ) -> Result<Value, PluginError> {
        let mut views = self.assets.lock().map_err(|_| error("screen.state"))?;
        views.retain(|_, asset| asset.expires_at > now);
        if views.len() >= MAX_CAPTURE_VIEWS && !views.contains_key(caller) {
            return Err(error("screen.captureLimit"));
        }
        let result = json!({
            "captureId": capture.id,
            "width": capture.width,
            "height": capture.height,
            "url": format!("{CAPTURE_PATH_PREFIX}{}", capture.id),
        });
        views.insert(caller.to_owned(), capture);
        Ok(result)
    }

    fn with_capture<T>(
        &self,
        caller: &str,
        id: &str,
        now: Instant,
        use_asset: impl FnOnce(&mut ViewCapture) -> Result<T, PluginError>,
    ) -> Result<T, PluginError> {
        let mut views = self.assets.lock().map_err(|_| error("screen.state"))?;
        views.retain(|_, asset| asset.expires_at > now);
        let asset = views
            .get_mut(caller)
            .filter(|asset| asset.id == id)
            .ok_or_else(|| error("screen.captureExpired"))?;
        use_asset(asset)
    }

    /// Clones the retained source PNG without holding the capture table
    /// during decoding or recognition.
    fn capture_png(
        &self,
        caller: &str,
        id: &str,
        now: Instant,
    ) -> Result<(Arc<[u8]>, u32, u32), PluginError> {
        self.with_capture(caller, id, now, |asset| {
            Ok((Arc::clone(&asset.png), asset.width, asset.height))
        })
    }

    fn prepare(
        &self,
        caller: &str,
        capture_id: &str,
        action: CaptureExportAction,
        now: Instant,
    ) -> Result<Value, PluginError> {
        self.with_capture(caller, capture_id, now, |asset| {
            let id = opaque_id()?;
            let value = json!({"leaseId": id, "maxBytes": MAX_CAPTURE_BYTES});
            asset.export = Some(ExportLease {
                id,
                action,
                expires_at: now + EXPORT_TTL,
            });
            Ok(value)
        })
    }

    fn redeem(
        &self,
        caller: &str,
        lease_id: &str,
        now: Instant,
    ) -> Result<ExportClaim, PluginError> {
        let mut views = self.assets.lock().map_err(|_| error("screen.state"))?;
        views.retain(|_, asset| asset.expires_at > now);
        let asset = views
            .get_mut(caller)
            .ok_or_else(|| error("screen.leaseExpired"))?;
        let lease = asset
            .export
            .take_if(|lease| lease.id == lease_id)
            .filter(|lease| lease.expires_at > now)
            .ok_or_else(|| error("screen.leaseExpired"))?;
        Ok(ExportClaim {
            capture_id: asset.id.clone(),
            action: lease.action,
            width: asset.width,
            height: asset.height,
        })
    }

    fn insert_pin(&self, pin: Pin) -> Result<(), PluginError> {
        let label = pin_label(&pin.id);
        let mut pins = self.pins.lock().map_err(|_| error("screen.state"))?;
        let retained: usize = pins.values().map(|pin| pin.png.len()).sum();
        if !pins.contains_key(&label)
            && (pins.len() >= MAX_PIN_WINDOWS
                || retained.saturating_add(pin.png.len()) > MAX_PIN_BYTES)
        {
            return Err(error("screen.pinLimit"));
        }
        pins.insert(label, pin);
        Ok(())
    }

    fn pin_png(&self, caller: &str, id: &str) -> Result<Arc<[u8]>, PluginError> {
        self.pins
            .lock()
            .map_err(|_| error("screen.state"))?
            .get(caller)
            .filter(|pin| pin.id == id)
            .map(|pin| Arc::clone(&pin.png))
            .ok_or_else(|| error("screen.captureExpired"))
    }

    fn remove_pin(&self, label: &str) -> bool {
        self.pins
            .lock()
            .map_or(false, |mut pins| pins.remove(label).is_some())
    }

    /// Forgets the package's pinned images and returns their window labels.
    fn revoke_pins(&self, plugin: &str) -> Vec<String> {
        self.pins
            .lock()
            .map(|mut pins| {
                let owned: Vec<String> = pins
                    .iter()
                    .filter(|(_, pin)| pin.owner.plugin_id == plugin)
                    .map(|(label, _)| label.clone())
                    .collect();
                for label in &owned {
                    pins.remove(label);
                }
                owned
            })
            .unwrap_or_default()
    }

    fn revoke_ocr(&self, plugin: &str) {
        if let Ok(mut jobs) = self.ocr.lock() {
            jobs.retain(|_, job| job.owner.plugin_id != plugin);
        }
    }

    fn start_ocr(&self, caller: &str, owner: SessionOwner, job_id: String) -> Arc<AtomicBool> {
        let cancel = Arc::new(AtomicBool::new(false));
        let job = CaptureOcrJob {
            snapshot: OcrSnapshot {
                job_id,
                revision: 1,
                status: OcrStatus::Recognizing,
                result: None,
                error: None,
                expires_at_ms: now_ms() + OCR_TTL.as_millis() as u64,
            },
            owner,
            cancel: Arc::clone(&cancel),
            expiration_task: None,
        };
        // Inserting replaces, and thereby cancels, the view's previous job.
        if let Ok(mut jobs) = self.ocr.lock() {
            jobs.insert(caller.to_owned(), job);
        }
        cancel
    }

    fn complete_ocr(&self, caller: &str, job_id: &str, result: Result<OcrPageResult, OcrError>) {
        let Ok(mut jobs) = self.ocr.lock() else {
            return;
        };
        let Some(job) = jobs.get_mut(caller).filter(|job| {
            job.snapshot.job_id == job_id && job.snapshot.status == OcrStatus::Recognizing
        }) else {
            // A replaced, cancelled or cleared job never publishes late text.
            return;
        };
        job.snapshot.revision += 1;
        match result {
            Ok(result)
                if serde_json::to_vec(&result)
                    .map_or(false, |bytes| bytes.len() <= MAX_OCR_RESPONSE_BYTES) =>
            {
                job.snapshot.status = OcrStatus::Completed;
                job.snapshot.result = Some(result);
            }
            Ok(_) => {
                job.snapshot.status = OcrStatus::Failed;
                job.snapshot.error = Some(OcrError::ResourceLimit);
            }
            Err(error) => {
                job.snapshot.status = OcrStatus::Failed;
                job.snapshot.error = Some(error);
            }
        }
    }

    fn ocr_snapshot(&self, caller: &str, job_id: &str) -> Option<OcrSnapshot> {
        let mut jobs = self.ocr.lock().ok()?;
        if jobs
            .get(caller)
            .is_some_and(|job| job.snapshot.expires_at_ms <= now_ms())
        {
            jobs.remove(caller);
        }
        jobs.get(caller)
            .filter(|job| job.snapshot.job_id == job_id)
            .map(|job| job.snapshot.clone())
    }

    fn cancel_ocr(&self, caller: &str, job_id: &str) {
        if let Ok(mut jobs) = self.ocr.lock() {
            if let Some(job) = jobs.get_mut(caller).filter(|job| {
                job.snapshot.job_id == job_id && job.snapshot.status == OcrStatus::Recognizing
            }) {
                job.cancel.store(true, Ordering::Release);
                job.snapshot.status = OcrStatus::Cancelled;
                job.snapshot.revision += 1;
            }
        }
    }

    fn clear_ocr(&self, caller: &str, job_id: &str) {
        if let Ok(mut jobs) = self.ocr.lock() {
            if jobs
                .get(caller)
                .is_some_and(|job| job.snapshot.job_id == job_id)
            {
                jobs.remove(caller);
            }
        }
    }
}

/// Drops every pin and recognition job a revoked package generation still
/// owns, destroying the pin windows. Called for disable, update and uninstall.
pub(crate) fn revoke_plugin(app: &AppHandle, plugin: &str) {
    let state = app.state::<CaptureState>();
    state.revoke_ocr(plugin);
    for label in state.revoke_pins(plugin) {
        if let Some(window) = app.get_webview_window(&label) {
            let _ = crate::services::surface_activity::destroy_surface(&window);
        }
    }
}

pub(crate) fn shutdown(state: &CaptureState) {
    if let Ok(mut pins) = state.pins.lock() {
        pins.clear();
    }
    if let Ok(mut jobs) = state.ocr.lock() {
        jobs.clear();
    }
    if let Ok(mut views) = state.assets.lock() {
        views.clear();
    }
}

pub(crate) fn dispatch(
    app: &AppHandle,
    caller: &str,
    request: &PluginRequest,
    method: PluginMethod,
) -> Result<Value, PluginError> {
    let state = app.state::<CaptureState>();
    match method {
        PluginMethod::ScreenCaptureDisplay(_) => capture_display(app, caller, request, &state),
        PluginMethod::ScreenReleaseCapture(input) => {
            let owner_window = window(app, caller)?;
            with_live_capability(app, caller, request, CAPABILITY, |sessions| {
                if state.clear_capture(caller, &input.capture_id)? {
                    owner_window
                        .set_always_on_top(false)
                        .map_err(|_| error("screen.pinFailed"))?;
                }
                sessions.finish(caller, request, Instant::now())?;
                Ok(Value::Null)
            })
        }
        PluginMethod::ScreenPrepareCaptureExport(input) => {
            with_live_capability(app, caller, request, CAPABILITY, |sessions| {
                let value =
                    state.prepare(caller, &input.capture_id, input.action, Instant::now())?;
                sessions.finish(caller, request, Instant::now())?;
                Ok(value)
            })
        }
        PluginMethod::ScreenSetCapturePinned(input) => {
            let owner_window = window(app, caller)?;
            with_live_capability(app, caller, request, CAPABILITY, |sessions| {
                if input.pinned {
                    state.with_capture(caller, &input.capture_id, Instant::now(), |_| Ok(()))?;
                }
                owner_window
                    .set_always_on_top(input.pinned)
                    .map_err(|_| error("screen.pinFailed"))?;
                sessions.finish(caller, request, Instant::now())?;
                Ok(Value::Null)
            })
        }
        PluginMethod::ScreenOcrCapability(_) => {
            // The native language probe does not depend on the session; keep
            // it out of the registry and session locks.
            let value = serde_json::to_value(crate::services::ocr::capability())
                .map_err(|_| error("response.invalid"))?;
            with_live_capability(app, caller, request, CAPABILITY, |sessions| {
                sessions.finish(caller, request, Instant::now())?;
                Ok(value)
            })
        }
        PluginMethod::ScreenStartCaptureOcr(input) => start_ocr(app, caller, request, input),
        PluginMethod::ScreenCaptureOcrStatus(input) => {
            with_live_capability(app, caller, request, CAPABILITY, |sessions| {
                let value = serde_json::to_value(state.ocr_snapshot(caller, &input.job_id))
                    .map_err(|_| error("response.invalid"))?;
                sessions.finish(caller, request, Instant::now())?;
                Ok(value)
            })
        }
        PluginMethod::ScreenCancelCaptureOcr(input) => {
            with_live_capability(app, caller, request, CAPABILITY, |sessions| {
                state.cancel_ocr(caller, &input.job_id);
                sessions.finish(caller, request, Instant::now())?;
                Ok(Value::Null)
            })
        }
        PluginMethod::ScreenClearCaptureOcr(input) => {
            with_live_capability(app, caller, request, CAPABILITY, |sessions| {
                state.clear_ocr(caller, &input.job_id);
                sessions.finish(caller, request, Instant::now())?;
                Ok(Value::Null)
            })
        }
        PluginMethod::ScreenCopyCaptureText(input) => copy_text(app, caller, request, &input.text),
        _ => Err(error("request.invalid")),
    }
}

fn opaque_id() -> Result<String, PluginError> {
    let mut bytes = [0_u8; 32];
    getrandom::fill(&mut bytes).map_err(|_| error("screen.entropy"))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

fn hex_token(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or_default()
}

fn pin_label(id: &str) -> String {
    format!("{PIN_LABEL_PREFIX}{id}")
}

fn window(app: &AppHandle, caller: &str) -> Result<WebviewWindow, PluginError> {
    app.get_webview_window(caller)
        .ok_or_else(|| error("session.revoked"))
}

fn capture_display(
    app: &AppHandle,
    caller: &str,
    request: &PluginRequest,
    state: &CaptureState,
) -> Result<Value, PluginError> {
    with_live_capability(app, caller, request, CAPABILITY, |_| Ok(()))?;
    let _permit = permit(&state.capturing)?;
    let owner_window = window(app, caller)?;
    if !owner_window.is_focused().unwrap_or(false) {
        return Err(error("screen.focusRequired"));
    }
    if !unsafe { CGPreflightScreenCaptureAccess() } {
        // Request from the foreground app in response to launching the capture.
        if !unsafe { CGRequestScreenCaptureAccess() } {
            return Err(error("screen.permission"));
        }
    }
    with_live_capability(app, caller, request, CAPABILITY, |_| Ok(()))?;
    let monitor = xcap::Monitor::all()
        .map_err(|_| error("screen.displayUnavailable"))?
        .into_iter()
        .find(|monitor| monitor.is_primary().unwrap_or(false))
        .ok_or_else(|| error("screen.displayUnavailable"))?;
    crate::services::surface_activity::hide_surface(&owner_window)
        .map_err(|_| error("screen.hideFailed"))?;
    let captured = (|| {
        // Give WindowServer time to remove the tool surface from the composited frame.
        std::thread::sleep(Duration::from_millis(180));
        with_live_capability(app, caller, request, CAPABILITY, |_| Ok(()))?;
        monitor
            .capture_image()
            .map_err(|_| error("screen.captureFailed"))
    })();
    // A timed-out capture still restores its originating window; a revoked session does not.
    let sessions = app.state::<WebSessions>();
    let still_open = sessions.0.lock().is_ok_and(|sessions| {
        sessions
            .get(&request.session_id, caller, request.generation)
            .is_ok()
    });
    if still_open {
        crate::services::surface_activity::show_surface(&owner_window)
            .map_err(|_| error("screen.showFailed"))?;
        let _ = owner_window.set_focus();
    }
    let image = captured?;
    let (width, height) = image.dimensions();
    validate_dimensions(width, height)?;
    let png = encode_png(&image)?;
    publish_png(app, caller, request, png, width, height)
}

fn publish_png(
    app: &AppHandle,
    caller: &str,
    request: &PluginRequest,
    png: Vec<u8>,
    width: u32,
    height: u32,
) -> Result<Value, PluginError> {
    let state = app.state::<CaptureState>();
    let id = opaque_id()?;
    let expires_at = Instant::now() + CAPTURE_TTL;
    let (owner_app, owner_label, expiration_id) = (app.clone(), caller.to_owned(), id.clone());
    let expiration_task = tauri::async_runtime::spawn(async move {
        tokio::time::sleep_until(tokio::time::Instant::from_std(expires_at)).await;
        if let Some(owner_window) = owner_app.get_webview_window(&owner_label) {
            owner_app
                .state::<CaptureState>()
                .clear_expired(&owner_window, &expiration_id);
        }
    });
    let capture = ViewCapture {
        id,
        width,
        height,
        png: Arc::from(png.into_boxed_slice()),
        expires_at,
        export: None,
        expiration_task: Some(expiration_task),
    };
    with_live_capability(app, caller, request, CAPABILITY, |sessions| {
        let result = state.publish(caller, capture, Instant::now())?;
        sessions.finish(caller, request, Instant::now())?;
        Ok(result)
    })
}

fn validate_dimensions(width: u32, height: u32) -> Result<(), PluginError> {
    if width == 0
        || height == 0
        || width > MAX_AXIS
        || height > MAX_AXIS
        || u64::from(width) * u64::from(height) > MAX_PIXELS
    {
        return Err(error("screen.captureSize"));
    }
    Ok(())
}

struct PngBuffer {
    max: usize,
    bytes: Vec<u8>,
}

impl PngBuffer {
    fn new(max: usize) -> Self {
        Self {
            max,
            bytes: Vec::new(),
        }
    }
}

impl Write for PngBuffer {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if bytes.len() > self.max.saturating_sub(self.bytes.len()) {
            return Err(std::io::Error::other("PNG byte limit"));
        }
        self.bytes.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn encode_png(image: &RgbaImage) -> Result<Vec<u8>, PluginError> {
    let mut buffer = PngBuffer::new(MAX_CAPTURE_BYTES);
    image::codecs::png::PngEncoder::new(&mut buffer)
        .write_image(
            image.as_raw(),
            image.width(),
            image.height(),
            ExtendedColorType::Rgba8,
        )
        .map_err(|_| error("screen.pngEncode"))?;
    Ok(buffer.bytes)
}

fn decode_export(bytes: &[u8], claim: &ExportClaim) -> Result<RgbaImage, PluginError> {
    if bytes.len() > MAX_CAPTURE_BYTES || !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err(error("screen.invalidPng"));
    }
    let reader = ImageReader::with_format(Cursor::new(bytes), ImageFormat::Png);
    let (width, height) = reader
        .into_dimensions()
        .map_err(|_| error("screen.invalidPng"))?;
    validate_dimensions(width, height)?;
    if width > claim.width || height > claim.height {
        return Err(error("screen.captureSize"));
    }
    let mut limits = Limits::default();
    limits.max_image_width = Some(claim.width.min(MAX_AXIS));
    limits.max_image_height = Some(claim.height.min(MAX_AXIS));
    limits.max_alloc = Some(MAX_PIXELS * 8);
    let mut reader = ImageReader::with_format(Cursor::new(bytes), ImageFormat::Png);
    reader.limits(limits);
    reader
        .decode()
        .map(|image| image.into_rgba8())
        .map_err(|_| error("screen.invalidPng"))
}

pub(crate) fn upload(
    app: &AppHandle,
    caller: &str,
    request: &PluginRequest,
    lease_id: &str,
    bytes: Vec<u8>,
) -> Result<Value, PluginError> {
    let state = app.state::<CaptureState>();
    let _permit = permit(&state.exporting)?;
    let claim = with_live_capability(app, caller, request, CAPABILITY, |_| {
        state.redeem(caller, lease_id, Instant::now())
    })?;
    let image = decode_export(&bytes, &claim)?;
    let ensure_capture =
        || state.with_capture(caller, &claim.capture_id, Instant::now(), |_| Ok(()));
    let authorize = || with_live_capability(app, caller, request, CAPABILITY, |_| ensure_capture());
    let cancelled = match claim.action {
        CaptureExportAction::Copy => {
            drop(bytes);
            let image = tauri::image::Image::new(image.as_raw(), image.width(), image.height());
            with_live_capability(app, caller, request, CAPABILITY, |sessions| {
                ensure_capture()?;
                app.try_state::<tauri_plugin_clipboard_manager::Clipboard<Wry>>()
                    .ok_or_else(|| error("screen.clipboardUnavailable"))?
                    .write_image(&image)
                    .map_err(|_| error("screen.clipboardFailed"))?;
                sessions.finish(caller, request, Instant::now())
            })?;
            false
        }
        CaptureExportAction::Save => {
            drop(bytes);
            let png = encode_png(&image)?;
            drop(image);
            let result = super::media_runtime::export_with(
                &png,
                "zero-snap.png",
                "image/png",
                |name, extension| {
                    authorize()?;
                    let owner_window = window(app, caller)?;
                    Ok(tauri::async_runtime::block_on(
                        rfd::AsyncFileDialog::new()
                            .set_parent(&owner_window)
                            .set_file_name(name)
                            .add_filter("PNG", &[extension])
                            .save_file(),
                    )
                    .map(|file| file.path().to_path_buf()))
                },
                authorize,
                |source, target| {
                    with_live_capability(app, caller, request, CAPABILITY, |sessions| {
                        ensure_capture()?;
                        atomic_replace_file(source, target)
                            .map_err(|_| error("screen.saveFailed"))?;
                        sessions.finish(caller, request, Instant::now())
                    })
                    .map_err(|error| std::io::Error::other(error.code))
                },
            )?;
            let cancelled = result["cancelled"].as_bool().unwrap_or(true);
            if cancelled {
                with_live_capability(app, caller, request, CAPABILITY, |sessions| {
                    sessions.finish(caller, request, Instant::now())
                })?;
            }
            cancelled
        }
        CaptureExportAction::Pin => {
            let (width, height) = image.dimensions();
            drop(image);
            // The validated upload becomes the pinned image as-is.
            create_pin(
                app,
                caller,
                request,
                &claim.capture_id,
                &bytes,
                width,
                height,
            )?;
            false
        }
    };
    Ok(json!({"cancelled": cancelled}))
}

fn create_pin(
    app: &AppHandle,
    caller: &str,
    request: &PluginRequest,
    capture_id: &str,
    png: &[u8],
    width: u32,
    height: u32,
) -> Result<(), PluginError> {
    let state = app.state::<CaptureState>();
    let id = opaque_id()?;
    with_live_capability(app, caller, request, CAPABILITY, |sessions| {
        state.with_capture(caller, capture_id, Instant::now(), |_| Ok(()))?;
        let owner = sessions
            .get(&request.session_id, caller, request.generation)?
            .owner
            .clone();
        state.insert_pin(Pin {
            id: id.clone(),
            png: Arc::from(png),
            owner,
        })?;
        sessions.finish(caller, request, Instant::now())
    })?;
    let label = pin_label(&id);
    let url = format!("zero-plugin://{id}{PIN_PATH_PREFIX}index.html");
    let navigation_url = url.clone();
    // Window creation waits on the window thread; no registry, session or
    // capture lock is held while it runs.
    let built = tauri::WebviewWindowBuilder::new(
        app,
        &label,
        tauri::WebviewUrl::CustomProtocol(url.parse().map_err(|_| error("asset.url"))?),
    )
    .title("Pinned Image")
    .decorations(false)
    .resizable(false)
    .always_on_top(true)
    .skip_taskbar(false)
    .inner_size(f64::from(width), f64::from(height) + PIN_TITLEBAR_HEIGHT)
    .on_navigation(move |url| url.as_str() == navigation_url)
    .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny)
    .build();
    let window = match built {
        Ok(window) => window,
        Err(_) => {
            state.remove_pin(&label);
            return Err(error("screen.pinFailed"));
        }
    };
    let closed_app = app.clone();
    let closed_label = label.clone();
    window.on_window_event(move |event| {
        if matches!(event, tauri::WindowEvent::Destroyed) {
            closed_app
                .state::<CaptureState>()
                .close_window(&closed_label);
        }
    });
    // A revoke between admission and window creation already dropped the entry.
    if state.pin_png(&label, &id).is_err() {
        let _ = crate::services::surface_activity::destroy_surface(&window);
        return Err(error("session.revoked"));
    }
    fit_pin_window(&window, width, height);
    crate::services::surface_activity::show_surface(&window)
        .map_err(|_| error("screen.pinFailed"))?;
    Ok(())
}

/// Keeps a pinned image usable when its pixels are larger than the display.
fn fit_pin_window(window: &WebviewWindow, width: u32, height: u32) {
    let (Ok(Some(monitor)), Ok(scale)) = (window.current_monitor(), window.scale_factor()) else {
        return;
    };
    if scale <= 0.0 || width == 0 || height == 0 {
        return;
    }
    let logical = |pixels: u32| f64::from(pixels) / scale;
    let max_width = logical(monitor.size().width) * 0.9;
    let max_height = logical(monitor.size().height) * 0.9 - PIN_TITLEBAR_HEIGHT;
    let fit = (max_width / f64::from(width)).min(max_height / f64::from(height));
    if fit.is_finite() && fit > 0.0 && fit < 1.0 {
        let _ = window.set_size(tauri::LogicalSize::new(
            f64::from(width) * fit,
            f64::from(height) * fit + PIN_TITLEBAR_HEIGHT,
        ));
    }
}

/// Called by the pinned window's own close control. The pin survives a failed
/// destroy so the user can retry instead of losing the only way to close it.
pub(crate) fn close_pin(app: &AppHandle, label: &str) -> Result<(), PluginError> {
    let state = app.state::<CaptureState>();
    let known = state
        .pins
        .lock()
        .map(|pins| pins.contains_key(label))
        .unwrap_or(false);
    if !known {
        return Err(error("request.invalid"));
    }
    if let Some(window) = app.get_webview_window(label) {
        crate::services::surface_activity::destroy_surface(&window)
            .map_err(|_| error("screen.pinFailed"))?;
    }
    state.remove_pin(label);
    Ok(())
}

fn ocr_error(error: OcrError) -> PluginError {
    let name = serde_json::to_value(&error)
        .ok()
        .and_then(|value| value.as_str().map(str::to_owned))
        .unwrap_or_else(|| "recognitionFailed".into());
    let code = format!("ocr.{name}");
    PluginError {
        retryable: matches!(
            error,
            OcrError::Busy | OcrError::Timeout | OcrError::ProviderUnavailable
        ),
        message: code.clone(),
        code,
    }
}

fn validate_region(region: &ScreenRegion, width: u32, height: u32) -> Result<(), OcrError> {
    if ![region.x, region.y, region.width, region.height]
        .iter()
        .all(|n| n.is_finite())
        || region.x < 0.0
        || region.y < 0.0
        || region.width < 1.0
        || region.height < 1.0
        || region.x + region.width > f64::from(width)
        || region.y + region.height > f64::from(height)
    {
        return Err(OcrError::InvalidInput);
    }
    Ok(())
}

/// Crops the retained source pixels. Annotations never reach the recognizer.
fn crop_region(
    png: &[u8],
    region: &OcrRect,
    (width, height): (u32, u32),
) -> Result<Vec<u8>, OcrError> {
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_AXIS);
    limits.max_image_height = Some(MAX_AXIS);
    limits.max_alloc = Some(MAX_PIXELS * 8);
    let mut reader = ImageReader::with_format(Cursor::new(png), ImageFormat::Png);
    reader.limits(limits);
    let image = reader
        .decode()
        .map_err(|_| OcrError::InvalidInput)?
        .into_rgba8();
    if image.dimensions() != (width, height) {
        return Err(OcrError::InvalidInput);
    }
    let (x, y) = (region.x.floor() as u32, region.y.floor() as u32);
    let crop = image::imageops::crop_imm(
        &image,
        x,
        y,
        (region.x + region.width).ceil() as u32 - x,
        (region.y + region.height).ceil() as u32 - y,
    )
    .to_image();
    drop(image);
    let mut output = PngBuffer::new(crate::services::ocr::MAX_BYTES);
    image::codecs::png::PngEncoder::new(&mut output)
        .write_image(
            crop.as_raw(),
            crop.width(),
            crop.height(),
            ExtendedColorType::Rgba8,
        )
        .map_err(|_| OcrError::ResourceLimit)?;
    crate::services::ocr::validate_png(&output.bytes)?;
    Ok(output.bytes)
}

fn start_ocr(
    app: &AppHandle,
    caller: &str,
    request: &PluginRequest,
    input: ScreenStartCaptureOcrInput,
) -> Result<Value, PluginError> {
    let state = app.state::<CaptureState>();
    let (png, dimensions, job_id, cancel) =
        with_live_capability(app, caller, request, CAPABILITY, |sessions| {
            let (png, width, height) =
                state.capture_png(caller, &input.capture_id, Instant::now())?;
            validate_region(&input.region, width, height).map_err(ocr_error)?;
            let owner = sessions
                .get(&request.session_id, caller, request.generation)?
                .owner
                .clone();
            let job_id = opaque_id()?;
            let cancel = state.start_ocr(caller, owner, job_id.clone());
            sessions.finish(caller, request, Instant::now())?;
            Ok((png, (width, height), job_id, cancel))
        })?;
    arm_ocr_expiry(app, caller, &job_id);
    let region = OcrRect {
        x: input.region.x,
        y: input.region.y,
        width: input.region.width,
        height: input.region.height,
    };
    let (task_app, task_caller, task_job) = (app.clone(), caller.to_owned(), job_id.clone());
    tauri::async_runtime::spawn(async move {
        if cancel.load(Ordering::Acquire) {
            return;
        }
        let cropped =
            tauri::async_runtime::spawn_blocking(move || crop_region(&png, &region, dimensions))
                .await
                .unwrap_or_else(|_| Err(OcrError::RecognitionFailed));
        let result = match cropped {
            Ok(bytes) => {
                task_app
                    .state::<OcrState>()
                    .recognize(bytes, Vec::new(), cancel, Instant::now() + OCR_DEADLINE)
                    .await
            }
            Err(error) => Err(error),
        };
        task_app
            .state::<CaptureState>()
            .complete_ocr(&task_caller, &task_job, result);
    });
    Ok(json!({"jobId": job_id}))
}

fn arm_ocr_expiry(app: &AppHandle, caller: &str, job_id: &str) {
    let (task_app, task_caller, task_job) = (app.clone(), caller.to_owned(), job_id.to_owned());
    let mut task = Some(tauri::async_runtime::spawn(async move {
        tokio::time::sleep_until(tokio::time::Instant::from_std(Instant::now() + OCR_TTL)).await;
        task_app
            .state::<CaptureState>()
            .clear_ocr(&task_caller, &task_job);
    }));
    let armed = app
        .state::<CaptureState>()
        .ocr
        .lock()
        .map(|mut jobs| {
            if let Some(job) = jobs
                .get_mut(caller)
                .filter(|job| job.snapshot.job_id == job_id)
            {
                job.expiration_task = task.take();
                true
            } else {
                false
            }
        })
        .unwrap_or(false);
    // The job was replaced, or the table is unavailable: nothing to expire.
    if !armed {
        if let Some(task) = task {
            task.abort();
        }
    }
}

fn copy_text(
    app: &AppHandle,
    caller: &str,
    request: &PluginRequest,
    text: &str,
) -> Result<Value, PluginError> {
    if text.is_empty() || text.len() > MAX_OCR_TEXT_BYTES {
        return Err(error("request.invalid"));
    }
    with_live_capability(app, caller, request, CAPABILITY, |sessions| {
        app.try_state::<tauri_plugin_clipboard_manager::Clipboard<Wry>>()
            .ok_or_else(|| error("screen.clipboardUnavailable"))?
            .write_text(text)
            .map_err(|_| error("screen.clipboardFailed"))?;
        sessions.finish(caller, request, Instant::now())?;
        Ok(Value::Null)
    })
}

pub(crate) fn serve_capture(
    app: &AppHandle,
    caller: &str,
    request: &Request<Vec<u8>>,
) -> Response<Vec<u8>> {
    let result = (|| {
        if request.method() != "GET" && request.method() != "HEAD" {
            return Err(405u16);
        }
        if request.uri().query().is_some() {
            return Err(400u16);
        }
        let session_id = request.uri().host().ok_or(403u16)?;
        let id = request
            .uri()
            .path()
            .strip_prefix(CAPTURE_PATH_PREFIX)
            .filter(|token| hex_token(token))
            .ok_or(400u16)?;
        let read = || read_capture(app, caller, session_id, id);
        let snapshot = read()?;
        let bytes = if request.method() == "HEAD" {
            Vec::new()
        } else {
            snapshot.to_vec()
        };
        read()?;
        Ok((bytes, snapshot.len()))
    })();
    match result {
        Ok((bytes, size)) => {
            let mut response = response(200, "image/png", bytes);
            if let Ok(value) = HeaderValue::from_str(&size.to_string()) {
                response.headers_mut().insert(header::CONTENT_LENGTH, value);
            }
            response
        }
        Err(status) => response(status, "text/plain", b"Capture unavailable".to_vec()),
    }
}

fn read_capture(
    app: &AppHandle,
    caller: &str,
    session_id: &str,
    capture_id: &str,
) -> Result<Arc<[u8]>, u16> {
    app.state::<PluginRegistryState>()
        .read_registry(|registry| {
            let state = app.state::<WebSessions>();
            let sessions = state.0.lock().map_err(|_| 503u16)?;
            let now = Instant::now();
            let owner = sessions
                .asset_owner(session_id, caller, now)
                .map_err(|_| 403u16)?;
            if sessions
                .background_main(session_id, caller, now)
                .map_err(|_| 403u16)?
                .is_some()
            {
                return Err(403u16);
            }
            let live = owner_from_registry(registry, &owner.plugin_id, &owner.view_id)
                .map_err(|_| 403u16)?;
            if !capture_owner_is_live(&owner, &live) {
                return Err(403u16);
            }
            app.state::<CaptureState>()
                .with_capture(caller, capture_id, now, |asset| Ok(Arc::clone(&asset.png)))
                .map_err(|_| 403u16)
        })
        .map_err(|_| 503u16)?
}

fn capture_owner_is_live(owner: &SessionOwner, live: &SessionOwner) -> bool {
    owner.digest == live.digest
        && owner.root == live.root
        && owner.version == live.version
        && owner
            .permissions
            .iter()
            .any(|permission| permission == CAPABILITY)
        && live
            .permissions
            .iter()
            .any(|permission| permission == CAPABILITY)
}

/// Serves the pinned window's chrome and pixels. Only that window's own label
/// may read them, and only while the package generation that pinned them is
/// still installed, enabled and approved.
pub(crate) fn serve_pin(
    app: &AppHandle,
    caller: &str,
    request: &Request<Vec<u8>>,
) -> Response<Vec<u8>> {
    let result = (|| {
        if request.method() != "GET" && request.method() != "HEAD" {
            return Err(405u16);
        }
        if request.uri().query().is_some() {
            return Err(400u16);
        }
        let id = request
            .uri()
            .host()
            .filter(|id| hex_token(id))
            .ok_or(403u16)?;
        let asset = request
            .uri()
            .path()
            .strip_prefix(PIN_PATH_PREFIX)
            .filter(|path| matches!(*path, "index.html" | "style.css" | "pin.js" | "image.png"))
            .ok_or(404u16)?;
        let read = || pin_asset(app, caller, id, asset, request.method() == "HEAD");
        let (bytes, media) = read()?;
        // Re-check after reading so a concurrent revoke cannot deliver late pixels.
        read()?;
        Ok((bytes, media))
    })();
    match result {
        Ok((bytes, media)) => response(200, media, bytes),
        Err(status) => response(status, "text/plain", b"Pinned image unavailable".to_vec()),
    }
}

fn pin_asset(
    app: &AppHandle,
    caller: &str,
    id: &str,
    asset: &str,
    head: bool,
) -> Result<(Vec<u8>, &'static str), u16> {
    app.state::<PluginRegistryState>()
        .read_registry(|registry| {
            let state = app.state::<CaptureState>();
            let pins = state.pins.lock().map_err(|_| 503u16)?;
            let pin = pins.get(caller).filter(|pin| pin.id == id).ok_or(403u16)?;
            let live = owner_from_registry(registry, &pin.owner.plugin_id, &pin.owner.view_id)
                .map_err(|_| 403u16)?;
            if !capture_owner_is_live(&pin.owner, &live) {
                return Err(403u16);
            }
            Ok(match asset {
                "index.html" => (PIN_HTML.as_bytes().to_vec(), "text/html; charset=utf-8"),
                "style.css" => (PIN_STYLE.as_bytes().to_vec(), "text/css; charset=utf-8"),
                "pin.js" => (
                    PIN_SCRIPT.as_bytes().to_vec(),
                    "text/javascript; charset=utf-8",
                ),
                _ if head => (Vec::new(), "image/png"),
                _ => (pin.png.to_vec(), "image/png"),
            })
        })
        .map_err(|_| 503u16)?
}

/// In-process hooks for native smoke checks that cannot take a real screenshot.
/// They are not commands; no WebView can reach them.
#[cfg(debug_assertions)]
pub mod development {
    use super::*;

    /// Publishes caller-supplied PNG bytes as the view's current capture.
    pub fn seed_capture(
        app: &AppHandle,
        request: &PluginRequest,
        png: &[u8],
    ) -> Result<Value, PluginError> {
        if !png.starts_with(b"\x89PNG\r\n\x1a\n") || png.len() > MAX_CAPTURE_BYTES {
            return Err(error("screen.invalidPng"));
        }
        let (width, height) = ImageReader::with_format(Cursor::new(png), ImageFormat::Png)
            .into_dimensions()
            .map_err(|_| error("screen.invalidPng"))?;
        validate_dimensions(width, height)?;
        let caller = format!("plugin-{}", request.session_id);
        // The same admission as plugin_invoke: the request must be in flight.
        crate::plugins::web_runtime::begin_request(app, &caller, request)?;
        publish_png(app, &caller, request, png.to_vec(), width, height)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::ocr::OcrLine;

    fn synthetic(id: &str, now: Instant) -> ViewCapture {
        ViewCapture {
            id: id.into(),
            width: 4,
            height: 3,
            png: Arc::from(encode_png(&RgbaImage::new(4, 3)).unwrap()),
            expires_at: now + CAPTURE_TTL,
            export: None,
            expiration_task: None,
        }
    }

    fn owner(plugin: &str) -> SessionOwner {
        SessionOwner {
            plugin_id: plugin.into(),
            version: "0.1.0".into(),
            digest: "digest".into(),
            root: std::path::PathBuf::from(format!("/plugins/{plugin}")),
            view_id: format!("{plugin}.main"),
            revision: 1,
            permissions: vec![CAPABILITY.into()],
        }
    }

    fn pin(id: &str, plugin: &str, bytes: usize) -> Pin {
        Pin {
            id: id.into(),
            png: Arc::from(vec![0_u8; bytes]),
            owner: owner(plugin),
        }
    }

    fn id(index: usize) -> String {
        format!("{index:064x}")
    }

    fn page(text: &str) -> OcrPageResult {
        OcrPageResult {
            width: 100,
            height: 100,
            lines: vec![OcrLine {
                text: text.into(),
                bounds: OcrRect {
                    x: 0.0,
                    y: 0.0,
                    width: 10.0,
                    height: 10.0,
                },
                confidence: 0.9,
            }],
            warnings: vec![],
        }
    }

    fn pin_count(state: &CaptureState) -> usize {
        state.pins.lock().unwrap().len()
    }

    #[test]
    fn capture_tokens_and_single_use_export_leases_belong_to_one_open_view() {
        let state = CaptureState::default();
        let now = Instant::now();
        state.publish("main", synthetic("first", now), now).unwrap();
        assert!(state
            .with_capture("other", "first", now, |_| Ok(()))
            .is_err());
        let lease = state
            .prepare("main", "first", CaptureExportAction::Copy, now)
            .unwrap();
        let id = lease["leaseId"].as_str().unwrap();
        assert!(state.redeem("other", id, now).is_err());
        assert_eq!(state.redeem("main", id, now).unwrap().capture_id, "first");
        assert!(state.redeem("main", id, now).is_err());

        let old = state
            .prepare("main", "first", CaptureExportAction::Save, now)
            .unwrap();
        state
            .publish("main", synthetic("second", now), now)
            .unwrap();
        assert!(state
            .redeem("main", old["leaseId"].as_str().unwrap(), now)
            .is_err());
        state.close_window("main");
        assert!(state
            .with_capture("main", "second", now, |_| Ok(()))
            .is_err());
    }

    #[test]
    fn ttl_and_png_dimensions_bound_retained_capture_and_output() {
        let state = CaptureState::default();
        let now = Instant::now();
        let capture = synthetic("first", now);
        let original = Arc::clone(&capture.png);
        state.publish("main", capture, now).unwrap();
        let lease = state
            .prepare("main", "first", CaptureExportAction::Save, now)
            .unwrap();
        assert!(state
            .redeem("main", lease["leaseId"].as_str().unwrap(), now + EXPORT_TTL)
            .is_err());
        assert!(state
            .with_capture("main", "first", now + CAPTURE_TTL, |_| Ok(()))
            .is_err());
        assert!(state.assets.lock().unwrap().is_empty());

        let claim = ExportClaim {
            capture_id: "first".into(),
            action: CaptureExportAction::Save,
            width: 4,
            height: 3,
        };
        assert_eq!(
            decode_export(&original, &claim).unwrap().dimensions(),
            (4, 3)
        );
        assert!(decode_export(b"not png", &claim).is_err());
        let too_wide = encode_png(&RgbaImage::new(5, 3)).unwrap();
        assert!(decode_export(&too_wide, &claim).is_err());
    }

    #[test]
    fn a_pin_export_lease_is_bound_to_its_action() {
        let state = CaptureState::default();
        let now = Instant::now();
        state.publish("main", synthetic("first", now), now).unwrap();
        let lease = state
            .prepare("main", "first", CaptureExportAction::Pin, now)
            .unwrap();
        let claim = state
            .redeem("main", lease["leaseId"].as_str().unwrap(), now)
            .unwrap();
        assert_eq!(claim.action, CaptureExportAction::Pin);
        assert_eq!(claim.capture_id, "first");
    }

    #[test]
    fn pins_are_bounded_by_count_and_retained_bytes_and_revoked_per_package() {
        let state = CaptureState::default();
        for index in 0..MAX_PIN_WINDOWS {
            let plugin = if index % 2 == 0 {
                "zero.snap"
            } else {
                "other.pin"
            };
            state.insert_pin(pin(&id(index), plugin, 16)).unwrap();
        }
        let extra = state.insert_pin(pin(&id(99), "zero.snap", 16)).unwrap_err();
        assert_eq!(extra.code, "screen.pinLimit");
        assert_eq!(pin_count(&state), MAX_PIN_WINDOWS);

        let revoked = state.revoke_pins("zero.snap");
        assert_eq!(revoked.len(), MAX_PIN_WINDOWS / 2);
        assert!(revoked
            .iter()
            .all(|label| label.starts_with(PIN_LABEL_PREFIX)));
        assert_eq!(pin_count(&state), MAX_PIN_WINDOWS / 2);
        assert!(state.revoke_pins("missing").is_empty());
        state.insert_pin(pin(&id(101), "zero.snap", 16)).unwrap();
    }

    #[test]
    fn retained_pin_pixels_are_bounded_even_below_the_window_limit() {
        let state = CaptureState::default();
        let quarter = MAX_PIN_BYTES / 4 + 1;
        let mut fitted = 0;
        for index in 0..5 {
            if state
                .insert_pin(pin(&id(index), "zero.snap", quarter))
                .is_ok()
            {
                fitted += 1;
            }
        }
        assert_eq!(
            fitted, 3,
            "three quarters plus a byte fit; a fourth does not"
        );
        assert_eq!(pin_count(&state), 3);
        state.insert_pin(pin(&id(6), "zero.snap", 16)).unwrap();
    }

    #[test]
    fn closing_a_pin_window_frees_its_pixels_without_touching_other_windows() {
        let state = CaptureState::default();
        let now = Instant::now();
        state
            .publish("plugin-view", synthetic("first", now), now)
            .unwrap();
        state.insert_pin(pin(&id(1), "zero.snap", 32)).unwrap();
        let label = pin_label(&id(1));
        assert!(state.pin_png("plugin-view", &id(1)).is_err());
        assert_eq!(state.pin_png(&label, &id(1)).unwrap().len(), 32);
        state.close_window(&label);
        assert!(state.pin_png(&label, &id(1)).is_err());
        assert!(state
            .with_capture("plugin-view", "first", now, |_| Ok(()))
            .is_ok());
    }

    #[test]
    fn ocr_jobs_are_view_scoped_and_replaced_jobs_never_publish_late_text() {
        use crate::services::ocr::OcrLine;
        let state = CaptureState::default();
        let first = state.start_ocr("view-a", owner("zero.snap"), id(1));
        let second = state.start_ocr("view-a", owner("zero.snap"), id(2));
        assert!(
            first.load(Ordering::Acquire),
            "replacement cancels the old job"
        );
        assert!(!second.load(Ordering::Acquire));

        state.complete_ocr("view-a", &id(1), Ok(page("stale text")));
        let current = state.ocr_snapshot("view-a", &id(2)).unwrap();
        assert_eq!(current.revision, 1);
        assert_eq!(current.status, OcrStatus::Recognizing);
        assert!(
            state.ocr_snapshot("view-b", &id(2)).is_none(),
            "not visible to another view"
        );
        assert!(state.ocr_snapshot("view-a", &id(1)).is_none());

        let recognized = OcrPageResult {
            width: 100,
            height: 100,
            lines: vec![OcrLine {
                text: "recognized line".into(),
                bounds: OcrRect {
                    x: 0.0,
                    y: 0.0,
                    width: 50.0,
                    height: 10.0,
                },
                confidence: 0.95,
            }],
            warnings: vec![],
        };
        state.complete_ocr("view-a", &id(2), Ok(recognized));
        let done = state.ocr_snapshot("view-a", &id(2)).unwrap();
        assert_eq!(done.revision, 2);
        assert_eq!(done.status, OcrStatus::Completed);
        assert_eq!(done.result.as_ref().unwrap().lines.len(), 1);

        state.cancel_ocr("view-a", &id(2));
        assert_eq!(
            state.ocr_snapshot("view-a", &id(2)).unwrap().status,
            OcrStatus::Completed,
            "a finished job is not rewritten by cancel"
        );
        state.clear_ocr("view-a", &id(2));
        assert!(state.ocr_snapshot("view-a", &id(2)).is_none());
        assert!(
            second.load(Ordering::Acquire),
            "clearing cancels native work"
        );
    }

    #[test]
    fn ocr_cancel_expiry_and_revoke_discard_results() {
        let state = CaptureState::default();
        let cancel = state.start_ocr("view", owner("zero.snap"), id(3));
        state.cancel_ocr("view", &id(3));
        let cancelled = state.ocr_snapshot("view", &id(3)).unwrap();
        assert_eq!(cancelled.status, OcrStatus::Cancelled);
        assert_eq!(cancelled.revision, 2);
        assert!(cancel.load(Ordering::Acquire));
        state.complete_ocr("view", &id(3), Ok(page("late text")));
        assert_eq!(
            state.ocr_snapshot("view", &id(3)).unwrap().status,
            OcrStatus::Cancelled
        );

        let short = state.start_ocr("view", owner("zero.snap"), id(4));
        state
            .ocr
            .lock()
            .unwrap()
            .get_mut("view")
            .unwrap()
            .snapshot
            .expires_at_ms = 0;
        assert!(state.ocr_snapshot("view", &id(4)).is_none());
        assert!(short.load(Ordering::Acquire));
        assert!(state.ocr.lock().unwrap().is_empty());

        let revoked = state.start_ocr("view", owner("zero.snap"), id(5));
        state.start_ocr("other", owner("zero.awake"), id(6));
        state.revoke_ocr("zero.snap");
        assert!(state.ocr.lock().unwrap().contains_key("other"));
        assert!(!state.ocr.lock().unwrap().contains_key("view"));
        assert!(revoked.load(Ordering::Acquire));
    }

    #[test]
    fn oversized_ocr_results_fail_instead_of_exceeding_the_response_budget() {
        let state = CaptureState::default();
        state.start_ocr("view", owner("zero.snap"), id(7));
        state.complete_ocr(
            "view",
            &id(7),
            Ok(page(&"x".repeat(MAX_OCR_RESPONSE_BYTES))),
        );
        let failed = state.ocr_snapshot("view", &id(7)).unwrap();
        assert_eq!(failed.status, OcrStatus::Failed);
        assert_eq!(failed.error, Some(OcrError::ResourceLimit));
        assert!(failed.result.is_none());

        state.start_ocr("view", owner("zero.snap"), id(8));
        state.complete_ocr("view", &id(8), Err(OcrError::Timeout));
        let timed_out = state.ocr_snapshot("view", &id(8)).unwrap();
        assert_eq!(timed_out.status, OcrStatus::Failed);
        assert_eq!(timed_out.error, Some(OcrError::Timeout));
        assert_eq!(
            serde_json::to_value(&timed_out).unwrap()["error"],
            "timeout"
        );
        assert_eq!(ocr_error(OcrError::Busy).code, "ocr.busy");
        assert!(ocr_error(OcrError::Timeout).retryable);
        assert!(!ocr_error(OcrError::InvalidInput).retryable);
    }

    #[test]
    fn regions_and_crops_stay_inside_the_original_capture() {
        let png = include_bytes!("../../../tests/fixtures/ocr/bilingual.png");
        let region = |x, y, width, height| ScreenRegion {
            x,
            y,
            width,
            height,
        };
        assert!(validate_region(&region(0.0, 0.0, 1400.0, 1800.0), 1400, 1800).is_ok());
        for outside in [
            region(f64::NAN, 0.0, 10.0, 10.0),
            region(0.0, f64::INFINITY, 10.0, 10.0),
            region(-0.5, 0.0, 10.0, 10.0),
            region(0.0, 0.0, 0.0, 10.0),
            region(1395.0, 0.0, 10.0, 10.0),
            region(0.0, 1795.0, 10.0, 10.5),
        ] {
            assert_eq!(
                validate_region(&outside, 1400, 1800),
                Err(OcrError::InvalidInput)
            );
        }

        let cropped = crop_region(
            png,
            &OcrRect {
                x: 10.4,
                y: 20.6,
                width: 100.2,
                height: 200.9,
            },
            (1400, 1800),
        )
        .unwrap();
        assert_eq!(
            crate::services::ocr::validate_png(&cropped).unwrap(),
            (101, 202)
        );
        assert_eq!(
            crop_region(
                png,
                &OcrRect {
                    x: 0.0,
                    y: 0.0,
                    width: 10.0,
                    height: 10.0
                },
                (1399, 1800)
            )
            .unwrap_err(),
            OcrError::InvalidInput,
            "the capture table and pixels must agree"
        );
        assert_eq!(
            crop_region(
                b"not png",
                &OcrRect {
                    x: 0.0,
                    y: 0.0,
                    width: 1.0,
                    height: 1.0
                },
                (4, 3)
            )
            .unwrap_err(),
            OcrError::InvalidInput
        );
    }

    #[test]
    fn capture_ocr_methods_round_trip_through_the_tagged_envelope() {
        // JSON cannot carry a non-finite region coordinate: the parser itself
        // rejects the overflowing literal before any provider sees it.
        let raw = format!(
            r#"{{"captureId":"{}","region":{{"x":1e400,"y":0,"width":10,"height":10}}}}"#,
            "a".repeat(64)
        );
        assert!(serde_json::from_str::<Value>(&raw).is_err());
        let request = serde_json::json!({
            "protocolVersion": "1.0.0", "requestId": "request-1", "sessionId": "session-1",
            "generation": 1, "method": "screen.startCaptureOcr",
            "payload": {"captureId": "a".repeat(64), "region": {"x": 0, "y": 0, "width": 10, "height": 10}}
        });
        let parsed: PluginRequest = serde_json::from_value(request).unwrap();
        assert!(matches!(
            parsed.decode_method().unwrap(),
            PluginMethod::ScreenStartCaptureOcr(_)
        ));
        for (method, payload) in [
            (
                "screen.prepareCaptureExport",
                serde_json::json!({"captureId": "a".repeat(64), "action": "pin"}),
            ),
            (
                "screen.captureOcrStatus",
                serde_json::json!({"jobId": "b".repeat(64)}),
            ),
            (
                "screen.copyCaptureText",
                serde_json::json!({"text": "recognized"}),
            ),
            ("screen.ocrCapability", serde_json::json!({})),
        ] {
            let request: PluginRequest = serde_json::from_value(serde_json::json!({
                "protocolVersion": "1.0.0", "requestId": "request-1", "sessionId": "session-1",
                "generation": 1, "method": method, "payload": payload
            }))
            .unwrap();
            let method = request.decode_method().unwrap();
            assert_eq!(method.permission(), "screen.capture", "{method:?}");
            assert!(method.view_only(), "{method:?}");
        }
        // An uncontrolled destination must not ride along with a pin export.
        let request: PluginRequest = serde_json::from_value(serde_json::json!({
            "protocolVersion": "1.0.0", "requestId": "request-1", "sessionId": "session-1",
            "generation": 1, "method": "screen.prepareCaptureExport",
            "payload": {"captureId": "a".repeat(64), "action": "pin", "path": "/tmp/pin.png"}
        }))
        .unwrap();
        assert!(request.decode_method().is_err());
    }
}
