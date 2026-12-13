# Zero

[中文](#中文) · [English](#english) · [官网 / Website](https://www.usezero.cn/) · [在线工具箱 / Web tools](https://www.usezero.cn/tools/)

## 中文

Zero 是一个跨平台桌面工具箱，从状态栏 / 系统托盘快速使用各个插件工具。每个工具按独立、可插拔的模块组织：快捷入口处理高频操作，主窗口承载完整工具与设置。

官网同时提供无需安装的在线工具箱，在浏览器本地处理文本、图片和文档。桌面工具与在线工具独立开发、构建和交付，共用 Zero 的产品定位。

### 桌面工具箱

| 插件 | 用途 | 当前平台边界 |
| --- | --- | --- |
| **Zero Snap** | 截图、窗口选区、标注与对象编辑、复制/保存/钉图、离线 OCR | macOS 自定义编辑器与 Vision OCR；Windows 普通截图调用系统工具，新增随包离线 OCR 选区流程（真机验收待完成） |
| **Zero Awake** | 按预设、自定义时长或截止钟点保持屏幕与系统唤醒 | macOS、Windows 原生实现 |
| **Zero Paper** | 每次打开默认最新、历史缓存、下载和设为桌面；可选每日自动更换 | macOS、Windows 适配；Linux 应用壁纸取决于桌面后端 |
| **Zero Launch** | 中英文/拼音应用与系统设置搜索、启动和聚焦 | macOS 应用包、Windows 开始菜单索引 |
| **Zero File** | 本地 PDF → DOCX、DOCX → PDF | PDF → DOCX 有 macOS/Windows 实现；内置 DOCX → PDF 仅 macOS 11+，签名引擎尚未批准发布 |

桌面主要面向 macOS 与 Windows，各插件能力并不完全相同；Linux 尚无完整支持与设备验收，移动端未交付。Snap 与 File 共用本地 OCR 服务：macOS 使用 Vision；Windows 共享 OCR 与 File 桥接源码已存在，仍需本地模型/DLL 与设备验证。File 源码支持有界的正文/规则表格与合并单元格、局部图形图片及混合区域 OCR 重建；不承诺任意文档或原版式保真，原生与编辑器验收另计。

File 按转换方向记住显式引擎选择，默认内置；一个开始批次内的任务绑定同一快照，失败或不可用时不会自动改用 Word/LibreOffice。普通重试保留绑定，用户可明确换引擎后重试。Windows 内置打印 adapter 已有源码，但资格开关仍关闭，尚未完成真实 Windows 原型与设备验收。表格/图形/OCR 支持边界和待验项见[File 引擎指南](docs/plugins/zero-file-offline-engines.md)。

- 状态栏 / 托盘提供紧凑快捷入口，主窗口提供完整工具工作区和设置视图，关于窗口独立。
- 支持工具可见性、中文/英文/跟随系统、登录自启和可配置全局快捷键。
- 默认截图快捷键：macOS `Option+A`、Windows `Alt+A`；截图 OCR 默认未分配。在“偏好设置 → 键盘快捷键”或 Zero Snap 设置中可录制、清除、恢复默认，冲突或保存失败保留原设置。Launch 仍为 macOS `Option+Space`、Windows `Ctrl+Alt+Space`，本轮保持只读。
- Windows x64 OCR 随构建打包 CPU 引擎与中英文模型，不依赖 Python、额外 OCR 程序或系统语言包；普通截图保持系统工具。框选后点击识别或按 Enter，Esc 取消，结果可编辑并手动复制。实现与资源校验不等于已完成 Windows 安装包离线验收；开发/打包说明见 [Snap 维护指南](docs/snap.md)。
- 打包 release 启动后会为所包含的工具创建系统应用搜索入口；入口转发到同一个 Zero 实例，不是五个独立应用安装包。详见[打包说明](docs/packaging.md)。

**可插拔的实现边界：**五个内置插件各自拥有描述、界面、翻译与服务契约，由宿主统一注册和管理生命周期，并支持构建裁剪。它们的 Rust 能力随宿主编译；第三方不能动态加载 Rust。`.zplugin` 包管理与权限桥接已存在，但公开 Web Plugin API v1 runtime 仍关闭，不能把开发预览当作正式插件生态。参见[协议现状](docs/plugins/protocol-v1.md)。

Awake 的“自定义…”支持 1–1440 分钟，或下一次本地结束钟点；预览后确认才会开始或替换会话，重启不会恢复会话。偏好设置 → Zero Awake 提供两个默认关闭的电池保护开关：电量阈值（10%–90%，5% 步进）和系统低电量模式。两项都只在电池供电时生效；低电量时手动开始仅豁免本次阈值，不能绕过低电量模式保护。保护停止后不会自动恢复。实现与设备验收范围见[本轮证据](openspec/changes/add-awake-custom-schedules/evidence/implementation.md)。

Paper 的每日自动更换默认关闭，在主窗口的 Paper 工具设置中即时保存；仅在 Zero 运行且 Paper 启用时按北京时间检查，隐藏面板不停止任务。通过 Paper 成功应用历史图后保护至下一个北京时间午夜，关闭再开启可请求最新图；全局开机启动设置不变。本轮源码和自动检查状态、未完成的 macOS／Windows 设备验收见[实施记录](openspec/changes/refine-paper-latest-and-daily-wallpaper/evidence/implementation.md)。

当前分支的宿主和五个工具初始版本均为 `0.1.0`，供维护者体验。五个工具后续分别升级。试用打包提供 **core**（无内置工具）和 **standard**（Snap、Awake、Paper、Launch），两者均不包含 File；源码默认 full 配置包含五工具。后续官方安装包面向 macOS Apple Silicon（M 系列）和 Windows x64。下载入口见[官网](https://www.usezero.cn/download/)，产物与限制见[打包指南](docs/packaging.md)，不要将源码功能清单等同于每个安装包的内容。

体验四个内置工具请选择 **standard** 安装包。本轮正在实现“下载新 core → 独立安装所需工具 → 使用 → 停用/卸载 → 重启不回装”的完整体验；不能用旧 core 或刷新市场代替升级宿主。市场已区分介绍目录与实际可安装包：五工具介绍可显示，但尚无已发布 `.zplugin`。官网市场页面、本地签名导入和共享原生 provider 的源码进度与实际安装包、设备验收分别记录在 [core 市场变更](openspec/changes/enable-core-market-tools/design.md)。

### 官网在线工具箱

入口：[中文工具箱](https://www.usezero.cn/tools/) · [English tools](https://www.usezero.cn/en/tools/)。源码当前提供十七项工具，开发／图片／文本／日期与计算数量为 10/4/2/1：

| 分类 | 工具 | 用途 |
| --- | --- | --- |
| 开发 | 时间戳转换 | 单条/批量 Unix 时间戳、北京时间与 UTC 转换 |
| 开发 | JSON 格式化 | 校验、格式化、压缩、错误定位，保留大整数原文 |
| 开发 | Base64 与 URL 编解码 | Unicode 文本、URL 组件和本地图片编码 |
| 开发 | 文本 / 文件对比 | UTF-8 文本的行级/行内差异、并排/统一视图 |
| 开发 | Unicode 转义转换 | Unicode 与文字双向转换、emoji、单层解码与错误定位 |
| 图片 | 图片格式转换 | HEIC/HEIF 主静态图、JPEG、PNG、静态 WebP 转 JPEG/PNG/WebP |
| 图片 | 图片文字水印 | 批量单处九宫格或平铺文字水印 |
| 图片 | 图片压缩 | JPEG/WebP 质量压缩、PNG 无损优化、真实体积对照 |
| 文本 | Markdown 编辑器 | 源码/预览/分屏，下载 Markdown、独立 HTML、文字型中文 PDF |
| 图片 | 二维码生成与识别 | 精确 UTF-8 文字、PNG/SVG 导出、本地静态图片识别 |
| 文本 | 文本整理 | ASCII 空白、大小写、空行、去重和 UTF-16 排序 |
| 开发 | 文本／文件哈希 | 四种算法、预期摘要校验、256 MiB 分块文件处理 |
| 开发 | 正则表达式测试 | JavaScript 匹配、捕获组、UTF-16 位置与替换 |
| 开发 | SQL 格式化 | MySQL/PostgreSQL/SQLite 格式化与保守压缩 |
| 日期与计算 | 日期计算 | 公历日期差、整数加减与可选周末排除 |
| 开发 | 随机密码生成 | 安全随机、字符组保证与批量复制 |
| 开发 | Cron 表达式工具 | Unix/Spring、IANA 时区、未来十次时间与 DST 规则 |

工具输入在浏览器本地计算，不上传到计算服务。首次加载和按需下载算法、编解码器、字体仍需要网络；这不等于完整离线应用。Markdown 草稿默认关闭，开启后仅在当前浏览器保存一篇；外部图片须主动授权才请求来源。图片、文档和导出都有资源限额，详见各工具说明。

可选反馈是独立服务，默认关闭，主动点击后才加载异源页面；提交的反馈文字会发送到该服务，工具输入与结果不会自动附送。反馈先审后公开，服务故障不影响本地工具计算。更多边界见[官网维护指南](docs/website.md)和[反馈服务说明](feedback/README.md)。

### 本地开发

推荐统一使用 **Node.js 24+、pnpm 10.33.0**。桌面还需要 Rust stable 与平台构建工具：macOS 的 Xcode Command Line Tools，或 Windows 的 Visual Studio Build Tools / WebView2。完整平台依赖见 [Tauri 前置条件](https://v2.tauri.app/start/prerequisites/)。官网与反馈服务要求 Node 24+；桌面依赖也允许 Node 22.13+ 的 22.x 版本。

在仓库根目录执行：

```bash
# 桌面
pnpm install --frozen-lockfile
pnpm tauri dev

# 官网（独立依赖与锁文件）
pnpm --dir website install --frozen-lockfile
pnpm --dir website dev
```

`pnpm dev` 仅启动桌面前端，系统能力需通过 Tauri 运行。官网开发地址为 `http://127.0.0.1:4321/`。

需要调试 File 源码引擎时：

```bash
ZERO_FILE_ENGINE_DEV_ASSETS=1 pnpm tauri dev
```

该命令运行 Full 开发宿主和内置工具。File 使用 debug 源码引擎 `1.3.0`，协议版本为 `3`。正式引擎的批准要求见[离线引擎指南](docs/plugins/zero-file-offline-engines.md)。

要在 macOS 体验 **Core 按需安装插件**，在同一检出中构建预览包并启动独立开发宿主：

```bash
pnpm package:plugins
pnpm dev:plugins
```

在「扩展管理」导入 `build/plugin-tools/preview/` 中的 `example.*.zplugin`。也可用 `pnpm package:plugins snap` 只打包一个工具。开发宿主使用独立数据目录 `build/plugin-dev/home`。GitHub 已发布开发预览时，用 `pnpm dev:plugins --preview-market` 启动，再从市场安装。发布工作流和产物位置见[插件分发指南](docs/plugins/publishing-github-releases.md)。

### 项目结构与验证

```text
src/                  React 桌面宿主、五个独立插件、typed service 与 SDK
src-tauri/            Rust 原生服务、IPC、包管理、权限和生命周期
website/              独立 Astro 双语官网与浏览器在线工具
feedback/             独立 Node 服务、审核与存储（GPL-2.0-only）
tests/                桌面单元、集成及源码边界测试
docs/                 架构、协议、打包、官网与诊断指南
openspec/             规范、活跃变更、任务和历史验收证据
```

`src/core/` 不导入具体插件，插件之间不互相导入。桌面前端组合入口是 `src/appShell/bundledPluginModules.ts` 与按构建配置选择的 `bundledPluginCatalog.*.ts`；Rust 组合入口是 `src-tauri/src/bundled_plugins.rs`。官网纯逻辑位于 `website/src/lib/web-tools/`，不依赖桌面 IPC。

按改动范围验证；以下命令分别在仓库根目录执行，准备测试 fixture 的任务不可并发：

```bash
# 桌面
pnpm test
pnpm build
node scripts/performance/build-graph.mjs --check --output /tmp/zero-build-graph.json
cargo fmt --manifest-path src-tauri/Cargo.toml --check
cargo check --manifest-path src-tauri/Cargo.toml --locked
cargo test --manifest-path src-tauri/Cargo.toml --locked

# 官网（按顺序）
pnpm --dir website check
pnpm --dir website test
pnpm --dir website build
pnpm --dir website test:seo
pnpm --dir website exec playwright install chromium
pnpm --dir website test:browser

# 文档与规范
openspec validate --all --strict
git diff --check
```

原生交互、Windows 设备、真实 iPhone、签名安装包和线上部署需各自验证；构建通过不能替代它们。兼容升级继续保留 `com.watson.ztool`，数据使用 `~/.zero` / `zero.preferences.v1`，旧 `.ztool` 数据只迁移、不删除。

### 当前重点与维护入口

当前主线是官方插件计划：宿主与各工具独立发版，用户从市场按需安装和更新工具（[设计](docs/adr/0003-host-upgrades-and-preinstalled-plugins.md)）。独立版本化与更新生命周期已落入源码，五工具迁移为独立包正在进行，宿主自升级、签名与正式发布尚未开始，目前没有任何已发布的官方插件包。维护者对五个桌面工具的亲手体验在该计划内继续，逐插件形成可验证改动；同时维护官网十七项工具与平台边界。

[产品定位](PRODUCT.md) · [项目全景](docs/project-overview.md) · [协作规则](AGENTS.md) · [项目记忆](memory.md) · [OpenSpec 上下文](openspec/project.md) · [插件开发](docs/plugins/developer-guide.md) · [插件发布](docs/plugins/publishing-github-releases.md) · [诊断](docs/diagnostics.md)

## English

Zero is a cross-platform desktop toolbox with quick access to plugin tools from the menu bar / system tray. Each tool is organized as an independent, pluggable module: compact entry points handle quick actions, while the main window provides a full workspace and preferences.

The website also offers browser tools that process text, images and documents locally without installing the desktop app. Desktop and web tools are developed, built and delivered independently under the Zero product.

### Desktop toolbox

| Plugin | Purpose | Current platform boundary |
| --- | --- | --- |
| **Zero Snap** | Capture, window selection, annotations and object editing, copy/save/pin, offline OCR | Custom editor and Vision OCR on macOS; system capture plus a bundled offline OCR selection flow on Windows (device acceptance pending) |
| **Zero Awake** | Keep the display and system awake for a preset, custom duration or end time | Native macOS and Windows implementations |
| **Zero Paper** | Latest on each opening, cached history, download and desktop apply; opt-in daily changes | macOS/Windows adapters; Linux apply depends on the desktop backend |
| **Zero Launch** | English/Chinese/pinyin app and settings search, launch and focus | macOS application bundles and Windows Start Menu index |
| **Zero File** | Local PDF → DOCX and DOCX → PDF | PDF → DOCX implemented for macOS/Windows; built-in DOCX → PDF requires macOS 11+; signed engine release remains unapproved |

The desktop app primarily targets macOS and Windows, with different capabilities per plugin. Linux has no complete support or device acceptance; mobile is not delivered. Snap and File share local OCR: Vision on macOS; shared Windows OCR and the File bridge exist in source, subject to local model/DLL and device validation. File source supports bounded paragraph/ruled-table reconstruction with merges, local graphic pictures and mixed-region OCR. Arbitrary documents and original-layout fidelity are not promised; native and editor acceptance remain separate.

File remembers an explicit engine selection per direction and defaults to built-in. Jobs in a started batch retain their provider snapshot; failure or unavailability never silently switches to Word/LibreOffice. Ordinary retry keeps that binding; users can explicitly retry with another engine. The Windows built-in print adapter exists in source but its qualification gate is closed pending the real Windows prototype and device checks. See the [File engine guide](docs/plugins/zero-file-offline-engines.md) for table/graphic/OCR support limits and pending acceptance.

- Compact menu bar / tray actions, a full main-window workspace with preferences, and a separate About window.
- Tool visibility, English/Chinese/system language selection, login autostart and configurable global shortcuts.
- Default capture shortcut: `Option+A` on macOS and `Alt+A` on Windows; capture OCR is unassigned. Record, clear or reset either Snap binding in Preferences → Keyboard Shortcuts or Zero Snap settings. Registration/save failures preserve the previous setting. Launch remains read-only at `Option+Space` on macOS and `Ctrl+Alt+Space` on Windows.
- Windows x64 builds bundle the CPU OCR engine and Chinese/English models without Python, external OCR software or system language packs; ordinary capture retains the system tool. Confirm a selection with Recognize or Enter, cancel with Esc, and edit the result before explicitly copying. Source/resource checks do not establish installed offline Windows acceptance; see the [Snap maintenance guide](docs/snap.md).
- Packaged release builds create system application-search entries for included tools on startup. These forward to the same Zero instance; they are not five standalone application packages. See [packaging](docs/packaging.md).

**What pluggable means today:** each bundled plugin owns its descriptor, UI, translations and service contracts. The host registers plugins, manages their lifecycle and supports build-time exclusion. Native Rust capabilities are compiled with the host; third parties cannot dynamically load Rust. `.zplugin` package management and permission bridges exist, but the public Web Plugin API v1 runtime remains disabled. Developer previews do not establish a released plugin ecosystem. See [protocol status](docs/plugins/protocol-v1.md).

Awake’s Custom editor accepts 1–1440 minutes or the next local end time. Preview and confirm to start or replace a session; restarting never resumes a session. Preferences → Zero Awake offers two battery protections, both off by default: a 10%–90% threshold in 5% steps and system low power mode. Both apply only on battery power. A deliberate low-charge start overrides the threshold for that session, but never low power mode protection. Protective stops do not resume automatically. See the [implementation and device evidence](openspec/changes/add-awake-custom-schedules/evidence/implementation.md).

Paper daily changes default to off and save immediately in the main window’s Paper settings. Checks use China Standard Time while Zero is running and Paper is enabled; hiding the panel does not stop them. Historical images successfully applied through Paper are protected until the next China midnight; turning daily changes off and on requests the latest image. Launch at login is unchanged. See the [implementation record](openspec/changes/refine-paper-latest-and-daily-wallpaper/evidence/implementation.md) for source and automated checks, and the pending macOS/Windows device acceptance.

The host and all five tools on this branch start at `0.1.0` for the maintainer’s trial. The tools version independently after that. Trial packages offer **core** (no bundled tools) and **standard** (Snap, Awake, Paper, Launch); both exclude File. The default full source configuration includes all five tools. Future official installers target macOS Apple Silicon (M series) and Windows x64. Check the [download page](https://www.usezero.cn/en/download/) and [packaging guide](docs/packaging.md) for actual artifacts and limitations; the source feature list does not describe every installer.

Choose the **standard** installer to try the four bundled tools. This change is implementing the ordinary-user path: download new core, install a chosen tool, use it, disable/uninstall it, and keep it uninstalled after restart. An old core installer cannot gain native capabilities by refreshing the market. The catalog distinguishes five tool introductions from actual installable packages; no `.zplugin` has been published. Website pages, signed local import and shared native provider source are tracked separately from installer availability and device acceptance in the [core market design](openspec/changes/enable-core-market-tools/design.md).

### Browser toolbox

Open [English tools](https://www.usezero.cn/en/tools/) or [中文工具箱](https://www.usezero.cn/tools/). The current source contains seventeen tools across Development, Images, Text and Dates & calculations (10/4/2/1):

| Category | Tool | Purpose |
| --- | --- | --- |
| Development | Timestamp converter | Single/batch Unix timestamp, Beijing time and UTC conversion |
| Development | JSON formatter | Validation, formatting, compaction and error locations, preserving large integers |
| Development | Base64 & URL codec | Unicode text, URL components and local image encoding |
| Development | Text / file comparison | Line and inline differences for UTF-8 text, split/unified views |
| Development | Unicode escape converter | Text/Unicode conversion, emoji, single-layer decoding and error locations |
| Image | Image converter | HEIC/HEIF primary stills, JPEG, PNG and static WebP to JPEG/PNG/WebP |
| Image | Text watermark | Batch single-position or tiled text watermarks |
| Image | Image compressor | JPEG/WebP quality compression, lossless PNG optimization and actual size comparison |
| Text | Markdown editor | Source/preview/split views; Markdown, standalone HTML and searchable Chinese-text PDF downloads |
| Images | QR generator & reader | Exact UTF-8, PNG/SVG exports and local still-image reading |
| Text | Text cleanup | ASCII whitespace, case, empty lines, deduplication and UTF-16 sorting |
| Development | Text & file hash | Four algorithms, expected digests and incremental files up to 256 MiB |
| Development | Regex tester | JavaScript matches, captures, UTF-16 offsets and replacement |
| Development | SQL formatter | MySQL/PostgreSQL/SQLite formatting and conservative compaction |
| Dates & calculations | Date calculator | Gregorian differences, integer shifts and optional weekend exclusion |
| Development | Password generator | Secure randomness, group guarantees and batch copy |
| Development | Cron tool | Unix/Spring, IANA zones, ten future instants and explicit DST rules |

Tool inputs are processed in the browser without uploading them to a computation service. Initial loads and on-demand algorithms, codecs and fonts still need a network connection; this is not a fully offline app. Markdown draft saving is off by default and stores one document in the current browser when enabled. External images require explicit permission before contacting their origin. Images, documents and exports have resource limits described on each tool page.

Optional feedback is a separate service, disabled by default and loaded in a cross-origin frame only after a click. Submitted feedback is sent to that service; tool inputs and results are not attached automatically. Feedback is moderated before publication, and service failures do not block local computation. See [website maintenance](docs/website.md) and [feedback service](feedback/README.md).

### Local development

Use **Node.js 24+ and pnpm 10.33.0** across the repository. Desktop development also requires Rust stable and platform build tools: Xcode Command Line Tools on macOS, or Visual Studio Build Tools / WebView2 on Windows. See [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/). The website and feedback service require Node 24+; desktop dependencies also allow Node 22.13+ on the 22.x line.

Run from the repository root:

```bash
# Desktop
pnpm install --frozen-lockfile
pnpm tauri dev

# Website: separate dependencies and lockfile
pnpm --dir website install --frozen-lockfile
pnpm --dir website dev
```

`pnpm dev` starts only the desktop frontend; native features require Tauri. The website runs at `http://127.0.0.1:4321/`.

To debug the File source engine:

```bash
ZERO_FILE_ENGINE_DEV_ASSETS=1 pnpm tauri dev
```

This command runs the Full development host with its bundled tools. File uses debug source engine `1.3.0` with protocol `3`. See the [offline engine guide](docs/plugins/zero-file-offline-engines.md) for the signed engine approval requirements.

To try **Core's install-on-demand plugins** on macOS, build the previews and start the isolated development host from the same checkout:

```bash
pnpm package:plugins
pnpm dev:plugins
```

Import the `example.*.zplugin` files under `build/plugin-tools/preview/` in **Extensions**. For a single tool, run `pnpm package:plugins snap`. The development host uses its own data directory, `build/plugin-dev/home`. After a preview publication on GitHub, start with `pnpm dev:plugins --preview-market` to install from the preview market. See the [plugin distribution guide](docs/plugins/publishing-github-releases.md).

### Structure and verification

```text
src/                  React desktop host, five plugins, typed services and SDK
src-tauri/            Rust native services, IPC, packages, permissions and lifecycle
website/              Independent Astro bilingual site and browser tools
feedback/             Independent Node service, moderation and storage (GPL-2.0-only)
tests/                Desktop unit, integration and source-boundary tests
docs/                 Architecture, protocol, packaging, website and diagnostics
openspec/             Specifications, active changes, tasks and dated evidence
```

`src/core/` must not import concrete plugins, and plugins must not import peers. Frontend composition uses `src/appShell/bundledPluginModules.ts` and the selected `bundledPluginCatalog.*.ts`; Rust composition uses `src-tauri/src/bundled_plugins.rs`. Browser domain logic lives in `website/src/lib/web-tools/` without desktop IPC dependencies.

Validate the affected area from the repository root. Do not run fixture-preparation tasks concurrently:

```bash
# Desktop
pnpm test
pnpm build
node scripts/performance/build-graph.mjs --check --output /tmp/zero-build-graph.json
cargo fmt --manifest-path src-tauri/Cargo.toml --check
cargo check --manifest-path src-tauri/Cargo.toml --locked
cargo test --manifest-path src-tauri/Cargo.toml --locked

# Website, in order
pnpm --dir website check
pnpm --dir website test
pnpm --dir website build
pnpm --dir website test:seo
pnpm --dir website exec playwright install chromium
pnpm --dir website test:browser

# Documentation and specifications
openspec validate --all --strict
git diff --check
```

Native interactions, Windows hardware, real iPhones, signed installers and hosted deployments need separate verification. Successful builds do not replace those checks. Upgrade compatibility retains `com.watson.ztool`; canonical data uses `~/.zero` / `zero.preferences.v1`, with legacy `.ztool` data copied forward without deletion.

### Current focus and documentation

The current focus is the official plugin program: the host and each tool release independently, and users install and update tools from the market ([design](docs/adr/0003-host-upgrades-and-preinstalled-plugins.md)). Independent versioning and the update lifecycle are implemented in source, the migration of the five tools to independent packages is in progress, and host updates, signing and formal releases have not started; no official plugin package has been released yet. The maintainer's hands-on review of the five desktop tools continues inside that program, with scoped and verifiable changes per plugin, alongside maintenance of the seventeen browser tools and their platform boundaries.

[Product](PRODUCT.md) · [Project overview](docs/project-overview.md) · [Contributor instructions](AGENTS.md) · [Project memory](memory.md) · [OpenSpec context](openspec/project.md) · [Plugin development](docs/plugins/developer-guide.md) · [Plugin publishing](docs/plugins/publishing-github-releases.md) · [Diagnostics](docs/diagnostics.md)
