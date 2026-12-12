# Core 与 Standard 共用宿主，预装插件独立升级

为使预装工具与市场安装的工具能以相同方式更新和卸载，Core 和 Standard 共用宿主、原生能力与插件运行时。Core 不预装工具，Standard 首次安装时使用随安装包交付且与市场一致的签名插件包，预装 Snap、Awake、Paper 和 Launch。Full 保留用于开发和迁移验证。

## 升级前后

宿主采用 Tauri 2 官方 `tauri-plugin-updater`，与插件分别检查更新，在同一界面展示。用户查看变更和兼容性报告后，自行决定是否下载并安装 Zero。

每个宿主发行版提供对应平台的 API 与原生能力信息。升级前逐插件列出预计兼容、需要更新或暂无兼容版本的情况。升级后以实际宿主能力重新检查，提供批量更新入口，并按[插件更新规则](0001-independent-plugin-updates.md)处理不兼容项。替换宿主不得覆盖用户已更新的插件、装回已卸载的工具或改变用户的启用选择。

## 实施顺序

以下为计划，当前安装包状态见[试用打包说明](../packaging.md)。先用 Paper 验证独立更新，覆盖网络、缓存、壁纸、独立窗口与后台任务。

| 阶段 | 验收重点 |
| --- | --- |
| P1 | [独立版本、最高兼容版本选择、兼容性矩阵和 CLI](../../openspec/changes/enable-independent-plugin-versioning/proposal.md) |
| P2 | [多版本市场、单插件更新事务与失败回滚](../../openspec/changes/enable-plugin-update-lifecycle/proposal.md)，以 Paper 贯通流程 |
| P3 | [五工具迁移与预装流程](../../openspec/changes/enable-core-market-tools/proposal.md)，分别完成独立安装、启停、更新和卸载 |
| P4 | 在统一 Core 与 Standard 运行时上验证[宿主更新和升级预检查](../../openspec/changes/enable-zero-host-updates/proposal.md) |
| P5 | 按[独立发行规则](0002-plugin-release-history.md)验证签名、发布流程及 macOS 和 Windows 实机表现 |

各阶段沿用[已有市场设计](../../openspec/changes/enable-core-market-tools/design.md)的权限、签名及设备验收要求。开发预览结果不能作为公开运行时开放、正式包发布或 File 引擎获批的依据。
