# Snap 入口、快捷键与 OCR 维护

本轮变更：[refine-snap-entry-shortcuts-and-startup](../openspec/changes/refine-snap-entry-shortcuts-and-startup/proposal.md)，用户已确认设计并授权实施。源码、自动检查、原生设备及分发验收分别记录，不代表当前下载页已经包含这些改动。

## 快捷键

- 截图默认 macOS `Option+A`、Windows `Alt+A`；截图 OCR 默认未分配。主窗口的“键盘快捷键”和 Zero Snap 设置编辑同一份 Rust 配置，支持录制、清除及恢复默认。
- 配置存放在 canonical `~/.zero/snap-shortcuts.v1.json`，没有历史自定义键位需要迁移；Launch 继续只读。替换键注册或持久化失败时保留原配置，并报告原生残留/恢复失败状态，不把失败写成已保存。
- Rust `set_snap_shortcut` 接收 camelCase `{ id: "snapCapture" | "snapOcr", accelerator: string | null }`，返回两项 Snap 与 Launch 的真实状态。React 使用 typed service/hook。原生菜单和 Snap 页从快照取提示，不另行维护硬编码键位。

## Windows x64 OCR

普通截图继续系统工具；OCR 独立冻结入口屏幕，快捷键用鼠标屏幕。原生采集验证 monitor handle、设备名、物理边界和 DPI，显示身份不依赖两次枚举的序号。选区只提供识别/取消，Enter 确认、Esc 取消。截图 raw-media 权限、会话代次、超时和清理继续由 Rust 控制。

本地识别使用锁定的 `paddle-ocr-rs 0.6.1`、CPU ONNX Runtime `1.22.0` 与 PP-OCRv4 中英文模型。Apple Vision 保持为 macOS 后端。ONNX telemetry 显式关闭，无运行时模型下载，不要求 Python、外部 OCR 程序或 Windows 语言包。识别结果回到现有 Snap 页，用户可编辑后手动复制。

[资源清单](../src-tauri/ocr-assets.json) 锁定下载归档和解包后文件的尺寸、SHA-256、来源及许可记录。14 个文件共 **29,454,481 bytes（约 28.1 MiB）**；这是原始资源尺寸，不是最终安装包或进程内存增量。包含模型/字典、ONNX CPU DLL、必要 app-local VC++ DLL 和许可记录；模型、推理库与 Microsoft Redistributable 各自保留来源/条款，不能据此宣称已取得所有分发审批。

开发者准备或离线复验：

```bash
node scripts/prepare-windows-ocr.mjs --download
node scripts/prepare-windows-ocr.mjs
```

构建时下载发生在开发/打包环境，运行时不下载。资源生成在 `node_modules/.cache/zero-windows-ocr/resources/`，不提交二进制。Windows Tauri 配置将其映射为安装后的 `windows-ocr/`；canonical `pnpm package:desktop --profile standard --target x86_64-pc-windows-msvc` 传递目标并准备资源，core 显式排除资源。缺失、篡改、symlink 或摘要不符会失败。受限网络可配合 Node 24 的 `--use-env-proxy` 及开发者自己的代理；缓存齐全后准备/验证可离线运行。

Windows 安装离线首用、中英实际识别、物理快捷键、显示热插拔及混合 DPI 需要 Windows 真机；交叉编译不能关闭这些任务。File 引擎的签名/批准清单保持独立，本轮不批准其工件。

## macOS 标注直接编辑

现有六类标注在本次截图会话内均可直接选中、拖动和调整大小，无需先切换 Select；当前绘图工具与选中对象属性独立。空心图形按边线、箭头/画笔按实际线条命中，空白继续绘制；按住 Option 起笔可穿透已有对象主体。矩形/椭圆/马赛克通过 Shift 保持比例，画笔始终等比且线宽不变，箭头拖端点，文字拖四角调整字号并支持跨工具双击改字。只有 Select 的空白拖动用于移动截图选区。

实现与验证见 [直接编辑记录](../openspec/changes/refine-snap-direct-manipulation/evidence/implementation.md)和[编辑器维护入口](../src/plugins/screenshot/capture/README.md)。PNG 仍是合成图片，不保存可恢复对象的工程文件。本轮浏览器验证与真实 macOS 设备验收分开记录；Windows 普通截图/独立 OCR 流程保持原边界。

## 启动性能与证据边界

启用 `ZERO_PERFORMANCE_TRACE=1 pnpm tauri dev` 后，固定阶段日志包含入口、菜单退场、targets、native capture、PNG write、WebView build、前端 media/decode、reveal 与 ready acknowledgment。诊断不包含窗口标题、截图、路径、token 或 OCR 正文。ready acknowledgment 是 UI 已提交、图像已解码及原生 show 返回的边界；实际可见首帧仍需设备观察。

macOS 窗口候选改为一次 CoreGraphics 快照，保留前后顺序、过滤和像素换算。原生 metadata-only 微基准（当前 3 个可见窗口，debug 构建）观察旧查询 **101,824 / 17,405 / 17,271 µs**，单次快照 **595 / 262 / 250 µs**。该结果证明此阶段的重复工作，不等于完整截图启动速度，更不能单独解释数秒延迟。

隐藏 WKWebView 在完成 JS/图像解码前无法请求显示，因此 capture 对支持该 API 的 macOS 关闭背景节流，避免 readiness 门禁与隐藏页面调度形成循环依赖。没有预先采集屏幕或缓存旧截图。首次与重复、菜单/快捷键/main、鼠标完全静止/移动、开发/优化构建的端到端数据分别保留。

2026-10-25 的临时 `.app` 可验证原生设置录制、重置、重复键拒绝和默认显示；当时截图报屏幕录制权限未确认。这是验证应用身份的限制，不反证用户正常 `pnpm tauri dev` 的既有授权。2026-10-27 使用实际开发进程和维护者触发的操作已取得成功截图计时，无需改动系统权限。`~/Applications/Zero Tools/Zero Snap.app` 是转发到主程序的搜索入口，实际截屏进程及其授权身份应分别核对。

后续实测发现开发模式 PNG 编码是主要瓶颈。Cargo 仅优化六个像素/PNG 依赖；应用代码仍按原配置调试，release profile 不变。截图窗口在模块加载完成后才挂载，避免隐藏窗口先提交 loading fallback 后的 Suspense 等待；StrictMode 保持开启，已清理的初始化不会继续重复读图和解码。菜单正常路径显式释放原生菜单，不再固定等待 100 ms；释放失败仍回退原等待。没有提前采屏、常驻预热窗口或旧画面缓存。

**English:** Development captures now optimize the existing pixel/PNG dependencies, skip disposed initialization, and load the hidden capture surface before mounting React to avoid the Suspense fallback delay. Menu capture explicitly releases the native menu, retaining the previous delay only as a fallback. Pixels remain freshly captured and lossless; release settings are unchanged. Native timings, browser tests and remaining device checks are recorded separately.

阶段不能直接相加：`webview_build` 返回时前端尚未初始化，`trigger_to_reveal` 也不包含菜单退场时间。端到端应从 `snap_entry:*` 时间戳算到 native show 返回，并单列后续 frame acknowledgment；它们都不是物理显示器的精确呈现时刻。详细数字与最终原生验收边界见 [启动性能记录](../openspec/changes/refine-snap-entry-shortcuts-and-startup/evidence/startup-performance-2026-10-28.md)，其他变更见 [实施记录](../openspec/changes/refine-snap-entry-shortcuts-and-startup/evidence/implementation.md)。

## 独立包的钉图与文字识别

2026-12-20，独立包 `src/plugins/screenshot/package/` 补上钉图与 OCR，经 `src/sdk` 调用宿主，不导入内置模块或 Tauri API。钉图是编辑器里的一个工具：拖出区域后，包把该区域连同标注渲染成 PNG，以 `pin` 导出动作申请单次租约并上传原始字节；宿主打开自己的置顶窗口显示，窗口、像素与清理都由 `plugins/capture_runtime.rs` 持有。文字识别以当前裁剪区域为输入：包调用 `screen.startCaptureOcr` 后轮询状态，结果可编辑并由用户显式复制；宿主只识别原图像素。

内置模块的截图窗口、`pin-*` 窗口与选区 OCR 保持不变，两者并存到正式构建切换到包为止。`examples/snap_package_smoke.rs` 在临时注册表安装 `example.snap`，验证置顶钉图窗口、拖拽与关闭的权限边界、真实 Vision 识别和吊销清理；它不截屏、不写剪贴板。真实截屏到钉图/识别的手势、屏幕录制授权流程和 Windows 仍待维护者真机验收，见[实施记录](../openspec/changes/enable-core-market-tools/evidence/snap-pin-ocr-2026-12-20.md)。
