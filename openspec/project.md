# Zero Project Context

## 当前源码增量（2026-12-30）

维护者用真实密钥签出了四个官方候选包和一份仅供预览的宿主构建清单，公开验证全部通过，详见[验证记录](changes/enable-zero-host-updates/verification.md)。源码改动只有一处：信任表条目 `watson-ed25519-2026` 加上 `hostReleases: true`。签名产物在仓库外，未发布，`releaseApproved` 仍为 false，官方市场包仍不能安装。真机走查用隔离的 `pnpm dev:plugins` 启动，维护者确认扩展管理页显示「可升级到 0.1.1」与「已验证」，「继续升级」与「取消升级」的来回走通；导入已签包后的逐包显示尚未记录。

## 当前源码增量（2026-12-28）

宿主升级的只读预检查进入源码，对应 [enable-zero-host-updates](changes/enable-zero-host-updates/tasks.md) 的 1.1–1.3，验证与未验收项见[验证记录](changes/enable-zero-host-updates/verification.md)。目标构建清单由构建自己报出（Rust 示例 `host_capabilities`，`pnpm package:desktop` 构建后写入 `build/host-build/`），签名后才成为宿主认可的目标；只有信任表里显式标了 `hostReleases: true` 的发布者能签它；那一轮现有条目都没有这个标记（2026-12-30 起维护者条目已带，见 2026-12-30 一节）。`plugins::host_upgrade` 验签并绑定平台、架构、配置和版本后，用 P1 的同一个选择器对目标构建重算，逐包给出兼容、需更新、暂无兼容版本或未知；目标未通过验证时全部为未知，不能继续。扩展管理页的「Zero 更新」区展示报告，「继续」只记录对这一份报告的确认，注册表变化后失效。这一步不联网、不下载、不安装，正式构建还没有目标构建的来源，Tauri updater 未引入。真实桌面流程尚未查看，界面走查用的是浏览器加模拟 IPC（2026-12-30 真机上已显示「已验证」，见 2026-12-30 一节）。

## 当前源码增量（2026-12-13）

桌面主线转为官方插件计划，见 [ADR 0003](../docs/adr/0003-host-upgrades-and-preinstalled-plugins.md)。P1 独立版本化与 P2 更新生命周期已落入源码：`src-tauri/src/plugins/market/{history,selection}.rs` 按宿主、API、平台、运行时与实际能力选择最高兼容版本，`src-tauri/src/plugins/updates/` 实现检查提醒、权限审批、空闲/重启切换、首次激活验证、失败回滚、主动降级与可信紧急禁用。P3 五工具迁移进行中，P4 的进展见上，P5 发行验收未开始。宿主发布者信任表已登记维护者公钥但没有官方签名包、公开 Web runtime 关闭、没有已发布的官方包（官方签名包只有 2026-12-30 起维护者本地签出的候选，见 2026-12-30 一节）。

官网当前生成 56 个公开页面及 2 个错误页，含与桌面共用 `market.json` 目录的 `/plugins/`、`/en/plugins/`。下方按日期保留的旧数量属于历史快照。

## 当前源码增量（2026-11-08）

新增二维码、文本整理、哈希、JavaScript 正则、SQL、日期计算、安全随机密码及 Cron 八工具。当前注册表为 17 工具，开发／图片／文本／日期与计算分别为 10/4/2/1，生成 54 个公开页面及 2 个错误页，独立反馈为 18 个默认关闭的稳定线程。下方按日期保留的旧数量属于历史快照。

规则和显式契约位于 `website/src/lib/web-tools/`，新工作区为 `EverydayWorkspace.astro`，生命周期与按需 Worker 在 `scripts/web-tools/everyday-*`、`qrcode-process.ts`，双语内容为 `content/everyday-*`。QR 和哈希复用固定开源依赖，SQL 词法适配保留上游 MIT 许可，Cron 使用真实 Spring 7.0.10 与已定义 Unix DST 夹具。维护者确认 Spring 月末偏移支持 L-1 至 L-27。输入与结果仅保留在页面内存，初始资产及按需代码仍需网络。

[实施与验收记录](changes/add-web-everyday-tools/evidence/implementation.md) 分别记录源码、自动化与真实设备证据。macOS 27.2 / Safari 27.2 已完成八工具代表性输入、复制、下载、时区、取消及文件边界的原生验收；真实 iPhone 验收仍待完成。网站上线状态独立核验。


2026-10-30 Unicode 增量：官网源码新增开发类 Unicode 转义转换，当前九个在线工具、十个默认关闭的反馈线程，生成 38 个公开页面。实施与设备边界见 [Unicode 实施记录](changes/add-web-unicode-tool/evidence/implementation.md)。下方 2026-10-23 的目录数量和证据快照保留原日期。


Updated: 2026-12-13 (desktop, plugin program, browser toolbox and feedback map). Read [AGENTS.md](../AGENTS.md), [PRODUCT.md](../PRODUCT.md) and [the current project overview](../docs/project-overview.md) before proposing changes. This file describes the live source architecture; existing change artifacts can contain earlier names or superseded designs.

## Product and stack

Zero is a cross-platform desktop toolbox with independent, pluggable tools accessed from the menu bar / system tray. A compact `tray` window supports quick actions, `main` contains full tool and preferences views, `about` remains separate, and plugins have dedicated surfaces/native menus. The five bundled tools are Zero Snap, Zero Awake, Zero Paper, Zero Launch, and Zero File.

The independent Astro website also provides seventeen browser-local tools across development, image, text and date-calculation. Optional moderated feedback is a separate Node service. These projects have separate dependencies, lockfiles, verification and delivery; browser tools are not automatically desktop plugins.

Current product priority: the independent plugin program in [ADR 0003](../docs/adr/0003-host-upgrades-and-preinstalled-plugins.md). Independent versioning (P1) and the update lifecycle (P2) are implemented in source and the migration of the five tools to installable packages (P3) is in progress. The read-only host upgrade pre-check (P4, tasks 1.1–1.3) is in source, while installing host updates (P4, section 2) and signing, release and device acceptance (P5) have not started. The maintainer's hands-on review of the five desktop tools continues inside that work. Scope follow-up changes around observed friction, preserving compact tray actions and full main-window workspaces. This direction does not authorize publishing, release-key provisioning, opening the public runtime or new feature implementations.

Desktop stack: Tauri 2, Rust 2021, React 19, TypeScript 5.8, Vite 7, pnpm 10.33.0. Website: Astro 7 / TypeScript 5.9. Feedback: Hono / pinned Waline / PostgreSQL, with local synthetic PGlite tests. Prefer Node 24+ across all projects; website/feedback require it, while desktop dependencies also allow Node 22.13+ on 22.x. The current package/Tauri/Cargo version is 0.1.0; verify it again for release work. Mobile is a future consideration, not a delivered desktop platform.

## Source ownership

| Concern | Source |
| --- | --- |
| Lazy window routing | `src/main.tsx`, `src/appShell/appSurface.ts` |
| Tray/main (tools/preferences)/about shells | `src/App.tsx` |
| Frontend plugin composition | `src/appShell/bundledPluginModules.ts`, build-selected `bundledPluginCatalog.*.ts` |
| Host contracts, registry/market UI, Extension Bridge | `src/core/pluginHost/` |
| Preferences, localization, storage | `src/core/preferences/` |
| Surface activity | `src/core/windowing/`, `src-tauri/src/services/surface_activity.rs` |
| Plugin-owned frontend | `src/plugins/{screenshot,caffeine,bingWallpaper,quickLauncher,file}/` |
| Native composition and IPC registration | `src-tauri/src/bundled_plugins.rs`, `src-tauri/src/lib.rs` |
| Thin commands and native services | `src-tauri/src/commands/`, `src-tauri/src/services/` |
| Package security and runtime | `src-tauri/src/plugins/` |
| Plugin market history, version selection and update transactions | `src-tauri/src/plugins/market/`, `src-tauri/src/plugins/updates/`, `src/core/pluginHost/pluginUpdates.ts` |
| Shared native OCR and diagnostics | `src-tauri/src/services/ocr/`, `src-tauri/src/services/diagnostics/` |
| Website catalog, guides and routes | `website/src/content/`, `website/src/pages/` |
| Browser tool rules and adapters | `website/src/lib/web-tools/`, `website/src/scripts/web-tools/`, `website/src/components/webTools/` |
| Feedback contracts, facade and persistence | `feedback/shared/`, `feedback/server/` |

Core cannot import concrete plugins; plugins cannot import peers. Host coordinators own cross-plugin behavior. Bundled plugins are build-time modules; installed third-party packages cannot dynamically load Rust code.

Full source builds include five tools; standard includes four without File, and core has none. Current trial packaging uses core/standard. Public Web Plugin API v1 runtime remains disabled; macOS debug development overrides and legacy package/process runtime support are separate from public release readiness. See [protocol status](../docs/plugins/protocol-v1.md).

## Window model

- `tray`: initially hidden 400 × 500 quick panel defined in `tauri.conf.json`.
- `main`: 920 × 660 (minimum 760 × 520) tool home/settings view created by `commands/app.rs`; `show_preferences_window` redirects here through retained revisioned navigation.
- `about`: resizable 500 × 560 (minimum 420 × 360) identity surface, with compact default content and expandable details.
- `capture`, `pin-*`: macOS screenshot editing and pinned results.
- `launcher`, `paper`: dedicated tool surfaces. Snap/Awake use native menus; the old `snap-menu` WebView is removed.
- `zero-file-engine`: hidden isolated document engine, with separate `file-engine.json` capabilities.
- Unknown frontend labels fall back to the tray surface. `src/main.tsx` handles the File engine label specially.

Keep capabilities and command caller checks aligned with new window labels. Preserve focus/blur, transient-window coordination, and cleanup semantics.

## Native and IPC boundaries

Rust owns system/process/file work, permissions, resource bounds, authoritative state, and native windows. React owns rendering and interactions. File conversion code executes in an isolated WebView using Rust-mediated staging, leases, cancellation, and output validation.

Use explicit symmetric Rust/TypeScript contracts, `serde` serialization, typed `Result` errors, and `unknown` narrowing instead of TypeScript `any`. Preserve each existing wire format: new screenshot session/media/lease structs use `camelCase`; some older capability/start responses use snake_case.

Screenshot media is raw IPC, not Base64 JSON: `init_screenshot_session` returns a media descriptor; `read_screenshot_media` reads authorized bytes; `prepare_screenshot_commit` returns a one-use lease; `upload_screenshot_commit` consumes PNG bytes with lease/session/action headers. Source-of-truth contracts live in `services/screenshot.rs`, `commands/screenshot.rs`, `captureTypes.ts`, and `captureSerialize.ts`.

## Plugin release and update program

The host and each official tool version independently from `0.1.0`. A tool's release version is its `src/plugins/<tool>/package/manifest.json`; host tags are `v<version>` and tool tags are `<tool>-v<version>`. `market.json` keeps a v1 list for old clients and an optional `historySha256` pointer to immutable release-history shards under `market-history/v1/`.

- Version selection picks the highest release that is newer than the installed version, compatible with the current host build, not withdrawn and not emergency-disabled, and explains why a newer release is not offered. Rust is the final judge; the TypeScript market model mirrors its response.
- The update lifecycle is host-managed: a check 30 seconds after launch and then every 24 hours with a 15-minute retry after failure, per-version skip, permission review, idle or restart switching, per-plugin recovery points in the registry journal, first-activation verification, rollback, user-initiated downgrade and signed emergency notices. Only a management window changes preferences or submits updates.
- Online and offline packages share one verification: publisher signature, digest, identity, compatibility and permissions, checked against the `pluginId/version/sha256/registryRevision` the user confirmed. A market refresh never installs, downgrades or enables a plugin by itself.
- `PUBLIC_WEB_RUNTIME_ENABLED` stays false for third-party packages. Official `zero.*` packages run under a separate gate decided per identity against `src-tauri/plugin-publishers.json`, which now lists one maintainer publisher for the five official identities. No official package has been signed with the matching private key yet, so the normal host has still not run an official package. Source completion is not release approval, and the File engine keeps its own approval policy.

Decisions: [ADR 0001](../docs/adr/0001-independent-plugin-updates.md), [ADR 0002](../docs/adr/0002-plugin-release-history.md), [ADR 0003](../docs/adr/0003-host-upgrades-and-preinstalled-plugins.md). Terms: [CONTEXT.md](../CONTEXT.md).

## Platform and release boundaries

- Snap: macOS custom capture/editor, smart window candidates, free selection, dimensions/radius, editable annotation objects/properties, undo/redo, copy/save/pin and shared Vision OCR. Windows remains system-launcher-only; Linux capture is unsupported. Mixed-DPI and window lifecycle still require device evidence.
- Awake: macOS managed `caffeinate -d -i`; Windows `SetThreadExecutionState`; other platforms unsupported.
- Paper: bounded Bing metadata/image fetch and cache; platform wallpaper adapter. Linux depends on the desktop backend and has no current CI/device claim.
- Launch: macOS application bundles and Windows Start Menu entries; indexed IDs mediate launch/focus/settings actions. Linux/mobile unsupported; raw search queries are not persisted.
- File: built-in PDF→DOCX on macOS/Windows, with scanned-page Vision OCR currently macOS-only; built-in DOCX→PDF on macOS 11+. Editable text is not a promise of original-layout fidelity. Optional LibreOffice/Word compatibility providers are separate. Signed engine candidate 1.2.0 / run protocol 2 remains unapproved; source development requires `ZERO_FILE_ENGINE_DEV_ASSETS=1` in a debug build. See the [engine guide](../docs/plugins/zero-file-offline-engines.md).

Preserve `com.watson.ztool` for upgrade compatibility. Canonical storage is `~/.zero` and `zero.preferences.v1`; legacy `.ztool` and `ztool.preferences.v1` remain migration inputs. Preferences retain at least one visible tool, system/Chinese/English language choices, and native autostart behavior.

## Browser toolbox and feedback

`website/src/content/web-tools.ts` is the catalog: timestamp/json/base64/diff/unicode/hash/regex/sql/password/cron in development, image-converter/image-watermark/image-compressor/qrcode in image, markdown/text-cleanup in text, and date-calculator in date-calculation. The `/plugins/` and `/en/plugins/` catalog pages share the desktop `market.json` catalog. Preserve Chinese `/tools/` and English `/en/tools/`, existing desktop guide URLs, explicit categories, shared guides, canonical/hreflang, sitemap/AI indexes and preview/error noindex. Current generation asserts 56 public pages and two error pages in `website/tests/discovery-output.test.mjs`; verify actual routes when changing the catalog.

Browser domain code has no desktop IPC dependency. Keep input/output local, heavy work in cancellable bounded Workers, revision checks against stale results, and Blob/Worker cleanup. Network loads for site assets/codecs/fonts remain necessary. Markdown has an opt-in single local draft and explicitly authorized external-image requests; do not broaden those exceptions to other tools or claim complete offline operation. PDF export remains searchable text with declared font/resource limits. Image outputs have explicit format/metadata/resource policies; real iPhone and full Safari image acceptance remain separate from Chrome or Markdown Safari checks.

Feedback is disabled by default, click-loaded in a cross-origin iframe, and independent of tool computation. Pass only stable thread/locale context; never attach tool input/results. Eighteen stable threads cover the directory and seventeen tools, shared across locales. Anonymous plain-text submissions require moderation; only the owner replies. Preserve the service's GPL-2.0-only boundary and separate deployment, retention, cost/qualification and device gates. See [website maintenance](../docs/website.md) and [feedback maintenance](../feedback/README.md).

## Change workflow

For non-trivial behavior changes, produce a proposal with the user problem, scope, non-goals, affected surfaces, platform implications, and verification plan. Describe both Rust and TS sides of IPC changes and split tasks into verifiable plugin-scoped steps. Specifications should express observable behavior.

Check overlapping active changes before proposing new work. As of 2026-12-13 there are 48 active changes with 241 of 1458 tasks unchecked; the detailed snapshot is in the project overview. Main specs currently cover only the shell and caffeine duration; many implemented capabilities still live in unarchived change deltas. A checked task is not proof of packaged/runtime readiness. Do not archive or sync specs as an incidental part of a review.

For MODIFIED requirements, retain existing scenario identifiers and full scenarios. Branding can change scenario bodies without silently dropping baseline scenarios. Changes depending on a new spec must be synced/archived in dependency order when requested.

## Verification

Follow `AGENTS.md` for scoped desktop, website and feedback commands. `pnpm test` compiles fixtures before recursive discovery; do not replace it with raw Node test execution. Run fixture-preparing jobs serially and strict OpenSpec validation for context/artifact changes. UI, shortcuts, screenshot geometry, focus, autostart, native printing, packaged engine install, real Safari/iPhone downloads, hosted feedback and resource/performance budgets need separate evidence. Report unavailable checks explicitly; keep documentation-only validation distinct from functional regression.
