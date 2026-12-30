# Zero Plugin Protocol v1 实施状态

更新于 2026-12-28。当前宿主体验版为 **0.1.0**，开发包声明的宿主范围为 `>=0.1.0 <0.2.0`。既有安装包的原生能力取决于其构建内容。正式构建对第三方包的公开 Web runtime 门禁保持关闭；`zero.*` 官方包另按宿主的发布者信任表逐包判定，见[运行时门禁](#运行时门禁)。macOS debug 可显式设置 `ZERO_PLUGIN_WEB_DEV=1` 验证开发包。公开支持窗口须待原生验收后确认。

## 版本与文件

| 项目 | 当前规则 |
| --- | --- |
| Host | 来自 Cargo 构建版本；新兼容性 command 返回 hostVersion，不由调用方填写 |
| API | legacy `"1"` 与目标 public `"1.0.0"` 区分；不自动升级 |
| Manifest | `.zplugin` 根 `manifest.json`；无 schemaVersion 为 legacy，新格式为整数 2 |
| 插件版本 | 完整 SemVer，独立于宿主；五工具初始版本统一为 0.1.0，后续独立升级 |
| canonical IDs | `zero.snap`、`zero.awake`、`zero.paper`、`zero.launch`、`zero.file` 保留 |
| File 签名 | protocolVersion/packageVersion/hostApiRange 和现有签名 payload 不重解释；审批策略未改变 |

| Profile | Manifest / API | 当前运行边界 |
| --- | --- | --- |
| bundled | 编译期 metadata / 内部 typed commands | 五工具保留原生适配器与实际平台差异；外部包不能声明 bundled 信任 |
| legacy | 无 schemaVersion / API 字符串 `"1"` | 保留包、registry 与权限适配；历史 Bridge 契约不等于可加载的公开 Web SDK；script/binary 走独立受控进程路径，不属于 public v1，也不是 OS sandbox |
| public Web v1 draft | schemaVersion 2 / API `1.0.0` | 正式运行时关闭；仅 macOS debug 原生开发验证，Windows/WebView2 和打包验收待完成 |
| first-party File engine | 已有签名 engine profile | 独立审批、租约、capability 和版本校验；不会因 v2 manifest 或 SDK 获得批准 |

新范围语法支持完整 exact、caret、tilde 和空格 AND 比较器，必须有上界；不支持 `*`、OR、逗号、缺位数字。预发布默认排除，build metadata 不影响比较。版本数字不超过 JavaScript safe integer。旧范围保留 `*` 与 `>=完整版本`，`engines.zero` 优先于 `engines.ztool`。

[JSON Schema](../../schemas/plugin-manifest-v2.schema.json)、[TS 数据契约](../../src/core/pluginHost/protocol/contracts.ts)、[Rust DTO/验证](../../src-tauri/src/plugins/protocol.rs)、[共享样例](../../tests/fixtures/plugin-protocol/)是实现入口。JSON Schema 验结构，语义检查负责版本、身份、路径和贡献引用。Rust 是最终判断方。

```bash
node scripts/validate-plugin-protocol.mjs tests/fixtures/plugin-protocol/example.manifest.json 0.1.0 1.0.0
```

此命令只做离线校验，不安装、不批准、不执行插件；目前运行于仓库依赖环境，独立分发的作者工具仍待完成。调用宿主时使用 `pluginHostService.checkCompatibility({ manifest })`；对应 Rust `check_plugin_compatibility` 返回 profile、hostVersion、apiVersion 和逐项 issues。正式构建中，没有获宿主发布者信任表授权的身份会报告 `runtime.unsupported`。开发构建按实际宿主版本、API、平台和能力目录判断兼容性，同为 0.1.0 的旧构建缺少所需原生能力时仍会被拒绝。

安装/启动/启用时，旧包继续按 legacy 规则检查；不兼容记录保留，不能通过 enable 把不兼容状态覆盖为 ready。内部接口没有变成公开 SDK，已有 native invoke 仍保留其实际 wire naming。

完整生命周期事务、命令激活和设备门禁继续以 [实施任务](../../openspec/changes/standardize-zero-plugin-protocol/tasks.md) 为准。


## 已接入的开发运行路径

- 第三方内容使用独立原生 WebView；main/tray 只提供入口。`zero-plugin://<session>/...` 同时绑定原生窗口 label，校验路径、symlink、会话有效性，并附 CSP。仅 IPC transport 可 connect；无远程资源、iframe 或任意导航。
- 应用自定义命令总入口拒绝 `plugin-*` 调用者，例外只有 ready/invoke/cancel；Tauri 插件命令受独立 capability ACL 限制。SDK 不导入 Tauri。
- `src/sdk` 提供普通 TypeScript 注册、typed Bridge、AbortSignal/dispose；React adapter 单独导入。当前实现 storage.get/set 与宿主 UI message。network.fetch 明确返回 api.unavailable；声明式命令注册也尚未开放，不假成功。
- 会话最多 32 个、每会话 32 个在途请求；64KiB 请求、1MiB 响应、10s deadline；插件存储 1MiB。请求/session ID 只接受 1–128 位 ASCII 字母、数字、下划线与连字符。JSON 整数按数值语义接受 1 / 1.0，限制为 JS safe integer。
- SDK 取消和原生 session 撤销均阻止迟到提交；取消先于 invoke 的竞态保留 tombstone。存储在会话锁外读取、序列化并 fsync staging，提交时再次校验，然后原子替换。
- 五个内置 metadata.json 被 TS 静态 import 与 Rust include_str 共同消费，不加载工具代码。registry schema 7 保存独立 protocolManifest、单调 revision 与更新/预装日志；旧 catalog projection 只供展示，不授予 API 权限。
- 恢复内置工具与逐个启停共享按 ID 排序的操作锁；原生适配与 revision 通知在锁内完成。恢复写盘失败会还原记录，重启/迁移沿用已保存 revision；并发和故障注入已有自动测试，多窗口真实桌面验收仍待完成。

示例与复现命令见 [隔离及 notes 证据](../../openspec/changes/standardize-zero-plugin-protocol/evidence/webview-isolation.md)。`node scripts/package-plugin-author-tools.mjs` 生成可独立安装 Node 依赖的 manifest 校验工具，尚不是完整包安全验证器。未发布 npm 包。

## Legacy 迁移

无 schemaVersion 的包继续走 legacy adapter；`engines.api: "1"` 不表示公开 API 1.0。迁移时先复制源码、写新的 schemaVersion 2 manifest、用 HTML 作为 main，并把直接 native 调用改为 SDK 方法；明确列出 permissions/activationEvents。不要重写已签名 File manifest，也不要把 script/binary 改名为 webview 来绕过平台与信任边界。旧 process runtime 不是公开 v1，也不是 OS sandbox。

## 官方包身份与离线导入

`zero.*` 在结构校验中属于合法标识，但名称和结构不授予官方身份。官方 Web 包在私有 staging 快照上按实际 SHA-256 校验发布者签名，再进入安装事务；安装记录保存签名，重新启用/打开时再次检查其身份。第三方 Web 包仍按原公开运行时门禁处理。

## 运行时门禁

2026-12-20 起宿主有两道彼此独立的门禁，判定入口是 `protocol::package_runtime_enabled(plugin_id)`：

- **公开运行时** `PUBLIC_WEB_RUNTIME_ENABLED`，保持 `false`。它决定第三方身份的包能否运行；macOS debug 的 `ZERO_PLUGIN_WEB_DEV=1` 只是开发覆盖。
- **官方包门禁** `OFFICIAL_PACKAGE_RUNTIME_ENABLED`，为 `true`。身份恰好被宿主发布者信任表中某个发布者授权的 `zero.*` 包，在正式构建里也可以运行。身份在信任表里只决定适用哪道门禁；包的字节仍必须带有该发布者的签名，这项检查在市场分片加载、安装和每次记录复核时各自独立进行。

兼容性检查、市场版本选择、后台事件和包检查都按包判定。宿主能力快照多了 `officialRuntimeEnabled` 字段，表示这道门禁在当前构建是否对至少一个身份生效；信任表为空时它为 `false`；信任表登记发布者后为 `true`，但包的字节仍须带有该发布者的签名。公开运行时没有因此打开。验证见[门禁记录](../../openspec/changes/enable-core-market-tools/evidence/official-runtime-gate-2026-12-20.md)。

宿主公钥信任表为 `src-tauri/plugin-publishers.json`，当前登记了维护者的发布者公钥（`watson-ed25519-2026`，授权五个官方身份），四个官方候选包已由维护者在本地签出（2026-12-30，未发布），官方市场包仍不能安装；这里不得放私钥或测试公钥充当真实发布者。条目可以用可选的 `hostReleases: true` 另行授予宿主发行权，这与插件身份授权彼此独立，见[宿主升级预检查](#宿主升级预检查)；维护者条目自 2026-12-30 起带这个标记。本地导入应把版本化 envelope 保存为 `<完整包文件名>.signature.json` 放在 `.zplugin` 旁边，最多16KiB；市场安装直接使用条目中的同格式 `publisherSignature`。File 引擎的签名、批准表和资源测量独立保持。

## 宿主升级预检查

2026-12-28，升级前预检查进入源码，对应[任务 1.1–1.3](../../openspec/changes/enable-zero-host-updates/tasks.md)，验证与未验收项见[验证记录](../../openspec/changes/enable-zero-host-updates/verification.md)。它只回答一个问题：换到某个目标构建后，已安装的哪些包还能用。这一步不联网、不下载、不安装，也不改动插件记录；接入 Tauri updater 与安装属于后续任务。

- **目标构建清单**：一份 JSON 描述一个构建向插件提供什么：`version`、`buildId`、`platform`、`arch`、`profile`、`apiVersion`、`runtime{public,official}`、`capabilities`、`notes{zh,en}`，签名后另有 `keyId` 与 `signature`。打包时由构建自己报出这些事实，能力规则只存在于 Rust 的 `providers::implemented_capabilities`，见[打包说明](../packaging.md#本机打包)。签名载荷与插件包同风格：域 `zero.host-build-manifest\0`、u32-BE 版本、长度前缀字段、能力逐项，不签 JSON 序列化；`buildId` 是载荷的 SHA-256，所以版本相同而能力不同的构建不会共用标识。Rust 与 Node 两端以[共享夹具](../../tests/fixtures/plugin-publisher/host-build-wire-v1.json)比对载荷字节。
- **信任**：只有信任表里显式标了 `hostReleases: true` 的发布者能签宿主清单，插件身份授权不包含宿主发行权。维护者条目自 2026-12-30 起带这个标记，此前任何清单都无法通过验证。签名是单独的一步：`pnpm host:build sign <host-build.json> --key-id <id> --private-key-file <pem>` 输出 `<文件>.signed.json`，私钥仍由维护者在仓库外保管。维护者已用真实密钥签出一份仅供预览的清单，真机上显示为「已验证」，见[验证记录](../../openspec/changes/enable-zero-host-updates/verification.md)。
- **绑定**：验签之后还必须与当前宿主的平台、架构和配置一致，并且版本更高。配置由 Cargo feature 推导。任何一项不符都是拒绝（`target.platform`、`target.arch`、`target.profile`、`target.notNewer`），不会退回用当前环境的能力去代替目标构建；清单无效、摘要不符、密钥未授权和签名无效分别是 `target.manifest`、`target.build`、`target.key`、`target.signature`。
- **报告**：`plugins::host_upgrade::upgrade_report` 用 P1 的同一个选择器对目标构建重算，逐包给出 `compatible`、`needsUpdate`（带 `candidateVersion`）、`noCompatible` 或 `unknown`，并标明市场数据是 `fresh`、`stale` 还是 `unavailable`。缺少某包的发行记录时该包为 `unknown`，不猜测。内置静态工具随宿主一起替换，不列入。目标未通过验证时全部为 `unknown`。
- **界面与确认**：扩展管理页顶部的「Zero 更新」区展示变更与逐插件影响。「继续」只在目标已验证时可用，并且只记录对这份报告（`targetVersion/buildId/registryRevision`）的确认；注册表变化后确认即失效（`hostUpgrade.stale`）。同意升级宿主不等于同意任何插件更新。`get_host_upgrade_report`、`confirm_host_upgrade`、`cancel_host_upgrade` 只允许 `main` 窗口调用。
- **来源**：正式构建目前没有目标构建的来源，报告命令返回空。接入 updater 的发行源之前，只有 debug 构建可以用 `ZERO_DEV_HOST_BUILD=<已签名清单路径>` 预览。

## 钉图与文字识别

2026-12-20，Snap 独立包的钉图与 OCR 进入源码，`screen.capture` 能力升为 1.1.0；包声明 `^1.0.0` 继续兼容，正式 Web runtime 门禁不变。方法与返回类型见 [SDK 契约](../../src/sdk/README.md)，验证见[实施记录](../../openspec/changes/enable-core-market-tools/evidence/snap-pin-ocr-2026-12-20.md)。

- 钉图是导出动作 `pin`：`screen.prepareCaptureExport({captureId, action:"pin"})` 发放同一类单次租约，包经 `plugin_upload` 上传原始 PNG。宿主校验后在自己的无边框置顶窗口 `plugin-pin-<id>` 显示；窗口只能经 `zero-plugin://<id>/__zero_pin/` 读取自己的页面和像素，每次读取都重新核对包仍启用、权限仍批准、版本与摘要未变。
- 钉图窗口是宿主表面，不是包的视图：`plugin-` 前缀让命令入口默认拒绝，`pinned-image` capability 只授予拖拽，`plugin_pin_close` 是唯一放行的应用命令。钉图独立于发起它的编辑视图，关闭窗口、停用、更新、卸载时释放；上限 16 个、合计 128 MiB，超出返回 `screen.pinLimit`。
- 文字识别按作业进行：`screen.ocrCapability`、`screen.startCaptureOcr`、`screen.captureOcrStatus`、`screen.cancelCaptureOcr`、`screen.clearCaptureOcr`、`screen.copyCaptureText`。宿主从保留的原图裁剪，标注不进入识别器；每个视图一个作业，原生 30 秒超时、10 分钟过期；被替换、取消或清除的作业不发布迟到的文本，超过 512 KiB 的结果按 `resourceLimit` 失败。SDK 没有宿主到插件的事件，包用普通请求轮询。
- core 的 `screen-capture` 特性带入 macOS Vision，`services::ocr` 与 `OcrState` 在 macOS + `screen-capture` 下编译。Windows 没有包的识别提供方：探针返回不可用，其余识别方法返回 `api.unavailable`；包在 Windows 仍只调用 `screen.openSystemCapture`。

## 预装种子与旧记录

standard 的目标是随安装器携带与市场相同的签名包，并在首次启动经同一安装事务装入。该机制已进入源码（[实施记录](../../openspec/changes/enable-core-market-tools/evidence/preinstall-seed-2026-12-14.md)），预装目录也能随安装包交付（[打包记录](../../openspec/changes/enable-core-market-tools/evidence/preinstall-packaging-2026-12-20.md)），但正式 standard 构建仍使用静态工具模块：当前没有可用的官方签名包，包形态下的工具窗口、托盘贡献和快捷键也尚未接通。官方包在正式构建里的运行许可由上面的官方包门禁负责。

- 包目录包含 `preinstall.json`（`schemaVersion` 为 1，`packages` 列出 `pluginId`、`version`、`archive`、`sha256`）、`.zplugin` 归档，以及 `zero.*` 对应的 `.signature.json`。`pnpm package:preinstall <输出目录> <包>...` 组装该目录；官方包缺少所选信任配置认可的签名时整次失败，且不改动输出目录。
- 宿主对每个包重新做摘要、发布者、兼容性与解压检查，再以来源 `preinstalled` 走安装事务。该来源只表示出处，不授予任何权限。
- 全新数据目录直接装入并启用；已有包记录则保留；旧静态记录沿用启用意图迁移；用户卸载过的不再装回；其余情况只提供显式的“恢复预装工具”，不替换、不降级已安装的工具。
- 种子只在不含 `bundled-tools` 的构建里运行，带静态工具的构建不会让同一个 ID 同时出现模块和包。debug 构建可用 `ZERO_PREINSTALL_DIR` 指定目录做开发验证；非 `zero.*` 标识按普通导入处理，因此 `example.*` 预览包可以走通整条路径。
- 首次写入预装记录之前留下 `registry.backup.json`。`v0.1.0` 宿主不认识 `preinstalled` 来源值，会把新文件当作损坏注册表并恢复默认；降级时需手动还原该副本。
