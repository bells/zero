import {
  registerPlugin,
  type CaptureExportAction, type CaptureOcrCapability, type CaptureOcrJob,
  type PluginContext, type Result,
} from "@zero/sdk";
import { CaptureEditor } from "./editor.js";
import type { Region, Tool } from "./scene.js";
import { tools, words } from "./messages.js";
import "./style.css";

function element<T extends HTMLElement>(id: string): T {
  const found = document.getElementById(id);
  if (!found) throw new Error(`Missing Snap control: ${id}`);
  return found as T;
}

const capture = element<HTMLButtonElement>("capture");
const status = element("status");
const windows = /Win/i.test(navigator.platform) || /Windows NT/i.test(navigator.userAgent);

function bindWindows({ bridge, signal }: PluginContext) {
  capture.textContent = words.windowsCapture;
  capture.disabled = false;
  capture.addEventListener("click", async () => {
    capture.disabled = true;
    status.textContent = "";
    const result = await bridge.request("screen.openSystemCapture", {});
    if (signal.aborted) return;
    capture.disabled = false;
    status.textContent = result.ok ? words.windowsOpened : words.windowsFailed;
  }, { signal });
}

type OcrFailureKey = keyof typeof words.ocrFailure;
const ocrFailureText = (key: string): string =>
  Object.hasOwn(words.ocrFailure, key) ? words.ocrFailure[key as OcrFailureKey] : words.error;

function explain(code: string) {
  if (code.startsWith("ocr.")) return ocrFailureText(code.slice(4));
  switch (code) {
    case "screen.permission": return words.permission;
    case "screen.focusRequired": return words.focus;
    case "screen.captureExpired":
    case "screen.leaseExpired": return words.expired;
    case "screen.busy": return words.busy;
    case "screen.pinLimit": return words.pinLimit;
    default: return words.error;
  }
}

function bindMac({ bridge, signal }: PluginContext) {
  const main = element("snap"), history = element("history"), editing = element("editing"), section = element("editor");
  const canvas = element<HTMLCanvasElement>("canvas");
  const color = element<HTMLInputElement>("color"), stroke = element<HTMLInputElement>("stroke"), text = element<HTMLInputElement>("text-value");
  const undo = element<HTMLButtonElement>("undo"), redo = element<HTMLButtonElement>("redo"), reset = element<HTMLButtonElement>("reset-crop");
  const copy = element<HTMLButtonElement>("copy"), save = element<HTMLButtonElement>("save"), pin = element<HTMLButtonElement>("pin");
  const recognize = element<HTMLButtonElement>("ocr-button");
  const ocrSection = element("ocr"), ocrStatus = element("ocr-status"), ocrText = element<HTMLTextAreaElement>("ocr-text");
  const ocrCopy = element<HTMLButtonElement>("ocr-copy"), ocrClear = element<HTMLButtonElement>("ocr-clear"), ocrCancel = element<HTMLButtonElement>("ocr-cancel");
  const modeButtons = [...document.querySelectorAll<HTMLButtonElement>("button[data-tool]")];
  let tool: Tool = "crop";
  let activeId: string | null = null;
  let busy = false;
  let pinned = false;

  undo.textContent = words.undo;
  redo.textContent = words.redo;
  reset.textContent = words.resetCrop;
  copy.textContent = words.copy;
  save.textContent = words.save;
  recognize.textContent = words.ocrAction;
  element("color-label").textContent = words.color;
  element("stroke-label").textContent = words.lineWidth;
  element("tools").setAttribute("aria-label", words.tools);
  element("ocr-title").textContent = words.ocrResult;
  ocrText.setAttribute("aria-label", words.ocrResult);
  ocrCopy.textContent = words.ocrCopy;
  ocrClear.textContent = words.ocrClear;
  ocrCancel.textContent = words.ocrCancel;
  text.setAttribute("aria-label", words.annotation);
  text.placeholder = words.annotation;
  canvas.setAttribute("aria-label", words.preview);

  // ---- Text recognition: one host job per view, polled because the Bridge carries no host events. ----
  const ocr: { available: boolean; job: CaptureOcrJob | null; rendered: number } = { available: false, job: null, rendered: -1 };
  // Bumped whenever the result is dropped, so a late start cannot resurrect it.
  let ocrEpoch = 0;
  let ocrPoll: ReturnType<typeof setTimeout> | undefined;
  let ocrExpiry: ReturnType<typeof setTimeout> | undefined;
  const stopOcrTimers = () => { clearTimeout(ocrPoll); clearTimeout(ocrExpiry); ocrPoll = ocrExpiry = undefined; };
  const clearOcr = (jobId: string) => void bridge.request("screen.clearCaptureOcr", { jobId });

  function refresh() {
    const loaded = activeId !== null;
    capture.disabled = busy;
    capture.textContent = loaded ? words.recapture : words.capture;
    history.hidden = !loaded || pinned;
    section.hidden = !loaded;
    editing.hidden = pinned;
    undo.disabled = busy || !editor.canUndo;
    redo.disabled = busy || !editor.canRedo;
    reset.disabled = busy || !editor.crop;
    copy.disabled = save.disabled = pin.disabled = busy || !loaded;
    recognize.disabled = busy || pinned || !loaded || !ocr.available || !editor.crop || ocr.job?.status === "recognizing";
    pin.textContent = pinned ? words.unpin : words.pin;
    pin.setAttribute("aria-pressed", String(pinned));
    main.dataset.pinned = String(pinned);
  }

  const editor = new CaptureEditor(canvas, () => ({
    tool, color: color.value, width: stroke.valueAsNumber, text: text.value,
  }), refresh, region => void exportCapture("pin", region), signal);

  function chooseTool(next: Tool) {
    tool = next;
    main.dataset.tool = next;
    for (const button of modeButtons) {
      button.setAttribute("aria-pressed", String(button.dataset.tool === next));
    }
    text.hidden = next !== "text";
    if (next === "text") {
      text.focus();
      status.textContent = words.textHint;
    } else if (next === "pin") {
      status.textContent = words.pinToolHint;
    } else if (activeId) {
      status.textContent = words.editing;
    }
  }

  function showOcr(job: CaptureOcrJob) {
    ocr.job = job;
    ocrSection.hidden = false;
    const recognizing = job.status === "recognizing";
    const lines = job.result?.lines ?? [];
    ocrStatus.textContent = recognizing ? words.ocrRecognizing
      : job.status === "cancelled" ? words.ocrCancelled
      : job.status === "failed" ? ocrFailureText(job.error ?? "recognitionFailed")
      : !lines.length ? words.ocrEmpty : words.ocrReview;
    ocrCancel.hidden = !recognizing;
    ocrClear.hidden = recognizing;
    ocrText.hidden = ocrCopy.hidden = recognizing || !lines.length;
    if (lines.length && ocr.rendered !== job.revision) {
      // Only a new recognition replaces the text; edits survive status refreshes.
      ocr.rendered = job.revision;
      ocrText.value = lines.map(line => line.text).join("\n");
    }
    ocrCopy.disabled = !ocrText.value.trim();
    refresh();
  }

  function hideOcr() {
    ocrEpoch++;
    stopOcrTimers();
    const jobId = ocr.job?.jobId;
    ocr.job = null;
    ocr.rendered = -1;
    ocrSection.hidden = true;
    ocrText.value = "";
    return jobId;
  }

  async function pollOcr() {
    const job = ocr.job;
    if (!job || signal.aborted) return;
    const result = await bridge.request("screen.captureOcrStatus", { jobId: job.jobId });
    if (signal.aborted || ocr.job?.jobId !== job.jobId) return;
    if (!result.ok) {
      showOcr({ ...job, status: "failed", error: "recognitionFailed", result: null });
      status.textContent = explain(result.error.code);
      return;
    }
    if (!result.value) { hideOcr(); return; }
    showOcr(result.value);
    if (result.value.status === "recognizing") ocrPoll = setTimeout(() => void pollOcr(), 250);
    else {
      // The result carries its own status line; release the shared one.
      status.textContent = words.editing;
      ocrExpiry = setTimeout(() => hideOcr(), Math.max(0, result.value.expiresAtMs - Date.now()));
    }
  }

  async function recognizeSelection() {
    const captureId = activeId, region = editor.crop;
    if (!captureId || !region || !ocr.available || busy) return;
    stopOcrTimers();
    const epoch = ocrEpoch;
    showOcr({ jobId: "", revision: 0, status: "recognizing", result: null, error: null, expiresAtMs: 0 });
    status.textContent = words.ocrWorking;
    let outcome: Result<{ jobId: string }>;
    try {
      outcome = await bridge.request("screen.startCaptureOcr", { captureId, region });
    } catch {
      outcome = { ok: false, error: { code: "recognitionFailed", message: "", retryable: false } };
    }
    if (signal.aborted || activeId !== captureId || epoch !== ocrEpoch) {
      if (outcome.ok) clearOcr(outcome.value.jobId);
      return;
    }
    if (!outcome.ok) {
      hideOcr();
      status.textContent = explain(outcome.error.code);
      return;
    }
    showOcr({ jobId: outcome.value.jobId, revision: 0, status: "recognizing", result: null, error: null, expiresAtMs: 0 });
    await pollOcr();
  }

  for (const button of modeButtons) {
    const name = button.dataset.tool;
    if (!name || !Object.hasOwn(tools, name)) continue;
    const mode = name as Tool;
    button.textContent = tools[mode];
    button.addEventListener("click", () => chooseTool(mode), { signal });
  }

  undo.addEventListener("click", () => editor.undo(), { signal });
  redo.addEventListener("click", () => editor.redo(), { signal });
  reset.addEventListener("click", () => editor.resetCrop(), { signal });
  window.addEventListener("keydown", event => {
    if (!activeId || busy || pinned || event.target instanceof HTMLInputElement) return;
    if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "z") {
      event.preventDefault();
      if (event.shiftKey) editor.redo();
      else editor.undo();
    }
  }, { signal });
  recognize.addEventListener("click", () => void recognizeSelection(), { signal });
  ocrCancel.addEventListener("click", async () => {
    const job = ocr.job;
    if (!job) return;
    stopOcrTimers();
    if (!job.jobId) { hideOcr(); return; }
    await bridge.request("screen.cancelCaptureOcr", { jobId: job.jobId });
    await pollOcr();
  }, { signal });
  ocrClear.addEventListener("click", async () => {
    const jobId = hideOcr();
    if (jobId) await clearOcr(jobId);
    status.textContent = words.editing;
  }, { signal });
  ocrCopy.addEventListener("click", async () => {
    const value = ocrText.value;
    if (!value.trim()) return;
    const result = await bridge.request("screen.copyCaptureText", { text: value });
    if (!signal.aborted) ocrStatus.textContent = result.ok ? words.ocrCopied : words.ocrCopyFailed;
  }, { signal });
  ocrText.addEventListener("input", () => { ocrCopy.disabled = !ocrText.value.trim(); }, { signal });
  void bridge.request("screen.ocrCapability", {}).then((result: Result<CaptureOcrCapability>) => {
    if (signal.aborted) return;
    ocr.available = result.ok && result.value.available;
    recognize.title = ocr.available ? words.ocrHint : words.ocrUnavailable;
    refresh();
  });

  capture.addEventListener("click", async () => {
    busy = true;
    status.textContent = words.opening;
    refresh();
    try {
      if (activeId) {
        const ocrJob = hideOcr();
        if (ocrJob) clearOcr(ocrJob);
        await bridge.request("screen.releaseCapture", { captureId: activeId });
        activeId = null;
        pinned = false;
        editor.clear();
        refresh();
      }
      const result = await bridge.request("screen.captureDisplay", {});
      if (signal.aborted) return;
      if (!result.ok) {
        status.textContent = explain(result.error.code);
        return;
      }
      const image = new Image();
      image.src = result.value.url;
      try {
        await image.decode();
        if (signal.aborted) {
          image.removeAttribute("src");
          return;
        }
        if (image.naturalWidth !== result.value.width || image.naturalHeight !== result.value.height) throw new Error();
        editor.load(image);
        activeId = result.value.captureId;
        chooseTool("crop");
        status.textContent = words.editing;
      } catch {
        image.removeAttribute("src");
        void bridge.request("screen.releaseCapture", { captureId: result.value.captureId });
        status.textContent = words.error;
      }
    } finally {
      busy = false;
      if (!signal.aborted) refresh();
    }
  }, { signal });

  async function exportCapture(action: CaptureExportAction, region: Region | null = null) {
    const captureId = activeId;
    if (!captureId || busy) return;
    busy = true;
    status.textContent = action === "pin" ? words.pinWorking : words.working;
    refresh();
    try {
      const bytes = await editor.pngBytes(region);
      try {
        if (signal.aborted || activeId !== captureId) return;
        const lease = await bridge.request("screen.prepareCaptureExport", { captureId, action });
        if (!lease.ok) {
          status.textContent = explain(lease.error.code);
          return;
        }
        if (bytes.length > lease.value.maxBytes) throw new Error();
        const result = await bridge.upload(lease.value.leaseId, bytes);
        if (signal.aborted) return;
        status.textContent = !result.ok ? explain(result.error.code)
          : result.value.cancelled ? words.cancelled
          : action === "copy" ? words.copied : action === "save" ? words.saved : words.pinned;
      } finally {
        bytes.fill(0);
      }
    } catch {
      if (!signal.aborted) status.textContent = words.error;
    } finally {
      busy = false;
      if (!signal.aborted) refresh();
    }
  }

  copy.addEventListener("click", () => void exportCapture("copy"), { signal });
  save.addEventListener("click", () => void exportCapture("save"), { signal });
  pin.addEventListener("click", async () => {
    if (!activeId || busy) return;
    const desired = !pinned;
    busy = true;
    refresh();
    try {
      const result = await bridge.request("screen.setCapturePinned", { captureId: activeId, pinned: desired });
      if (signal.aborted) return;
      if (result.ok) {
        pinned = desired;
        editor.setPinned(pinned);
        status.textContent = pinned ? words.pinHint : words.editing;
      } else {
        status.textContent = explain(result.error.code);
      }
    } finally {
      busy = false;
      if (!signal.aborted) refresh();
    }
  }, { signal });

  status.textContent = words.empty;
  refresh();
}

const registration = registerPlugin({ activate: windows ? bindWindows : bindMac });
window.addEventListener("pagehide", registration.dispose, { once: true });
void registration.ready.then(result => {
  if (!result.ok) status.textContent = words.startup;
});
