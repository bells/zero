# 宿主升级预检查验证记录

2026-12-28，Zero 0.1.0。[任务 1.1 至 1.3](tasks.md) 的只读预检查已进入源码。第 2 节的应用内安装、启动复核和配置切换未开始，Tauri updater 未引入。

## 范围与信任边界

- 预检查只读：不联网、不下载、不安装，不改插件记录。唯一的写入是内存里的确认记录 `{targetVersion, buildId, registryRevision}`，注册表修订号变化即失效。[源码契约测试](../../../tests/integration/sourceContracts/hostUpgradeSource.test.mjs)断言两个新 Rust 文件里没有网络、下载、安装或 updater 代码，确认状态的写入点数量固定。
- 宿主发行权：信任表条目可以用 `hostReleases: true` 另行授予，插件身份授权不包含它。[现有信任表](../../../src-tauri/plugin-publishers.json)没有条目设置这个标记，因此本轮任何清单都不能通过验证。本轮没有生成真实密钥，也没有签任何正式清单；2026-12-30 的后续见文末；测试使用公开的合成种子（keyId `synthetic-only`）。
- 目标来源：正式构建没有来源，`get_host_upgrade_report` 返回空。debug 构建可以用 `ZERO_DEV_HOST_BUILD=<已签名清单的绝对路径>` 预览，只读普通文件，上限 64 KiB。
- `get_host_upgrade_report`、`confirm_host_upgrade`、`cancel_host_upgrade` 只允许 `main` 窗口调用。

## 目标构建清单（1.1）

清单是 JSON：`schemaVersion`、`version`、`buildId`、`platform`、`arch`、`profile`、`apiVersion`、`runtime{public,official}`、`capabilities`、`notes{zh,en}`，签名后带 `keyId` 与 `signature`。签名载荷是域 `zero.host-build-manifest\0`、u32-BE 版本、长度前缀的 UTF-8 字段和能力逐项，与 JSON 序列化无关；`buildId` 是载荷的 SHA-256，版本相同而能力不同的构建不会共用标识。

- 生成：Rust 示例 `host_capabilities` 报出本构建的事实，能力规则只在 [`providers::implemented_capabilities`](../../../src-tauri/src/plugins/providers.rs) 一处。`pnpm host:build create` 和 `pnpm package:desktop` 用同一组 Cargo 特性与 target 运行它，并核对配置、版本、平台、架构和 debug 标记与打包输入一致。
- 两端一致：[共享夹具](../../../tests/fixtures/plugin-publisher/host-build-wire-v1.json)保存 Node 签出的 179 字节载荷与签名，[Rust 集成测试](../../../src-tauri/tests/plugin_host_build.rs)复现同样的字节并验签通过。同一夹具也证明只有插件身份授权的密钥不能为构建背书。
- 不误报兼容：[Rust 单测](../../../src-tauri/src/plugins/host_upgrade/tests.rs)为平台、架构、配置、版本不高于当前、清单格式无效、摘要不符、密钥未授权、签名无效、篡改和超限各准备了夹具，结果都是未验证，全部插件为未知，不能继续。配置由 Cargo 特性推导为 core、standard 或 full。

## 升级报告（1.2）

[`upgrade_report`](../../../src-tauri/src/plugins/host_upgrade.rs) 用 P1 的 `selection::select` 对目标构建重算，不复用为当前宿主算出的结果。逐包结果是 `compatible`、`needsUpdate`（带 `candidateVersion`）、`noCompatible` 或 `unknown`，并标明市场数据是 `fresh`、`stale` 还是 `unavailable`。缺某包的发行记录、版本无法解析或目标未通过验证时是未知，不作猜测。内置静态工具随宿主一起替换，不列入。

[共享报告夹具](../../../tests/fixtures/plugin-protocol/host-upgrade.json)包含混合结果、市场过期且已确认、离线和未验证四份报告。Rust 测试断言计算结果与夹具逐字段相等，前端测试直接读取同一份夹具。

## 界面与确认（1.3）

扩展管理页「插件更新」上方的「Zero 更新」区展示目标版本、构建标识、验证状态、变更说明、市场数据状态和逐插件影响。[面板](../../../src/core/pluginHost/HostUpgradePanel.tsx)是纯展示组件，沿用既有设置样式。

- 「继续」只在目标已验证时可用，确认内容就是屏幕上的 `targetVersion`、`buildId` 与 `registryRevision`。宿主收到后重新读取报告，修订号不同则以 `hostUpgrade.stale` 拒绝。
- 「取消」收起当前构建的这次提供并清除已有确认；另一个构建会再次出现。
- 已确认的报告只提供「取消升级」，并说明此构建尚未接入应用内安装、不会下载任何内容。
- 目标未通过验证时标题写「目标版本 X（未验证）」，不写「可升级到」。「继续」失败时只有 `hostUpgrade.stale` 显示为报告已变化，其余按普通失败显示原因。

## 自动化结果

2026-12-28，macOS 本地，最终代码。

| 检查 | 结果 |
| --- | --- |
| `cargo fmt --manifest-path src-tauri/Cargo.toml --check`、`cargo check --manifest-path src-tauri/Cargo.toml --locked` | 通过，默认特性无警告 |
| `cargo test --manifest-path src-tauri/Cargo.toml --locked --no-fail-fast` | 30 个目标，748 通过、0 失败、3 忽略；首次并行运行有一项既有测试超时，见下 |
| core 形态 `--no-default-features --features screen-capture` | lib 314 通过、0 失败、1 忽略；`plugin_host_build` 4 通过，`plugin_publisher` 15 通过 |
| `pnpm test` | 868 通过、0 失败，本次新增 18 项 |
| `pnpm build` 与 `node scripts/performance/build-graph.mjs --check` | 通过，findings 和 forbiddenEagerImports 均为空 |
| `pnpm package:desktop --profile core --debug --ci` | 通过；清单步骤 38 秒，写出含 11 项能力的未签名清单，`build/packages` 的产物种类不变 |

首次全量运行中，`services::file::process::tests::direct_runner_preserves_argument_boundaries_and_bounds_output` 超时失败。它启动一个带 1 秒期限的 `/bin/sh` 子进程，文件不属于本次改动。单独复跑三次通过，lib 目标串行复跑 558 通过、0 失败；上表的 748 是串行结果与其余目标之和。core 形态的 6 条警告来自 `registry.rs` 既有的测试导入，也不属于本次改动。

## 界面走查

自动化工具没有辅助功能权限，无法操作真实窗口，所以改为在浏览器里加载 Vite 开发服务器上的真实前端（core 配置），用脚本替换 Tauri IPC 桥：三个命令返回[共享夹具](../../../tests/fixtures/plugin-protocol/host-upgrade.json)里的报告，并记录调用。这是前端在给定报告下的行为，不是原生证据。

1. 未验证目标：标题为「当前 0.1.0 → 目标版本 0.2.0（未验证）」，五个包都是「无法确定」，「继续升级」禁用。「取消」调用 `cancel_host_upgrade` 一次，面板收起并提示「已取消 Zero 升级。」。
2. 已验证的混合报告：四种结果各自列出，「继续升级」可用。宿主以 `hostUpgrade.stale` 拒绝时提示「升级报告已变化，请重新查看后再确认」，面板保留。
3. 再次继续：`confirm_host_upgrade` 收到的正是屏幕上的 `targetVersion` 0.2.0、同一 `buildId` 和 `registryRevision` 7。报告带确认后只剩「取消升级」，点击后调用取消命令，面板收起。
4. 切换到 English 后，同一面板显示「Running 0.1.0 → upgrade to 0.2.0」「Verified」「Continue」「Cancel」。

走查中修正了两处文案：未验证目标曾写成「可升级到」，「继续」的任何失败曾都显示为报告已变化。

## 2026-12-30 维护者真实密钥签名

维护者在本机执行了签名，私钥始终在仓库外；复核只使用公钥。

- **信任表**：条目 `watson-ed25519-2026` 加上 `hostReleases: true`，这是本轮唯一的源码改动。既有测试的断言不变：`plugin_host_build.rs` 只要求编译进宿主的表可解析；`preview_trusts_only_the_keys_the_host_lists` 用的夹具密钥 `synthetic-only` 不在表里，结果仍是 `target.key`。
- **签出的包**：sidecar 在归档旁，`keyId` 均为 `watson-ed25519-2026`。`zero.file-0.1.0.zplugin` 未签。

| 归档 | SHA-256 |
| --- | --- |
| `zero.snap-0.1.0.zplugin` | `e5c2f15c91278e4a7d8b1a5d9597442eb90176a593b023c947b2718f54b1651a` |
| `zero.awake-0.1.0.zplugin` | `b6e26cf5b4b25162518155bfa20fa6101297474540bdc4e04fdf6a3b19f77c53` |
| `zero.paper-0.1.0.zplugin` | `5f2a52a150583a8c4fc12c16a0101d46844e563c56b61672c9f8155ec518a06e` |
| `zero.launch-0.1.0.zplugin` | `01df457999381bb97c600b566d334757d99a43a6607b04f53e19bc8dad4a16f8` |

- **签出的清单**：`build/host-build/dev/host-build.json.signed.json`，`version` 0.1.1、`profile` core、macOS、aarch64、11 项能力、`runtime{public:false, official:true}`，`buildId` 为 `a021abb6ee4146986056796722442287adbc757867116ab505d15feebae1f2f6`，变更说明为「预览用：验证签名链路，不是真实发行版」。0.1.1 是在 `create` 之后手改的：预检查要求目标高于当前，五个包的宿主范围是 `>=0.1.0 <0.2.0`。它描述的是当前 core debug 构建的能力，不代表存在 0.1.1 的构建。
- **公开验证**：`pnpm host:build verify` 与四个 `node scripts/plugin-packages/sign.mjs verify` 都返回 `publisherVerified: true`、`releaseApproved: false`。这只证明签名出自信任表授权的钥匙，不是发行批准；「签名命令」一项据此关闭。
- **真机**：维护者以 `ZERO_DEV_HOST_BUILD=<上述清单> pnpm dev:plugins` 启动了隔离的 Core 宿主（独立应用标识，数据目录 `build/plugin-dev/home/.zero`）。维护者确认扩展管理页出现「Zero 更新」区，标题为「当前 0.1.0 → 可升级到 0.1.1」，状态为「已验证」：这是 Rust 端在真实应用进程里用编入的信任表验签并绑定这份清单的原生证据。维护者并确认「继续升级」→「已确认这份报告…」→「取消升级」这一来回走通，报告、确认、取消三个命令都已在真实应用进程里执行。该数据目录的注册表里是早先留下的四个 `example.*` 预览包，已签的 `zero.*` 包尚未导入；清单声明公开运行时关闭，按 `runtime.unsupported` 规则这四个预览包在目标构建上不会判为兼容。

| 检查 | 结果 |
| --- | --- |
| `cargo fmt --manifest-path src-tauri/Cargo.toml --check` | 通过 |
| core 形态 `--no-default-features --features screen-capture --lib plugins::` | 94 通过、0 失败 |
| core 形态 `--test plugin_host_build --test plugin_publisher` | 4 通过、15 通过 |
| 默认特性 `--lib plugins::` | 99 通过、0 失败 |
| 默认特性 `--test plugin_host_build --test plugin_publisher` | 4 通过、15 通过 |
| `pnpm test` | 868 通过、0 失败 |
| `openspec validate --all --strict` | 50 通过、0 失败 |
| 五个改动文档的本地链接、`git diff --check` | 163 个链接全部有效；无空白问题 |

## 尚未验收

| 项目 | 已有证据 | 尚缺 |
| --- | --- | --- |
| 真实桌面流程 | Rust 单测、前端测试、浏览器加模拟 IPC；2026-12-30 真机上「Zero 更新」区按预期出现，「继续升级」→「取消升级」的来回走通（维护者确认） | 托盘窗口调用被拒的 `main` 窗口限制 |
| 已验证目标的原生路径 | 维护者真实密钥签出的清单，Node 公开验证通过；真机上显示「已验证」（维护者确认） | 导入已签的 `zero.*` 包后逐包显示为兼容 |
| Windows | 无 | 示例运行、打包路径、平台名为 `windows` 的清单与报告 |
| 安装与复核 | 无 | 任务 2.1 至 2.4 |
