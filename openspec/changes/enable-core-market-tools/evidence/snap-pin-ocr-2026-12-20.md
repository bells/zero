# Snap 独立包的钉图与文字识别

实现与验证：2026-12-20。分支 `main`，基线 `8c51ac5`，同一工作区还带有未提交的预装种子改动。范围是 [任务](../tasks.md) 4.5 中独立包缺失的两项：钉图窗口与 OCR。正式 Web runtime 门禁、发布者信任表、standard 的静态工具模块都没有改变；Snap 包版本保持 0.1.0。

## 本轮结果

- 钉图成为导出动作 `pin`。`screen.prepareCaptureExport({captureId, action:"pin"})` 发放与复制、保存同一类的单次租约，包经 `plugin_upload` 上传原始 PNG；宿主完成与复制/保存相同的尺寸、字节和 PNG 校验后打开自己的钉图窗口。返回值仍是 `{cancelled:false}`。
- 钉图窗口由宿主持有：标签 `plugin-pin-<id>`，无边框、不可缩放、置顶，大小为图片尺寸加 30pt 标题栏，超出显示器时等比缩小。页面是宿主自带的标题栏（拖拽区域）与关闭按钮，只能经 `zero-plugin://<id>/__zero_pin/` 读取自己的页面和像素。
- 钉图独立于发起它的编辑视图，关闭窗口、停用、更新、卸载时释放；钉图不计入插件的“忙碌”，不会卡住空闲更新。上限 16 个窗口、合计 128 MiB，超出返回 `screen.pinLimit`。像素只保存在内存，不写缓存目录。
- 文字识别是宿主作业：`screen.ocrCapability`、`screen.startCaptureOcr`、`screen.captureOcrStatus`、`screen.cancelCaptureOcr`、`screen.clearCaptureOcr`、`screen.copyCaptureText`。宿主从保留的原图裁剪后交给 Vision，标注不进入识别器；每个视图一个作业，新作业替换并取消旧作业，原生 30 秒超时、10 分钟过期。SDK 没有宿主到插件的事件，包每 250ms 轮询。
- `screen.capture` 能力升为 1.1.0，包声明 `^1.0.0` 不变。core 的 Cargo 特性 `screen-capture` 现在带入 `objc2-vision`，`services::ocr` 与 `OcrState` 在 macOS + `screen-capture` 下编译——此前 core 形态没有原生 OCR。
- Snap 包新增「钉图」工具和「识别文字」流程（中文/英文）。包仍不导入内置模块或 Tauri API，`checkPluginPackage` 通过。

## 取舍

| 决定 | 选择 | 放弃的做法与原因 |
| --- | --- | --- |
| 钉图窗口归属 | 宿主表面，不是包的视图 | 包自有窗口需要多实例窗口贡献、跨会话媒体和一套窗口 API，超出 4.5 的范围；窗口里只有标题栏和图片，没有工具业务 |
| 钉图入口 | 复用导出租约与原始上传 | 另立一套上传通道会重复租约、限额和校验逻辑 |
| OCR 形态 | 作业加轮询 | 识别最长 30 秒，超过普通请求 10 秒上限；宿主到插件事件尚不存在 |
| 能力表达 | 归入 `screen.capture` 1.1.0，探针如实报告可用性 | 单独能力无法在 manifest 里表达“按平台可选”，Snap 包在 Windows 仍需可安装 |
| 钉图与忙碌 | 不计入忙碌 | 钉图没有未保存状态；视图在更新时本来就会被吊销，旧代次的钉图同样必须关闭 |

## 权限与生命周期

| 关注点 | 规则 | 位置 |
| --- | --- | --- |
| 命令入口 | `plugin-pin-*` 只放行 `plugin_pin_close` 与 `plugin:window|start_dragging`，会话命令一律拒绝 | `plugins/invoke_gate.rs` |
| 窗口 ACL | 窄 capability `pinned-image` 只含 `core:window:allow-start-dragging`，不进默认列表 | `capabilities/pinned-image.json` |
| 像素读取 | 窗口标签、钉图 ID 同时匹配，且包仍启用、未被更新阻塞、`screen.capture` 仍批准、版本/摘要/根目录未变；读取前后各核对一次 | `capture_runtime.rs` 的 `pin_asset` |
| 关闭 | 关闭命令只接受已登记的钉图标签；销毁失败时保留条目，用户可重试 | `close_pin` |
| 吊销 | 停用、卸载、紧急禁用经 `web_runtime::revoke`，更新经 `updates::runtime::attempt`，都调用 `revoke_plugin` 关闭钉图窗口并丢弃识别作业 | `revoke_plugin` |
| 识别输入 | 区域必须落在该视图保留的截图内且不小于 1×1；只裁原图；裁剪结果经 OCR 自身的尺寸与字节上限 | `validate_region`、`crop_region` |
| 识别输出 | 每视图一个作业；被替换、取消、清除的作业不发布迟到文本；序列化超过 512 KiB 按 `resourceLimit` 失败；作业随视图关闭而丢弃 | `CaptureState` 的 OCR 方法 |
| 文本 | `copyCaptureText` 只接受非空且不超过 64 KiB 的文本；识别文本不进入诊断、日志或冒烟输出 | `copy_text`、`snap_package_smoke.rs` |

JSON 本身不能携带非有限数：`1e400` 在解析阶段即被拒绝，区域数值因此总是有限数。

## 源码入口

| 位置 | 内容 |
| --- | --- |
| `src-tauri/src/plugins/capture_runtime.rs` | 钉图表、OCR 作业、`pin` 导出、`__zero_pin` 路由、吊销、debug 专用的 `development::seed_capture` |
| `src-tauri/src/plugins/pin/` | 钉图窗口的页面、样式、脚本 |
| `src-tauri/src/plugins/{protocol,providers,web_assets,web_runtime,invoke_gate}.rs` | 方法与 DTO、能力 1.1.0、路由分派、`plugin_pin_close`、`upload_capture`、命令入口 |
| `src-tauri/src/plugins/updates/runtime.rs` | 更新时一并吊销钉图与识别作业 |
| `src-tauri/Cargo.toml`、`services/mod.rs`、`bundled_plugins.rs` | `screen-capture` 带入 Vision；`services::ocr` 与 `OcrState` 的编译条件 |
| `src-tauri/capabilities/pinned-image.json` | 钉图窗口的窄 capability |
| `src/sdk/`、`src/core/pluginHost/protocol/requests.ts` | 契约、输出校验、宿主解析镜像 |
| `src/plugins/screenshot/package/` | 钉图工具、识别流程、文案与样式 |
| `src-tauri/examples/snap_package_smoke.rs` | 真实进程冒烟 |

`development::seed_capture` 只在 debug 构建存在，是普通函数而不是命令，WebView 无法到达；它让冒烟在不截屏、不需要屏幕录制授权的前提下检验钉图与识别路径。

## 自动化证据

`plugins::capture_runtime::tests` 共 11 项（原有 2 项，新增 9 项）：

- 钉图租约绑定 `pin` 动作；窗口数量到 16 后第 17 个返回 `screen.pinLimit`；四个各占四分之一上限多一字节的图片只装得下三个；按包吊销只返回该包的窗口标签，另一包的钉图保留。
- 关闭钉图窗口只释放它自己的像素，同标签之外的视图截图不受影响；钉图 ID 不能被别的窗口读取。
- 识别作业按视图隔离：新作业取消旧作业，旧作业的迟到结果不发布；另一视图读不到；完成后取消不改写结果；清除会置位取消标志。
- 取消后状态为 `cancelled` 且迟到结果被丢弃；过期作业在下一次读取时移除并取消；按包吊销只移除该包的作业。
- 超过 512 KiB 的结果变为 `resourceLimit`；超时映射为 `failed`/`timeout`；`ocr.busy`、`ocr.timeout` 可重试，`ocr.invalidInput` 不可重试。
- 区域校验拒绝 NaN、无穷、负坐标、零尺寸与越界；对仓库双语样例裁剪 `(10.4, 20.6, 100.2, 200.9)` 得到 101×202；像素尺寸与登记尺寸不一致、非 PNG 输入均被拒绝。
- 新方法经带标签的请求信封往返，权限都是 `screen.capture`，且都只对视图会话开放；附带未声明字段（如导出路径）的请求被拒绝。

其他：`plugins::invoke_gate::tests` 新增 1 项，确认钉图窗口只能拖拽与关闭，会话命令对其一律拒绝；`plugin_sessions` 新增 1 项，确认七个新请求都要求 `screen.capture` 且保持普通 10 秒期限、撤销授权后返回 `permission.denied`；`plugin_providers` 把 `screen.capture` 纳入 1.1.0 的目录断言。`tests/fixtures/plugin-protocol/requests.json` 新增 14 个用例，由 Rust `decode_method` 与宿主 `parsePluginRequest` 共用，全部一致。`pluginMediaSdk.test.mjs` 新增 1 项，确认 SDK 只接受精确的钉图与 OCR 返回形状。

## 真实包与真实进程

`pnpm package:plugins snap` 构建出的 `example.snap-0.1.0.zplugin` 装入一次性注册表，由 core 形态的 debug 进程（`cargo run --example snap_package_smoke --no-default-features --features screen-capture`，`ZERO_PLUGIN_WEB_DEV=1`）检查。命令入口收紧前后各运行，最终代码连续两次，均以 `result=Ok(())` 结束：

- 已安装包的视图在真实 WebView 中渲染并就绪。
- 普通插件视图调用 `plugin_pin_close` 与 `plugin:window|start_dragging` 均被拒绝。
- 经真实的 `plugin_invoke` 与 `upload_capture` 创建两个钉图：窗口置顶、无边框、不可缩放，逻辑尺寸 600×230；页面经会话绑定协议加载到 600 像素宽的图片；同一租约第二次上传失败。
- 钉图页面可以调用拖拽命令（命令入口与 capability 均放行；没有真实鼠标按下时原生层不做任何事），调用 `close_current_surface` 被拒绝。
- 在钉图页面点击关闭按钮，命令经入口到达宿主，窗口被销毁，只剩另一个钉图。
- 真实 Vision：能力报告可用且含 `en-US`；越界区域返回 `ocr.invalidInput`；对双语样例顶部 1400×400 的识别以 `completed` 结束并包含预期标题（断言，不打印）；清除后状态为 `null`；再次启动后立即取消得到 `cancelled`。
- 启动一个作业后吊销包：剩余钉图窗口被关闭，识别状态请求返回 `session.revoked`。

冒烟会短暂打开一个 Snap 视图和两个置顶钉图窗口；它不截屏，也不写剪贴板，所以 `copyCaptureText` 的原生写入没有在这里执行。

## 浏览器中的包界面

把构建产物解压并注入模拟 transport 后，在 ZCode 内置浏览器里用真实指针事件操作：

- 截图后出现「钉图」工具与「识别文字」按钮；没有裁剪区域时识别按钮禁用；能力探针在激活时调用。
- 拖出裁剪后点击识别：先显示「正在识别…」与取消按钮，`startCaptureOcr` 携带裁剪区域的源坐标；前三次轮询为 `recognizing`，第四次为 `completed` 后停止轮询，文本区显示两行结果，复制与清除出现。
- 编辑文本后复制，发出 `copyCaptureText` 且内容是编辑后的文本；清除发出 `clearCaptureOcr`，结果区隐藏并清空。
- 钉图工具拖动：发出 `pin` 租约并上传 1104 字节的 PNG，状态为「已钉图」；宿主返回 `screen.pinLimit` 时显示上限提示；在裁剪之外拖动或只拖两像素都不发请求；重新截图依次发出 `releaseCapture` 与 `captureDisplay` 并重置编辑器。

这些是 Chromium 中对包代码与 Bridge 调用的验证，模拟 transport 不代表宿主行为，也不等于 WKWebView 或原生窗口的证据。

## 与内置模块的差异

- 钉图像素只在内存中，不写入 `screenshot-media` 缓存目录；窗口按逻辑点显示图片像素尺寸，大于显示器时缩小，内置模块不缩小。
- 包的钉图区域限定在当前输出范围（裁剪区或整图）内，连同标注一起渲染；识别只使用当前裁剪区域，不提供选区外的来源平移。
- 包的识别结果留在发起识别的视图内；视图关闭即清除，不会跨到另一个视图。
- 内置模块的截图窗口、`pin-*` 窗口、菜单/快捷键入口与选区 OCR 保持不变。

## 本轮验证

2026-12-20 在同一工作区运行。

| 检查 | 结果 |
| --- | --- |
| `cargo fmt --check`、`cargo check --locked` | 通过 |
| `cargo test --locked --no-fail-fast`（默认特性） | 29 个套件，732 项通过，0 失败，3 忽略。调度器套件会带过滤条件再启动一次自身，子进程的结果行不重复计入 |
| `cargo test --locked --no-default-features --features screen-capture --no-fail-fast`（core 形态） | 24 个套件，444 项通过，0 失败，1 忽略；其中 lib 303 项，`capture_runtime` 11 项与 `invoke_gate` 2 项均通过。同样的调度器子进程行不重复计入 |
| macOS 无截图特性：`cargo check --locked --no-default-features --lib` | 通过，覆盖没有 capture provider 时的能力探针回退分支 |
| `pnpm test` | 845 通过，0 失败 |
| `pnpm build`（full） | 通过，103 个工具源码模块；performance build-graph `--check` 通过，输出 `/tmp/zero-build-graph.json`，未改写历史证据 |
| Snap 包 `tsc -p src/plugins/screenshot/package/tsconfig.json`、`pnpm package:plugins snap` | 通过，`checkPluginPackage` 接受 |
| `snap_package_smoke`（core 形态 debug 进程） | 最终代码连续 2 次通过，此前收紧入口前 1 次通过；首轮曾因种子截图未走请求准入返回 `request.cancelled`，修正后通过 |
| `openspec validate --all --strict`、`git diff --check` | 50 项通过；无空白问题 |
| Windows 交叉编译 `cargo check --target x86_64-pc-windows-msvc` | 未能执行到本仓库代码：`aws-lc-sys` 的构建脚本需要 Windows SDK 头文件，与 [既有记录](../../../../docs/quick-launcher-feasibility.md) 一致。Windows 相关分支只做了逐分支核对 |

## 仍未完成

- 任务 4.5 不勾选：macOS 侧只有自动化与代理运行的真实进程证据，维护者本人从真实截屏到钉图、识别、复制的手势与屏幕录制授权流程没有验收；Windows 设备与系统截图流程没有新证据。
- `copyCaptureText` 的原生剪贴板写入、保存对话框、`screen.captureLimit` 等既有路径没有在本轮重新执行。
- 没有重新构建 core/standard 安装包，也没有测量 `screen-capture` 带入 Vision 后的 core 体积。
- Snap 包版本保持 0.1.0：为钉图与 OCR 升版本属于发行决定，本轮没有做。
- 没有提交、推送、上传、发布或替换已安装应用。
