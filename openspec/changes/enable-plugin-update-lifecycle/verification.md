# 插件更新生命周期验证记录

2026-12-13，Zero 0.1.0。[任务 1.1 至 3.2](tasks.md) 已完成。3.3 仍待 macOS 和 Windows 正式安装包验收。

## 验证环境与信任边界

在独立副本运行 `pnpm tauri dev --no-watch`，选择 Core、独立应用标识和空的开发数据目录，仅在 macOS 调试宿主启用 `ZERO_PLUGIN_WEB_DEV=1`。通过扩展管理页按钮和 Tauri IPC 操作真实注册表、调度器与 WKWebView。市场目录、历史分片和下载传输由本地文件模拟，未验证 GitHub 传输或线上发布。

以 `pnpm package:plugins paper` 生成的包为基础，派生不同清单版本和故障包。开发副本仅信任临时生成的 Ed25519 测试公钥。各轮使用隔离数据和签名夹具。仓库的[正式发布者列表](../../../src-tauri/plugin-publishers.json)仍为空，[公开 Web 运行时](../../../src-tauri/src/plugins/protocol.rs)仍关闭。没有变更 File 引擎审批，也没有使用正式发行密钥。

## Paper 单插件验证

| 夹具 | SHA-256 |
| --- | --- |
| zero.paper 0.1.0 | `dc120a9624d4526611b6f0e519887fe488615cd7358e063d58ceb36e255ef770` |
| zero.paper 0.1.1 | `c652349a818a4a41255a8619f802b2725fbb6ef6b5f53f99e066a668f45f3b53` |
| zero.paper 0.1.2，移除启动代码 | `6a0f6ef5dba94882a9476777121c8af35663f9f69ba4e7c9daba5b4934ec4f34` |
| example.paper，预览身份，仅构建 | `87fe920d6dc643c4a690af961a19176fe1932fa4b7e5e16e4dcbdc92c4d791e6` |

1. 安装 0.1.0 后发现一个兼容更新。跳过后恢复提醒，确认下次启动切换，返回 `waitingRestart`。
2. 重启前在隔离存储写入每日自动更换设置、手动覆盖截止时间、未决操作和一条未来调度。重启同版宿主后 0.1.1 返回 `committed`。
3. 尝试 0.1.2，激活未完成，返回 `rolledBack` 和 `updates.activation`，保留 0.1.1。主动降至 0.1.0 后，从本地包及配套签名重新升至 0.1.1，两次均为 `committed`。
4. 设置文件的 SHA-256 保持为 `3b2f3407357c4b7e73af84d3326ef101e62d8d5d2ad902b6673c04929b986995`。调度始终只有一条，初始、首次重启和最终的 generation 分别为 1、2、4，最终归属 0.1.1。验证覆盖状态保留和调度归属，未等待次日执行，未更改用户壁纸。

## 批量授权、停用与紧急声明

| 第二轮夹具 | SHA-256 |
| --- | --- |
| zero.paper 0.1.1，增加 ui.message | `406b28a3513704aea9fb0eeb684a2b94c8a1c5492ded70c9f11cf28e3dd18578` |
| zero.awake 0.1.0 | `c046e19cbdbc2e8dd6a9ea2e13a6994289b49ab17a4006bf637a2fe812a42196` |
| zero.awake 0.1.1 | `96fce38403e14dd720a356a1d237496fef7a85c7942b57f0386dae875084024d` |

- 在新的数据目录使用同一份 Paper 0.1.0。全部更新后 Awake 已升级，Paper 保留原版和原授权。单独批准新增权限后，Paper 切换至 0.1.1，更新数归零。
- 手动停用 Paper 后主动降级，返回 `awaitingActivation`，记录为 0.1.0、停用。显式启用后返回 `ready`，事务为 `committed`，市场正确展示已安装 0.1.0 和最高兼容 0.1.1。
- 打开 Awake 0.1.1，连续刷新四份本地市场。第一份含序号 1 的禁令、序号 2 的解除声明和伪造的更高序号，原会话保持不变。序号 3 的禁令使打开请求被拒绝。重放序号 2 仍被拒绝。序号 4 的有效解除声明允许创建新会话。

## 契约与失败边界

- [Rust 命令](../../../src-tauri/src/commands/plugins.rs)与 [TS 调用](../../../src/core/pluginHost/usePluginUpdates.ts)使用[显式类型](../../../src/core/pluginHost/pluginUpdates.ts)。宿主启动 30 秒后开始到期检查，成功后间隔 24 小时，失败保留缓存并在 15 分钟后重试。关闭自动检查仍可手动刷新。仅主窗口可更改偏好或提交更新，托盘可读取状态。
- 在线候选与本地 `.zplugin` 加 `.zplugin.signature.json` 都须匹配用户确认的插件 ID、版本、摘要和注册表修订号。活跃视图按可能存在未保存编辑处理。首次激活使用无授权隐藏窗口，SDK 须在激活完成后回执。仅报告 ready 或缺少回执的旧包会在验证失败时回滚。停用插件在首次启用时验证。
- 官方市场顶层可选数组 `emergencyNotices` 的条目含 `keyId`、`pluginId`、`version`、`sequence`、`disabled`、`signature`。取前 256 条，在可信发布者允许的插件范围内[独立验签](../../../src-tauri/src/plugins/updates/emergency.rs)。Ed25519 签名载荷为 UTF-8 编码的 `zero.plugin-emergency.v1`、keyId、pluginId、version、十进制正整数 sequence 和小写 true 或 false，字段间为单个 NUL 字节，末尾无分隔符。签名用标准 Base64 编码。按插件和版本保留最新可信序号，普通撤回不触发停用。断网时仅执行已知禁令。
- 包根可选 [storage-schema.json](../../../src-tauri/src/plugins/updates/data.rs) 按存储键声明版本，例如 `{"paper.preferences.v1":{"version":2,"defaults":{"theme":"light"}}}`。带 schemaVersion 的值默认按 v1 读取，仅允许同版本或升一级补缺失字段。未标记版本的值保持原样。主动降级基于当前数据，无法兼容时拒绝。恢复时检测到配置损坏则隔离该插件，保留恢复点待下次启动重试。

## 自动化结果

| 检查 | 结果 |
| --- | --- |
| `pnpm test` | 827 通过 |
| `pnpm build` 及 `node scripts/performance/build-graph.mjs --check --output /tmp/zero-build-graph.json` | 通过，findings 和 forbiddenEagerImports 均为空 |
| `cargo fmt --manifest-path src-tauri/Cargo.toml --check` 和 `cargo check --manifest-path src-tauri/Cargo.toml --locked` | 通过 |
| `cargo test --manifest-path src-tauri/Cargo.toml --locked -- --test-threads=1` | macOS 宿主 700 通过、0 失败、3 忽略，排除调度器子进程重复输出 |
| `cargo xwin check --offline --locked --manifest-path src-tauri/Cargo.toml --target x86_64-pc-windows-msvc --all-targets` | 交叉编译检查通过 |

沙箱首轮 Rust 测试在 Vision OCR 和私有剪贴板两项失败，宿主串行复跑通过。[Rust 故障夹具](../../../src-tauri/src/plugins/updates/tests.rs)覆盖签名缺失、包篡改、同版摘要变化、过期确认、卸载重装、迟到结果、写入及提交失败、重启恢复、最新设置保留、拒绝有损降级、撤销授权与外部文件不变。[前端测试](../../../tests/unit/core/pluginHost/pluginUpdates.test.mjs)覆盖逐版跳过、审批绑定和双语状态。

## 3.3 待验收

| 平台 | 已有证据 | 尚缺证据 |
| --- | --- | --- |
| macOS | 隔离开发宿主、模拟市场、测试签名、原生 WKWebView | 正式信任配置下的实际安装包运行记录 |
| Windows | x86_64 MSVC 交叉编译检查 | Windows 设备上的正式安装包、WebView2 运行与重启记录 |

发行条件满足后，在两平台分别记录宿主版本和安装包摘要、发布者标识、插件版本和摘要，复验在线升级、离线导入、激活失败回滚、主动降级及调度唯一性。预览身份和测试签名均不得计入正式信任验收。
