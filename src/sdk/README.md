# Zero plugin SDK (local development)

This package owns the public TypeScript protocol, diagnostics inputs, capability comparison and session-bound Bridge. It builds from this directory with its declared dependencies; it imports no private host implementation or Tauri API. React integration is available at `@zero/sdk/react`.

Run `node scripts/build-plugin-sdk.mjs --output /tmp/zero-plugin-sdk` from the repository to produce a local package using only SDK source and declared installed dependencies. From an independent checkout of this directory, install the declared dependencies and run `npm run build`.

`compareCapabilities(required, providers)` compares the explicit catalog supplied by the host. It never invents, discovers or enables providers. `requiredCapabilities` and `background` declarations do not enable native methods, background execution or the public runtime. Native release gates and permission checks still apply.

Host-only registry snapshots remain in the host contracts. They are not available to installed plugins through the Bridge. The SDK has not been published; this package is a local build artifact, not a public compatibility or release claim.

## Power lease provider (development)

On macOS and Windows the compiled catalog includes `power.lease` version `1.1.0`; calls require the explicit `power.preventSleep` grant. Public runtime release gates still apply. There is no native power provider on Linux.

| Bridge method | Input | Result value |
| --- | --- | --- |
| `power.acquire` | `{ durationMinutes: number | null }`, integer 1–10080 or unlimited `null` | `{ leaseId, generation, expiresAtMs }` |
| `power.status` | `{}` | `{ leases: PowerLeaseInfo[] }` for this installed package |
| `power.release` | `{ leaseId, generation }` | `null` |

The host allows four concurrent leases per package and sixteen globally. Native resources outlive the view and JavaScript request; a newly authorized view of the same installed package can inspect and release them. Expiry, request cancellation during acquisition, disable, uninstall, update and host shutdown release owned resources. A different plugin or package digest cannot inspect or release them. Lease state is in memory and is not restored after application restart. Backend startup failure, resource limits and stale/denied sessions produce typed errors; no raw invoke fallback exists.

Version 1.1 retains those lease methods and adds a single guarded task per installed package identity:

| Bridge method | Input | Result value |
| --- | --- | --- |
| `power.startTask` | `{ expectedGeneration: number \| null, expectedConditionsRevision: number \| null, schedule, conditions }` | `PowerTaskStatus` |
| `power.taskStatus` | `{}` | `PowerTaskStatus \| null` |
| `power.stopTask` | `{ generation }` | `null` |
| `power.updateTaskConditions` | `{ generation, expectedConditionsRevision, conditions }` | `PowerTaskStatus` |
| `power.readSnapshot` | `{}` | `PowerSnapshot` |

Schedules are `{kind:"unlimited"}`, `{kind:"duration",minutes:1..1440}` or `{kind:"until",expiresAtMs}`. Absolute deadlines must be future safe-integer milliseconds within 48 hours. Calendar and DST resolution belong to the tool. Durations use suspend-inclusive elapsed time; absolute deadlines use wall time. Conditions contain required nullable `batteryThresholdPercent` (10–90 in steps of 5), `stopOnLowPowerMode` and `allowLowBatteryStart`. Guards apply only while on battery; a start-time low-battery override cannot bypass low-power-mode protection. Unknown readings are reported through `protectionUnavailable` and retried; they are never fabricated as supported readings.

`expectedGeneration:null` requires no active task. A numeric generation replaces exactly that active task, acquiring and checking the candidate before releasing the prior native resource. Failed validation, native acquisition or battery admission leaves the previous task intact. Guarded tasks and old leases share the same four-per-package/sixteen-global native-worker limits, including abandoned timed-out startups. Task status reports schedule, conditions, native timing, guard availability/override and the most recent stop reason. Conditions updates enforce new protections before returning. UI closure retains task ownership; disable, update, uninstall and shutdown revoke it. Neither task nor lease execution resumes after host restart. This is development support under the disabled public runtime gate, not a released Awake package ecosystem.

### Storage comparison and policy revisions (development)

`storage.plugin@1.1.0` retains the 1.0 get/set methods and adds `storage.compareAndSet({key,expectedValue,value})` → `{swapped,currentValue}`. Comparison, staging and live-session commit share the existing per-plugin storage operation gate. A mismatch returns the actual value without changing it; cancelled/revoked requests cannot commit the stage. No config key or tool policy is hardcoded in this provider.

Guarded task status now includes `conditionsRevision`. Start requires an explicit nullable `expectedConditionsRevision` paired with `expectedGeneration`; condition updates require the task generation and the current conditions revision. A successful update increments the revision. Stale condition updates or task replacements return `power.taskConflict` without modifying the task. Awake reads task revision before fresh config, merges only changed config fields through CAS, and retries at most three conflicts/applications per reconciliation. Saved settings awaiting effective native protection are visible as pending; active-view polling and a user retry reconcile them. With every view closed, no JavaScript config-reconciliation scheduler is claimed; already-applied native guards continue autonomously.

## Bounded background events (development runtime)

`background.events@1.0.0` is compiled on macOS and Windows. Request the explicit public `background.schedule` grant and declare `background: {main, events}` in the package manifest. This catalog entry does not enable the disabled public runtime or establish Windows device acceptance.

From a ready view, use `context.bridge.schedule.upsert({taskId,eventId,nextAtMs,payload})` or `.cancel({taskId})`. Deadlines are absolute nonnegative JavaScript-safe epoch milliseconds; the package owns calendars and retry policy. Upsert returns `{generation}`, cancel returns `{cancelled}`. Task ownership always comes from the native session.

The host imports the declared background module in a hidden isolated view. That module calls `registerBackground(async (event, context) => ({outcome:'completed',nextAtMs:null}))`. `event` is the exact native-issued `{taskId,eventId,occurrenceId,attempt,payload,scheduleGeneration}` context. Use the ordinary approved bridge for storage/network/provider work. Return `retry` with an absolute `nextAtMs` to retain occurrence identity and advance its bounded attempt, `completed` with an optional next absolute deadline for a new occurrence, or `failed` with `nextAtMs:null`. Thrown handler failures report failure; they do not claim completion. The explicit bridge method `background.complete` returns `{generation:number|null}` and is available only in native background sessions.

The native lifetime is at most 60 seconds using suspend-inclusive time; there are at most four workers globally and one per installed owner. Background sessions cannot show UI messages, open windows or request new grants. Ready must occur within five seconds. Completion persists its receipt/next schedule before teardown. Failed/interrupted effects do not replay automatically. Normal view closure retains scheduled work; disable/update/uninstall revoke it. Normal host exit interrupts active work while preserving future schedules for fresh owner/grant validation on restart. Empty hosts start no tool loop or worker. Scheduling uses at most 16 tasks per owner/256 total and payloads of at most 16 KiB/32 container levels.

For an isolated source smoke, build `examples/plugin-background` with `scripts/plugin-packages/build.mjs`; `src-tauri/examples/plugin_background_smoke.rs` uses only its own temporary registry/data and checks view closure, hidden storage work, completion cleanup and disable revocation. It performs no wallpaper or other desktop effects.

## Installed applications (macOS development runtime)

Declare `system.apps@^1.0.0` in `requiredCapabilities`. These methods are available in a ready view.

| Bridge method | Input | Result value |
| --- | --- | --- |
| `apps.scan` | `{}` | `{catalogId, itemCount}` |
| `apps.page` | `{catalogId, offset}` | `{items, nextOffset}`, where an item has `id`, `title`, `wordInitials`, `pinyin` and `pinyinInitials` |
| `apps.activate` | `{catalogId, itemId}` | `"focused"` or `"launched"` |

Scan and page require `system.apps.read`. Activation also requires `system.apps.execute` and `system.window.focus`. Start at offset zero, then follow `nextOffset` until it is null. A scan may return up to 4,096 items and each page up to 128. A new scan replaces the previous catalog for that view. Catalog IDs expire after ten minutes, on close or on revoke. Requests use the existing ten-second deadline. Search ranking and usage storage belong to the package.

The item identifier is an index lookup. The host validates the view, live grants, current catalog and native bundle identity before requesting activation. If activation times out, check the desktop before retrying.

## System capture (Windows capability)

Declare `screen.system-capture@^1.0.0` and request `screen.capture`. From a ready view, call `screen.openSystemCapture` with `{}`. A successful response is `null` after Windows accepts the request. Windows controls screenshot interaction and output. This method supplies no image, path or clipboard data. Windows device conformance is pending.

## Installed Snap capture

Updated Snap declares `screen.capture@^1.0.0` and requests the `screen.capture` grant. On macOS, a focused view can call `screen.captureDisplay({})` and receive `{captureId, width, height, url}`. The root-relative URL serves the original PNG only to that view. The package owns crop, annotation, and preview state. To copy or save the edited pixels, call `screen.prepareCaptureExport({captureId, action})` and pass its single-use lease and a PNG byte array to `bridge.upload(leaseId, bytes)`. The native `plugin_upload` command binds the raw body to the same session and checks the permitted dimensions, live grants, and destination. The host limits images to 40 million pixels and transfers to 32 MiB. Ordinary view requests have a ten-second deadline. Export has up to two minutes for the save dialog.

`screen.setCapturePinned({captureId, pinned})` controls the current Snap view's always-on-top state. `screen.releaseCapture({captureId})`, view closure, expiry, or revoke releases the source image. On Windows, the package invokes `screen.openSystemCapture({})` using the declared capability. The original `screen.system-capture` declaration remains recognized on Windows.

### Pinned images (macOS, capability 1.1)

`screen.prepareCaptureExport({captureId, action: "pin"})` issues the same single-use lease for a pinned image. The uploaded PNG is validated like a copy or save, then shown in its own frameless always-on-top window that the host owns: a drag region, a close control and nothing else. The result is `{cancelled: false}`. A pinned image outlives the view that created it and cannot be inspected, listed or closed through the Bridge; closing its window, disabling, updating or uninstalling the package releases it. The host allows sixteen pinned images and 128 MiB of retained pixels in total; beyond that the upload fails with `screen.pinLimit`. A window larger than the display is scaled to fit.

### Text recognition (macOS, capability 1.1)

| Bridge method | Input | Result value |
| --- | --- | --- |
| `screen.ocrCapability` | `{}` | `{available, languages, reason}` |
| `screen.startCaptureOcr` | `{captureId, region: {x, y, width, height}}` | `{jobId}` |
| `screen.captureOcrStatus` | `{jobId}` | `CaptureOcrJob` or `null` |
| `screen.cancelCaptureOcr` | `{jobId}` | `null` |
| `screen.clearCaptureOcr` | `{jobId}` | `null` |
| `screen.copyCaptureText` | `{text}` | `null` |

Call `screen.ocrCapability` once per view. It reports `available: false` with a `reason` where no native recognizer is compiled, including Windows; hide recognition controls there. The region uses source-image coordinates inside the retained capture. The host crops the original pixels, so annotations never reach the recognizer, and starts one job per view. Recognition has a 30-second native deadline and returns through `CaptureOcrJob`: `{jobId, revision, status, result, error, expiresAtMs}` with status `recognizing`, `completed`, `failed` or `cancelled`. Each method keeps the ordinary ten-second request deadline, so poll `screen.captureOcrStatus` while the job is recognizing; there is no host-to-package event. `result` is `{width, height, lines: [{text, bounds, confidence}], warnings}`. A job expires after ten minutes, a new job replaces the previous one, and a replaced, cancelled or cleared job never publishes late text. A result larger than 512 KiB fails with `resourceLimit`. Starting another job, cancelling and clearing all return `null` or a new handle, never another view's text.

`screen.copyCaptureText({text})` places up to 64 KiB of text on the clipboard under the same `screen.capture` grant; use it for the explicit Copy action on edited recognition results. Recognized text is never written to diagnostics.

## Installed File development capability

`documents.convert@^1.0.0` and its corresponding `documents.convert` grant are available in the isolated macOS debug host with the File engine feature and its development asset setting. `documents.chooseInput({})` opens a native file picker and returns a nullable `DocumentInput` with an opaque ID, filename, direction, and size. `documents.start({id})` opens a destination picker and returns a nullable `DocumentJob`. The package reads it with `documents.status({id})`, cancels with `documents.cancel({id})`, and reveals a completed file with `documents.reveal({id})`. Pickers have a two-minute request deadline. The host owns source authorization, staging, the existing hidden engine lease, output validation and publication. Jobs belong to their originating view and receive cancellation on close or disable. The QA engine is bundled with the debug host. The independently distributed engine continues to use the signed engine release policy.
