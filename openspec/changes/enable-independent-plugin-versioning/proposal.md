## Why

五个工具已有各自的包清单，但版本分散在多个文件。市场只列最新版会让旧宿主错过仍兼容的修复。

## What Changes

- 以独立包清单为发行版本依据，单工具 CLI 和 CI 校验版本、标签、依赖范围与归档一致性。
- 保留每个工具的历史发行记录，按宿主、API、平台、运行时和实际能力选择最高兼容版本，给出不兼容原因。
- 首版只面向官方稳定版。预留逐插件 Beta 选择，隔离开发预览。更新事务交给 [P2](../enable-plugin-update-lifecycle/proposal.md)。

## Capabilities

### New Capabilities

- `plugin-version-selection` 支持单插件发行、不可变版本历史与确定性选择。

### Modified Capabilities

## Impact

涉及插件清单、打包脚本、GitHub Actions、市场索引、官网快照、Rust 兼容性检查与 TS 市场模型。沿用[协议设计](../standardize-zero-plugin-protocol/design.md)和[发行决策](../../../docs/adr/0002-plugin-release-history.md)。通过跨平台版本矩阵、单包构建及模拟索引发布验收，无需发布正式资产。
