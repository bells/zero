# Zero Memory

## 2026-12-30 源码增量

- 维护者用真实私钥签出了四个官方候选包（`zero.{snap,awake,paper,launch}-0.1.0.zplugin`，sidecar 在 `build/plugin-tools/archives/`）和一份宿主构建清单（`build/host-build/dev/host-build.json.signed.json`，0.1.1、core、macos、aarch64、11 项能力，变更说明写明仅预览）。公开 `verify` 全部通过；产物在仓库外，未发布，`releaseApproved` 仍为 false。记录见[宿主升级验证记录](openspec/changes/enable-zero-host-updates/verification.md)。
- 源码改动一处：信任表 `watson-ed25519-2026` 加 `hostReleases: true`。既有 Rust 测试不依赖「没有条目带标记」这一事实：`plugin_host_build` 只断言表可解析，`host_upgrade` 的夹具密钥 `synthetic-only` 不在表里。
- 清单的 0.1.1 是手改的：`create` 写 0.1.0，预检查要求目标更高，五个包的宿主范围是 `>=0.1.0 <0.2.0`。用 0.2.0 会让所有包不兼容。
- 签名工具只读无口令的 PKCS#8 PEM、16 KiB 以内的真实文件，拒绝符号链接、`ssh-keygen` 的 OpenSSH 格式和带口令的 PEM；这几种失败在命令行上是同一句 `Cannot load private key`。
- 真机走查用 `pnpm dev:plugins` 加 `ZERO_DEV_HOST_BUILD`。隔离数据目录 `build/plugin-dev/home/.zero` 里仍是早先的四个 `example.*` 预览包；清单声明公开运行时关闭，按代码它们会在目标构建上因运行时门禁（`runtime.unsupported`）判为不兼容。已签的 `zero.*` 包尚未导入。维护者确认扩展管理页显示「当前 0.1.0 → 可升级到 0.1.1」与「已验证」，这是 Rust 端用编入的信任表验签并绑定真实密钥清单的原生证据；「继续升级」→「已确认这份报告…」→「取消升级」的来回也走通（维护者确认）；导入后的逐包显示尚未记录。

## 2026-12-28 源码增量

- 宿主升级的只读预检查入源码（P4 任务 1.1–1.3）：目标构建清单 → 验签并绑定平台、架构、配置和更高版本 → 用 P1 的同一个选择器对目标构建重算 → 逐包给出兼容、需更新、暂无兼容版本或未知。入口 `src-tauri/src/plugins/host_upgrade.rs`，前端 `src/core/pluginHost/{hostUpgrade.ts,useHostUpgrade.ts,HostUpgradePanel.tsx}`；记录见 [预检查验证记录](openspec/changes/enable-zero-host-updates/verification.md)。
- 宿主发行权与插件身份授权彼此独立：信任表条目要显式写 `hostReleases: true` 才能签宿主清单。维护者条目在本轮尚未加，所以那一轮没有清单能通过验证，界面只出现「无法验证」路径（2026-12-30 已加，见上）。签名是独立步骤（`pnpm host:build sign`），私钥在仓库外。
- 目标构建清单由 Rust 示例 `host_capabilities` 自报，能力规则只在 `providers::implemented_capabilities`；`buildId` 是签名载荷的 SHA-256，不是版本号。`package:desktop` 把未签名清单写到 `build/host-build/`，不进安装包。Rust 与 Node 用共享夹具比对载荷字节。
- 确认只记录 `{targetVersion, buildId, registryRevision}`，注册表变化即 `hostUpgrade.stale`；同意升级宿主不等于同意插件更新。三个命令仅 `main` 窗口可用。目标未通过验证时全部插件为未知，不能继续，也不拿当前环境的能力代替目标构建。
- 正式构建没有目标来源，报告命令返回空；debug 用 `ZERO_DEV_HOST_BUILD=<已签名清单的绝对路径>` 预览。不联网、不下载、不安装，Tauri updater 未引入，任务 2.1–2.4 未开始。
- 未验收：真实桌面流程（自动化工具没有辅助功能权限，界面走查是浏览器加模拟 IPC）、已验证目标的原生路径（2026-12-30 真机上已显示「已验证」，逐包显示待记录）、Windows。
- OpenSpec 为 48 个活跃变更、1458 项任务、235 项未勾选。

## 2026-12-14 源码增量（12-20 复核）

- P3 第 5 节的机制层入源码：standard 预装种子、显式恢复、旧静态记录迁移与故障恢复。入口 `src-tauri/src/plugins/preinstall.rs`，前端 `src/core/pluginHost/` 的恢复区，组装命令 `pnpm package:preinstall`；记录见 [预装种子记录](openspec/changes/enable-core-market-tools/evidence/preinstall-seed-2026-12-14.md)。任务 5.2–5.4 已勾选，5.1 与 5.5 开放。
- 种子判定：全新数据目录直接装入并启用；已有包记录保留；旧静态记录沿用启用意图；卸载过的不回种；注册表早已存在但缺席的只提供显式恢复。来源 `preinstalled` 只表示出处。首次写入前留下 `registry.backup.json`，因为 `v0.1.0` 宿主不认识这个来源值。
- Snap 独立包的钉图与 OCR 已进入源码（2026-12-20）：`capture_runtime.rs` 的 `pin` 导出动作、宿主自有的 `plugin-pin-*` 置顶窗口和按视图的 OCR 作业，`screen.capture` 能力 1.1.0；`screen-capture` 特性带入 macOS Vision。`examples/snap_package_smoke.rs` 是真实进程冒烟；维护者真机手势、屏幕录制授权和 Windows 仍未验收，记录见 [钉图与 OCR 记录](openspec/changes/enable-core-market-tools/evidence/snap-pin-ocr-2026-12-20.md)。
- 种子只在不含 `bundled-tools` 的构建运行。正式 standard 仍是静态模块。切换 5.5 还差两个前提：官方签名包（信任表已于 2026-12-20 登记维护者公钥，待维护者用对应私钥签出官方包）和包形态下工具的承载方式（视图窗口形态、托盘贡献、快捷键尚未接通）。
- 运行时门禁于 2026-12-20 拆成两道。公开运行时 `PUBLIC_WEB_RUNTIME_ENABLED` 仍为 `false`，只决定第三方身份的包能否运行；官方包门禁 `OFFICIAL_PACKAGE_RUNTIME_ENABLED` 让身份恰好被宿主信任表授权的 `zero.*` 包在正式构建里也能运行。判定入口 `protocol::package_runtime_enabled`，兼容性检查、市场版本选择、后台事件和包检查都按包判定，字节的发布者签名仍单独校验。信任表为空时没有包因此获得许可；登记维护者公钥后五个官方身份适用官方门禁，字节签名仍单独校验。记录见 [门禁记录](openspec/changes/enable-core-market-tools/evidence/official-runtime-gate-2026-12-20.md)。
- 承载方式的现行规范：`standardize-zero-plugin-protocol` 规定 main/tray 贡献只是入口，内容由宿主打开独立 WebView 工具窗口，主面板和托盘显示入口与会话状态；`contributes` 里的 commands、keybindings、statusBarItems 目前只有校验，宿主不执行，四个工具包也都没有声明。把包视图内嵌进托盘或主窗口需要 Tauri 的 `unstable` 特性（`Window::add_child`），并与上述规范和 P3 设计里“不用 iframe 或把动态脚本导入 main/tray”相悖。2026-12-20 已就“沿用独立窗口并做实声明式贡献，还是改规范走内嵌”向维护者提问，尚无答复。
- 开发验证两条路：debug 的 `ZERO_PREINSTALL_DIR` 加 `example.*` 预览包；或把已组装的目录经 `package:desktop --profile core --debug --preinstall <目录>` 打进 debug 安装包（`scripts/preinstall-bundle.mjs`，构建前后各有门禁，目前只用于开发验证）。2026-12-20 用真实 `.app` 验证了 macOS 的安装器资源目录分支，记录见 [预装打包记录](openspec/changes/enable-core-market-tools/evidence/preinstall-packaging-2026-12-20.md)。Tauri 会把资源同时复制到 Cargo 输出目录，那里的裸可执行文件启动时也能读到。
- OpenSpec 为 48 个活跃变更、1458 项任务、238 项未勾选。

## 2026-12-13 源码增量

- 桌面主线是官方插件计划，决策与顺序见 [ADR 0003](docs/adr/0003-host-upgrades-and-preinstalled-plugins.md)：P1 独立版本化与 P2 更新生命周期已落入源码，P3 五工具迁移为独立包进行中，P4 的只读预检查见 2026-12-28，P5 签名、发行、真机验收未开始。
- 源码入口：版本选择 `src-tauri/src/plugins/market/{history,selection}.rs`，更新事务 `src-tauri/src/plugins/updates/`，前端 `src/core/pluginHost/pluginUpdates.ts`，单工具发行 CLI `pnpm plugin`（`scripts/plugin-packages/`）。五个工具都有 `src/plugins/<tool>/package/` 独立包源码，与内置静态模块并存，托盘/主窗口仍渲染静态模块。
- 发行门禁仍未打开：`src-tauri/plugin-publishers.json` 已登记维护者公钥但尚无官方签名包、`PUBLIC_WEB_RUNTIME_ENABLED = false`、GitHub 无 Release、`market.json` 无可安装条目。源码完成不等于发行批准。
- 电源读取：`PowerReader::read()` 在槽位被占时立即返回 unknown，只用于轮询和 SDK 快照；准入与条件更新这类必须在返回前生效的决策用 `read_fresh()`，在有界时间内等自己的读数。读取器忙不等于读数未知。
- 时序类测试用依赖顺序断言，不用墙钟预算：让持锁方等待被测操作返回后再放锁，而不是断言"若干毫秒内完成"。
- OpenSpec 为 48 个活跃变更、1458 项任务、241 项未勾选，主 specs 仍两项。

## 2026-11-08 日常在线工具源码增量

- 当前源码为 17 工具，开发／图片／文本／日期与计算 10/4/2/1，54 个公开页面及 2 个错误页，18 个默认关闭反馈线程。八个新增 slug 为 qrcode、text-cleanup、hash、regex、sql、date-calculator、password、cron。
- 实现入口为 `website/src/content/everyday-*`、`components/webTools/EverydayWorkspace.astro`、`lib/web-tools/everyday-contracts.ts` 与逐工具规则、`scripts/web-tools/everyday-*` 和 `qrcode-process.ts`。沿用 Result/JobRunner，按需依赖、主线程预检与 Worker 权威校验、revision 和资源释放。
- 维护者确认 Spring L-n 首版限定 n=1–27，避免 7.0.10 参考实现的大偏移非递增行为。SQL 实库、Safari/iPhone 与自动化状态分别见 [实施记录](openspec/changes/add-web-everyday-tools/evidence/implementation.md)。macOS 27.2 / Safari 27.2 已完成八工具原生代表性验收，真实 iPhone 仍待完成。下方旧数量保留历史日期。


更新：**2026-12-30**，源码核对至信任表 `hostReleases: true` 与对应的文档同步。这里保留当前工作地图与稳定决策，不堆叠旧测试数字或提交状态。完整来源、任务数量和历史验收链接见 [项目全景](docs/project-overview.md)；协作要求见 [AGENTS.md](AGENTS.md)。

## 产品方向

- Zero 是跨平台桌面工具箱，从状态栏 / 系统托盘快速使用各个独立可插拔的插件工具。紧凑快捷入口与完整主窗口工作区承担不同任务。
- 桌面当前五工具：Snap、Awake、Paper、Launch、File。**当前主线是官方插件计划**：宿主与工具独立发版，用户从市场按需安装、更新和卸载。维护者对五个工具的重新体验在该计划内继续；先复现实际体验问题，再做可验证的小范围改动，不据此扩张为全面重写。
- 官网已是独立 Astro 产品站 + 在线工具箱，不再是未来计划。17 工具涵盖开发、图片、文本、日期与计算（10/4/2/1）；桌面与网页独立交付，网页工具不自动等于桌面插件。
- README 保持完整中英文；产品原则在 [PRODUCT.md](PRODUCT.md)。准确区分源码实现、打包内容、设备验收与生产部署。

## 三个工程与组合边界

- 桌面 `src/` + `src-tauri/`：React 19 / TypeScript / Vite，Tauri 2 / Rust 2021。
- 官网 `website/`：Astro，独立 package/lockfile/build，不依赖桌面 IPC 或 File 引擎。
- 可选反馈 `feedback/`：Node/Hono/Waline/PostgreSQL，独立 package/lockfile/build、部署和 GPL-2.0-only 许可；本地 PGlite 只作合成数据验证。
- 五插件目录为 `src/plugins/{screenshot,caffeine,bingWallpaper,quickLauncher,file}`，ID 为 `zero.snap/awake/paper/launch/file`。
- 前端组合：`src/appShell/bundledPluginModules.ts` + 构建选定的 `bundledPluginCatalog.*.ts`；原生状态/lifecycle/诊断：`src-tauri/src/bundled_plugins.rs`；command/protocol 注册：`lib.rs`。
- `src/core/` 不导入具体插件，插件不互相导入。共享窗口、状态栏、快捷键、导航、OCR 由宿主协调；typed IPC 逐项匹配 serde，禁止 TS `any`。
- 内置插件是编译期可信模块。full 五工具，standard 四工具（无 File），core 无工具；当前试用打包为 core/standard。可插拔不意味着动态加载 Rust。
- `.zplugin` 包管理/权限 Bridge 与公开 Web API v1 分开：`PUBLIC_WEB_RUNTIME_ENABLED=false`；macOS debug 可显式 `ZERO_PLUGIN_WEB_DEV=1`，不代表发布。legacy process runtime 也不等同隔离 WebView 或 OS sandbox。

## 窗口、平台与原生流程

- `tray`：隐藏启动的 400×500 快捷面板；`main`：920×660 工具/设置工作区，设置是其中视图；`about`：500×560 独立窗口。
- 专用窗口 `launcher`、`paper`、`capture`、`pin-*`；Snap/Awake 使用原生动作菜单，`snap-menu` WebView 已移除。
- `zero-file-engine` 隐藏引擎单独处理路由和 capability，不加入 default capability。窗口变化同步核对路由、调用者、焦点、活动状态与销毁。
- Snap：macOS 自定义编辑器，属性/对象编辑与撤销重做、复制/保存/钉图、Vision OCR；Windows 仅系统截图启动器；Linux 不支持。默认 macOS `Option+A` / Windows `Alt+A`。
- 截图 raw IPC + token，导出为 prepare lease → raw PNG upload；旧 Base64 commit 文档无效。新 session/media/lease 多为 camelCase，旧响应可为 snake_case。
- Awake：macOS `caffeinate -d -i`，Windows `SetThreadExecutionState`。Paper：Rust 受控 Bing 网络、最多 10 条缓存，Linux 应用取决于桌面后端。
- Launch：macOS 应用包 / Windows 开始菜单索引；仅宿主 itemId 可启动/聚焦/打开设置，不接收任意路径/命令/URI。默认 Option+Space / Ctrl+Alt+Space。打包 release 为所含工具创建系统搜索转发入口；原始查询不持久化。
- macOS Vision OCR 为宿主共享服务，Snap 限会话选区，File 限引擎 run/page/lease，正文不写诊断。
- 用户正常 `pnpm tauri dev` 的 Snap 体验确认与代理临时 `.app` 权限预检失败是不同证据；不能将后者写成当前产品启动失败。多屏/IME/完整导出、Windows 与安装包专项仍独立保留。

## File 状态与诊断顺序

- 内置 PDF→DOCX 有 macOS/Windows 实现；扫描页 OCR 当前仅 macOS。内置 DOCX→PDF 为 macOS 11+；Windows 无内置 exporter，外部 LibreOffice/Word 是可选兼容 provider。
- `src-tauri/file-engine-policy.json`：候选 **1.3.0**、协议 **3**，approved 包列表为空、候选 false、archive digest 为 null。源码/资源准备不代表签名发布批准。
- `ZERO_FILE_ENGINE_DEV_ASSETS=1 pnpm tauri dev` 只启用 debug 源码回退，release 无效。遇到修复/重装提示先查 provider diagnostic → 已装身份/版本 → policy/签名/资产 → 隐藏 WebView readiness，不放宽 policy 消错。
- 可编辑正文不等于原版式保真。完整语料、取消/冷启动/内存、离线安装、回滚及 Windows runtime 仍有独立门禁，参见[引擎指南](docs/plugins/zero-file-offline-engines.md)。

## 官网工具、隐私与反馈

- 目录 `/tools/` / `/en/tools/`；源注册表 `website/src/content/web-tools.ts`。开发：timestamp/json/base64/diff/unicode/hash/regex/sql/password/cron；图片：image-converter/image-watermark/image-compressor/qrcode；文本：markdown/text-cleanup；日期与计算：date-calculator。
- 五个桌面说明页另计。当前生成 56 个公开页面（含双语 `/plugins/` 插件目录）+ 两个 noindex 错误页；源码目录和实际生产部署分开核实。
- 纯规则/契约 `src/lib/web-tools/`，DOM/Worker/lifecycle `src/scripts/web-tools/`，双语 metadata/guides `src/content/`，页面组件 `src/components/webTools/`（均相对 website）。
- 浏览器本地处理输入，重任务可终止、限时/限量、revision 拒绝旧结果，清空/离页回收 Blob/Worker。初次加载及按需 codec/字体仍需网络，不能宣传完整离线或零请求。
- Markdown 提供源码/预览/分屏与 Markdown/HTML/文字型中文 PDF 下载；默认不持久化，用户可主动保存一篇本机草稿。外部图默认不请求，主动许可后请求来源，无服务器代理。PDF 字体覆盖、页数、内存/输出仍有限制。
- 图片批量转换/水印/压缩共享 pipeline；当前 12,200,000 像素/单图 16 MiB/10 张候选限额，48MP 拒绝。处理结果清理源元数据，“保留原图”保留原字节；不承诺 HDR/Live Photo/原色域保真。
- 2026-10-23 Markdown 记录已有 Chrome 回归及真实桌面 Safari 27.0.1 代表性验收；真实 iPhone 仍未完成。图片的合成 12MP 实验不代替相机原片、生产工作台和真实手机内存/下载矩阵。
- 反馈默认关闭、主动点击才异源加载，仅传稳定 thread/locale，不附工具内容。18 线程（目录 + 17 工具），中英共享；访客纯文字先审后公开，仅站长回复。服务不可用不阻断计算。
- 反馈部署、费用/资格、周期清理、日志备份保留、多实例与 Safari iframe 仍有门禁；保留固定 Waline 发布材料的许可判断。维护见[官网指南](docs/website.md)、[服务说明](feedback/README.md)。

## 数据与兼容性

- 保留 bundle ID `com.watson.ztool`，当前数据 `~/.zero` 与 `zero.preferences.v1`。旧 `.ztool` / `ztool.preferences.v1` 迁移不删除，当前值优先；四个旧 ID 映射不含 File。
- Paper：`~/.zero/data/wallpaper/`；Launch：`~/.zero/data/quick-launcher/`；包：`~/.zero/plugins/`；File 暂存：Tauri app cache `file-conversion`。
- 本地诊断先看 `code/phase/outcome` 和权限上下文；不读/打印凭据、正文或用户私有数据。缓存仅清理自身拥有的数据。

## 验证与工作习惯

- 桌面版本 0.1.0，pnpm 10.33.0；统一 Node 24+（website/feedback 必需），桌面亦兼容 Node 22.13+ 的 22.x。版本/候选/任务数量每次发布前再核对。
- 根 `pnpm test` 编译 fixture 后递归运行；准备会替换 `/private/tmp/zero-tests`。不要并发准备根/官网 fixture 或写入共享 File 引擎资产。
- 根、website、feedback 分别验证，命令见 AGENTS；官网 check/test/build/test:seo/test:browser 串行。bundle 检查使用 `--output /tmp/zero-build-graph.json` 避免覆写历史证据。
- 改 `src-tauri/src/plugins/` 后另跑 core 形态：默认特性带 `bundled-tools`，不会编译 `#[cfg(not(feature = "bundled-tools"))]` 的代码。用 `CARGO_TARGET_DIR=<临时目录> cargo test --manifest-path src-tauri/Cargo.toml --locked --no-default-features --features screen-capture --lib <模块>`，并与默认特性分开统计；该形态下 `plugin_registry` 等集成测试因 required-features 不可用。
- CI 桌面 macOS/Windows，完整前端测试仅 macOS；网站 CI 在 Ubuntu 跑 Chromium。`release.yml` 已是 Package Zero/profile 打包，不再沿用旧 ZTool 发布流程描述。
- 2026-12-13：48 个活跃 OpenSpec 变更、1458 项任务中 241 项未勾选，主 specs 仍两项。校验通过不表示任务完成；保持设备门禁，未经请求不同步/归档。
- 本次只核对源码与文档并运行文档/规范检查，未重跑完整功能回归。旧测试数量、包体/RSS 与远程发布状态应查具体 evidence/实时来源，不写成无日期的当前结论。
- 提交、推送、发布、部署、spec 同步和归档按授权分别执行；本轮文档整理不包含这些交付动作。
