# P1 独立插件版本验证

2026-12-12，macOS，Node 24.20.0，pnpm 10.33.0，基于 `c9ed8c2` 的工作区。以下记录来自本地隔离演练。生产目录、信任配置、发行标签均未变动。

## Paper 演练

1. 将打包脚本、SDK、Paper 源码和测试复制到临时目录，复用已安装的依赖。运行 `pnpm plugin version paper 1.2.1`，以 `GITHUB_REF_NAME=paper-v1.2.1` 执行插件工作流的校验、类型检查、测试、构建与 release 准备命令。五个 Paper 测试文件共 61 项通过，只有 `zero.paper-1.2.1.zplugin`（83,445 字节）与 `plan.json`。宿主标签校验单独模拟 `v0.1.0` 通过。没有运行远程 Actions、安装依赖步骤或上传产物。
2. 复制原始 `market.json` 到另一个临时目录。用临时生成的 Ed25519 密钥和仅允许 `zero.paper` 的测试公钥配置，为实际构建的 0.1.0 和 1.2.1 归档签名。通过 `stageRelease` 先写入基线，再合并新版本并用 `readHistory` 回读。目录仍为五项，其他四项逐字段相同。
3. 以错误标签 `paper-v1.2.2` 再次提交 1.2.1，校验拒绝。临时移走活动分片后再次推进失败，目录摘要未变。恢复原分片后重新读取，两个版本及摘要完整保留。桌面缓存测试另验证刷新失败返回上一份快照并设置 `stale`。

| 状态 | v1 目录中的 Paper | 历史版本 | market.json SHA-256 |
| --- | --- | --- | --- |
| 初始 | 无可安装包 | 无 | `27044c9cf49579863a01d00c9b41725f3ef03fe1cc0fd006a44e036d368f6934` |
| 基线 | 0.1.0 | 0.1.0 | `4175193f224066e50bf8b01bbaf67da529396fe5a367dd43870ca2013b0c0774` |
| 推进及失败恢复后 | 1.2.1 | 1.2.1、0.1.0 | `2ca453c67e162a09fd57a2ee935b148261508b90989d8242a4cc96e6eabfd8f2` |

| 文件 | 演练 SHA-256 |
| --- | --- |
| zero.paper-0.1.0.zplugin | `d70e7d33ffe9a9305340ef2f874328eced96a2ba568dce9e7c3ab5bd17fb12b6` |
| zero.paper-1.2.1.zplugin | `60349d8708abef455368728915a26bfa92946301e6f19f898cdc199613247497` |
| 历史根索引，基线 | `4e59fd70ca8f75ae822016666f7b951512b92b14b1f42d97913b6e8f81579bdf` |
| 历史根索引，推进及失败恢复后 | `66e30064aa91c5f0051fe4f5a2403b5b4aa55d658c7922d5ff59a68c5c8edbaf` |

演练前后 `package.json`、`src-tauri/tauri.conf.json`、`src-tauri/Cargo.toml` 均为 0.1.0，分别比较文件 SHA-256，三份文件均未变化。每轮随机测试签名和时间戳会改变索引摘要。

## 回归入口

- `tests/integration/pluginPackages/{versions,history}.test.mjs` 覆盖五工具元数据、单包准备、并发合并、同版本冲突和故障注入。
- `tests/fixtures/plugin-protocol/version-selection.json` 的测试公钥只在测试中加载。Rust 读取签名记录并断言序列化结果，桌面 TS 通过模拟 IPC 读取同一结果，官网校验同一 v1 投影。模拟主机分别覆盖 macOS 和 Windows。
- 本轮不执行 P2 更新事务、实际安装、公开运行时开放、File 引擎批准或 Windows 实机验收。

## 本轮检查结果

- 根工程 `pnpm test` 825 项通过，`pnpm build` 与独立输出的构建图检查通过。
- Rust 格式和锁定依赖检查通过。沙箱内 Vision 与系统剪贴板两项失败，macOS 原生串行全量重跑通过，按测试报告合计 688 项通过，3 个显式忽略的测量项未执行。补充旧客户端及缓存断言后再次运行市场单测通过。
- 官网检查、134 项单测、构建、10 项 SEO 测试通过。沙箱拒绝监听 4321，原生 Chrome 重跑 191 项通过。
- `pnpm tauri dev` 裸进程可启动。为便于 macOS 辅助功能定位，用临时 ZeroP1.app 包装同一 debug 可执行文件，设置隔离的 `ZERO_DEV_HOME`。在偏好设置的扩展管理中，首次载入和手动刷新均成功，当前线上五个工具各出现一次，均为 0.1.0、暂不可安装。线上没有可供本次验证的正式多版本签名包。
- `openspec validate --all --strict` 50 项通过，另有其他图标变更的归档依赖提示。`git diff --check` 通过。
