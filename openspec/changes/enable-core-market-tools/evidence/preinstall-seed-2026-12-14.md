# Standard 预装种子、恢复意图与旧记录迁移

实现与首轮验证：2026-12-14；2026-12-20 在同一工作区复跑自动化门禁。分支 `main`，基线 `8c51ac5`。范围是 [任务](../tasks.md) 5.2–5.4 的机制层，以及 5.1 的安装路径。正式 standard 构建仍使用静态工具模块，没有可安装的官方签名包，公开 Web runtime 门禁保持关闭；本记录不改变这些状态。

## 本轮结果

- 新增 `src-tauri/src/plugins/preinstall.rs`。安装器随附的包目录（`preinstall.json` 索引、`.zplugin`、`zero.*` 的 `.signature.json` sidecar）由 Rust 限长读取并校验布局，每个包在安装前重新经过摘要、发布者权限、兼容性和解压检查，然后走与市场安装、本地导入相同的 `install_prepared` 事务。来源值 `preinstalled` 只表示出处。
- 种子在 Tauri 窗口创建之前同步完成，只在没有 `bundled-tools` 的构建里启用。带静态工具的构建不会让同一个 ID 同时出现静态模块和包。
- 扩展管理的“恢复”区在存在预装目录时改为恢复预装工具：只安装未安装的工具，不替换、不降级、不改变已安装工具的启用状态。旧版本留下、当前构建无法运行且没有包的静态记录以“需要安装”列出，并带上此前的启用状态。
- `pnpm package:preinstall <输出目录> <包>...` 组装预装目录。`zero.*` 包必须带有所选公开信任配置认可的签名，否则整次组装失败且不触碰输出目录；检查的是将要随包交付的那份字节。

## 种子判定

启动时若日志记录的包指纹与当前目录一致则不做任何 I/O。否则逐包判定，每一步独立提交：

| 当前状态 | 处理 |
| --- | --- |
| 该 ID 已有包记录（任何来源、任何版本） | 保留，记为已安装 |
| 旧静态记录，尚未被包替换 | 安装并沿用其启用/停用意图 |
| 用户卸载过（日志中有移除记录） | 不装回，等待显式恢复 |
| 数据目录此前没有注册表 | 安装并启用 |
| 注册表早已存在但没有该工具 | 只提供安装入口，不猜测历史缺席原因 |

“全新目录”这一事实随第一步一起持久化，评估完成后清除；首次启动中途退出后，下一次启动仍会补齐剩余工具。显式恢复只处理未安装的工具；旧静态记录在恢复时同样沿用启用意图，完全没有记录时安装为启用。

## 故障与降级

- 每个包的记录与它的日志条目同一次写入。仅涉及日志的变更单独“提交或回滚”。中断后的重启从已提交状态继续。
- 解压完成但注册表写入前退出会留下无记录引用的版本目录。只有在没有活动记录、回滚副本或引擎租约引用它时才移除并重试。
- 首次写入 `preinstalled` 记录之前，只要注册表不是本次启动新建的，就把当前 `registry.json` 复制为同目录的 `registry.backup.json`，之后不再覆盖。副本是本次启动读入并规范化之后的文件，不含任何包记录，旧宿主的工具集与启用状态都在其中。
- 对照本地 `v0.1.0` 标签源码：该宿主的 `PluginRegistryDiskState` 没有 `deny_unknown_fields`，会忽略顶层 `updates`，记录字段集与现在相同，但 `PluginSource` 没有 `preinstalled`。因此旧宿主读不了新文件，会按损坏注册表恢复默认并写回；这一行为无法由新宿主改变，副本供显式降级时手动还原。
- 之前由无包宿主（例如 core）改写过的注册表同样适用上述备份，不依赖读入时的 schema 版本。

## 源码入口

| 位置 | 内容 |
| --- | --- |
| `src-tauri/src/plugins/preinstall.rs` | 目录校验、准备、种子判定、恢复、备份；`preinstall/tests.rs` |
| `src-tauri/src/plugins/registry.rs` | schema 7、`created`、卸载/安装时的日志标记、`legacy_tools`、版本目录引用检查 |
| `src-tauri/src/plugins/updates/mod.rs` | 日志新增 `preinstall` 字段；回滚快照因此自动覆盖它 |
| `src-tauri/src/commands/plugins.rs` | `get_preinstall_status`、`restore_preinstalled_plugins`；注册表快照新增 `legacy` |
| `src-tauri/src/lib.rs` | 启动接线；性能跟踪阶段 `plugin_preinstall_seed` |
| `src/core/pluginHost/` | `preinstalled` 来源、状态与结果契约、服务、Hook、`PluginManagerPanel` 恢复区 |
| `scripts/plugin-packages/preinstall.mjs` | 预装目录组装 |

开发验证使用 debug 构建的环境变量 `ZERO_PREINSTALL_DIR` 指向一个目录，仍需通过全部检查。目录中非 `zero.*` 的标识按普通导入处理，不需要发布者签名，因此可以用 `example.*` 预览包走通整条路径。这没有放宽官方身份：`zero.*` 的验签规则与之前完全相同。

## 自动化证据

`plugins::preinstall::tests` 共 17 项，在默认特性和 `--no-default-features --features screen-capture` 两种形态下均通过：

- 全新目录装入四个包；逐字段比较同一份字节经本地导入得到的记录，除来源和安装路径外完全一致；相同指纹的第二次调用不读包、不改变 revision。
- 卸载后重启不回种；已有更高版本时保留其版本、来源、摘要与数据目录；core 先运行过的目录只提供安装入口，重启后仍然如此。
- 旧静态记录按启用意图迁移（启用→Ready，停用→Disabled），缺席的工具只提供入口，未进包的 File 记录保持原样并出现在待安装列表；无关的第三方记录、工具数据与偏好文件逐字节不变。
- 恢复只补齐缺失的工具，不改动已安装的新版本及其停用状态；卸载后恢复会清除移除记录；恢复旧静态记录时沿用停用意图。
- 中断：前两步提交后退出，并留下一个孤儿目录；重启后补齐剩余两个包，孤儿目录被已验证的解压替换。
- 写失败：降级副本无法写入、注册表无法替换两种情况下，记录、日志、revision 与磁盘内容均保持原状，没有解压产物或暂存残留；故障消失后收敛，并经重启保持。注册表先被无包宿主改写过的目录，在第一次写入预装记录前同样留下副本。
- 降级可读性：测试按 `v0.1.0` 标签的形状解析副本，四条记录的来源与启用意图全部保留，同一形状解析当前注册表失败。
- 篡改字节、缺少签名、不可信密钥、缺少宿主能力四种包都不会安装，同指纹不在每次启动重试，显式恢复会逐项报告失败。
- 索引：未知字段、归档名不符、重复 ID、非法 ID、空或超量、摘要大小写、非法版本、错误 schema、缺失归档、归档为目录、索引超限、符号链接均被拒绝。
- 开发标识无签名时按普通导入装入；安装会清除移除记录，再次卸载会重新记录。

`plugins::updates::tests::an_active_record_or_rollback_copy_keeps_its_extracted_version` 验证引用检查本身。`tests/integration/pluginPackages/preinstall.test.mjs` 3 项覆盖组装、未签名官方包被拒且原目录完好、不安全请求不触碰输出。前端单元测试更新了命令表、来源计数与导航索引文案。

## 真实包与真实进程

- `pnpm package:plugins` 构建五个工具，`pnpm package:preinstall` 用四个 `example.*` 预览包装出目录。临时 Rust 用例（未入库）让宿主打开该目录并完成种子：四个包均为 `Installed`、Ready、启用，位于 `plugins/<id>/0.1.0`。
- 同一目录交给 core 形态的 debug 二进制（`cargo build --no-default-features --features screen-capture,file-engine`），以 `ZERO_DEV_HOME`、`ZERO_PLUGIN_WEB_DEV=1`、`ZERO_PREINSTALL_DIR` 启动约 9 秒后结束。落盘注册表为 schema 7、revision 6，四条记录来源均为 `preinstalled`、启用、ready，日志指纹已记录、`fresh` 已清除。
- 再次启动 7 秒：`registry.json` 的 SHA-256 与修改时间不变，`.intake` 为空，没有遗留进程。

这两项是启动路径的进程级检查，没有连接前端开发服务器，也没有查看任何窗口。扩展管理页的恢复区、待安装列表和关于页计数未在真实桌面流程中查看。二进制未打包，因此“安装器资源目录”这一解析分支只经过单元测试。

## 本轮验证

2026-12-20 在同一工作区复跑（期间仅一个测试增加了断言，Hook 在注册表变更时同步刷新预装状态）。

| 检查 | 结果 |
| --- | --- |
| `pnpm test` | 830 通过，0 失败 |
| `cargo test --locked --no-fail-fast` | 29 个套件，721 通过，0 失败，3 忽略。调度器套件会带过滤条件再启动一次自身，子进程的结果行不重复计入 |
| core 形态：`--no-default-features --features screen-capture --lib` 及 `build_profiles`、`plugin_official_install`、`plugin_market` | 4 个套件，302 通过，0 失败，1 忽略；预装用例 17 项全部通过。依赖该特性的集成测试（如 `plugin_registry`）不在此形态运行 |
| `pnpm build`（full） | 通过，103 个工具源码模块 |
| performance build-graph `--check` | 通过，输出 `/tmp/zero-build-graph.json`，未改写历史证据 |
| Rust fmt `--check`、`cargo check --locked`、`tsc --noEmit` | 通过 |
| `openspec validate --all --strict` | 50 项通过，0 失败 |
| `git diff --check` | 通过 |

## 仍未完成

- 5.1：没有发布者密钥，无法产出四个官方签名包；“core 市场包与 standard 预装包 digest/权限/功能一致”只在注册表层用同一份字节比较过，没有正式包和设备上的功能对照。
- 5.5：正式 core/standard 构建仍依赖静态工具 loader。切换需要先有签名的官方包，并解决正式构建中 Web runtime 关闭导致所有包判为不兼容的问题。
- 真实桌面流程与 Windows 设备未验收。没有提交、推送、上传、发布或替换已安装应用。安装器资源目录分支于 2026-12-20 在 macOS debug `.app` 上补验，见[预装打包记录](preinstall-packaging-2026-12-20.md)。
