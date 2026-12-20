# 预装目录进安装包

2026-12-20，`main` 工作区基线 `816cd07`，改动未提交。范围是任务 5.1 剩下的打包路径：把已组装的预装目录作为安装包资源交付，并在打包前后设门禁。不改变正式 standard 的构成，没有产出官方签名包；任务 5.1 与 5.5 保持未勾选。

## 机制

- `scripts/preinstall-bundle.mjs` 提供四个函数。`inspectPreinstall` 按宿主打开目录时的限制读取布局、逐个测量摘要，并用宿主自己的信任表 `src-tauri/plugin-publishers.json` 验证每个官方 sidecar。`checkPreinstallForBuild` 决定一次构建能否交付该目录。`preinstallResource` 生成 Tauri 资源映射。`verifyBundledPreinstall` 在构建后把 `.app` 内的副本与已核对的目录逐文件、逐字节比较。
- `scripts/package-desktop.mjs` 增加 `--preinstall <目录>`。目录是显式输入，不做发现；校验在构建开始前完成，比较在替换上一次输出之前完成。`--debug` 产物写到 `build/packages/debug/<profile>`，文件名带 `_debug`。`sizes.json` 新增 `preinstall`，列出每个包的身份、版本、摘要和比较结果。
- 规则：带静态工具模块的 profile 一律拒绝；profile 声明了预装工具时，目录必须恰好是这些官方工具，版本与本检出的工具清单一致；没有声明时只允许 debug 构建。目前没有 profile 声明预装工具。

## 自动化证据

`tests/integration/pluginPackages/preinstallBundle.test.mjs` 共 5 项，只用公开的合成密钥和各自独立的临时目录：

- 读取已组装的目录并标出官方包。不指定信任配置时使用宿主信任表，因其中没有发布者而拒绝官方包。
- 摘要与字节不符、归档缺失、目录里有其他文件、索引含未知字段、同一身份重复，均被拒绝。
- 当前的 standard 与 full 被拒绝。未声明预装工具的 profile 在非 debug 构建被拒绝，在 debug 构建通过。声明了预装工具的 profile 要求恰好这些官方工具，版本与本检出不一致时拒绝。
- 资源映射、macOS 应用内的位置、Windows 返回不可比较。副本多一个字节或缺一个文件时比较失败。
- 打包命令对上述每种情况都在启动构建前退出。

首轮全量运行失败过一次：比较用例使用了固定的共享临时目录，上一次运行留下的副本使它不再封闭。已改为每个用例独立目录，连续两次单独运行和全量运行均通过。

## 真实构建与进程

`pnpm package:preinstall` 用四个 `example.*` 预览包装出 `build/preinstall/dev`，再执行 `pnpm package:desktop --profile core --debug --preinstall build/preinstall/dev --ci`。

- 产物 `Zero_0.1.0_core_debug_macos_arm64_dmg.dmg` 18,876,150 字节，`.app` 70,724,828 字节。`Zero.app/Contents/Resources/preinstall/` 共 5 个文件，脚本比较通过并写入 `sizes.json`。
- 从该 `.app` 启动，数据目录是全新的临时目录，只设置 `ZERO_DEV_HOME` 与 `ZERO_PLUGIN_WEB_DEV=1`，没有设置 `ZERO_PREINSTALL_DIR`。15 秒后结束进程：注册表为 schema 7、revision 6，四条记录来源 `preinstalled`、已启用、`ready`，包摘要与索引一致，日志记录了目录指纹，`.intake` 为空。
- 同一数据目录再次启动 10 秒：注册表的 SHA-256 与修改时间不变，没有遗留进程。
- 对照：复制 `.app` 并删除其中的 `Resources/preinstall` 后启动，注册表为 0 条记录。

第一轮对照使用 Cargo 输出目录下的裸可执行文件，预期不种子，实际完成了种子。原因是 Tauri 在构建时把资源同时复制到 `src-tauri/target/debug/preinstall`，而 Cargo 输出目录里的可执行文件以自身目录作为资源目录。这个结果说明不了资源分支，所以换成了上面的 `.app` 对照。

## 本轮验证

| 检查 | 结果 |
| --- | --- |
| `pnpm test` | 850 通过，0 失败 |
| core 形态的 `pnpm build`（随打包执行，含 `verify-build-profile`） | 通过 |
| 真实 debug `.app` 的构建、资源比较与进程级启动 | 见上节 |

没有 Rust 改动，未重跑 `cargo test`。没有前端源码改动，未重跑体积图检查。

## 边界

- 官方路径只用合成密钥在单元测试中走过。宿主信任表为空，没有官方签名包；5.1 的“core 市场包与 standard 预装包一致”仍只有注册表层的同一份字节比较。
- 这条路径目前只用于开发验证。正式 standard 仍是四个静态模块。切换还需要官方签名包、正式构建里的运行时门禁，以及包形态下工具界面的承载方式：当前包视图在独立窗口中打开，托盘和主窗口不内嵌工具面板。
- Windows 未验证：安装器把资源嵌入安装程序，脚本不做比较。
- 进程级检查没有查看任何窗口。没有提交、推送、上传或替换已安装应用。
