## Why

用户替换 Zero 前无法判断哪些插件将停止工作。同一宿主版本的不同构建可能具备不同原生能力，仅比较版本号不足以预测影响。

## What Changes

- 在统一的更新界面分别检查宿主和插件，展示宿主变更及目标构建的逐插件兼容性报告。
- 接入 Tauri 2 官方更新器，用户确认后下载并安装。升级后重新检查真实运行环境，保留用户选择。
- 复用 [P1 版本选择](../enable-independent-plugin-versioning/proposal.md) 和 [P2 更新流程](../enable-plugin-update-lifecycle/proposal.md)。五工具迁移、共享运行时和预装归[原有市场变更](../enable-core-market-tools/proposal.md)。

## Capabilities

### New Capabilities

- `zero-host-updates` 覆盖宿主升级预检查、应用更新及升级后复核。

### Modified Capabilities

## Impact

涉及宿主发布元数据、Tauri 更新依赖与权限、Rust 协调逻辑和中英文设置界面。需分别验证 macOS 与 Windows 的签名安装包、升级前后状态及故障恢复。
