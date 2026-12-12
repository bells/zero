## Why

市场目前对已安装插件禁用安装按钮。替换插件时可能中断正在运行的任务，注册表恢复也无法单独保护迁移中的配置。

## What Changes

- 使用 [P1](../enable-independent-plugin-versioning/proposal.md) 的兼容候选，支持定期检查、确认更新、批量操作与逐版本跳过。
- 在线下载和离线导入共用验证、授权、等待空闲、切换与恢复流程。
- 区分普通撤回与可信紧急禁用，区分失败回滚与主动降级。首个验收工具为 Paper。

## Capabilities

### New Capabilities

- `plugin-update-lifecycle` 规定已安装插件的更新行为和数据保护。

### Modified Capabilities

## Impact

涉及 Rust 包管理、会话、后台任务、存储和 TS 扩展管理界面。共用[市场安装事务](../enable-core-market-tools/design.md)，覆盖该变更中更新与回滚的相关验收，不重复建设安装器。先以隔离环境和故障注入验证，再分别验收 macOS 与 Windows。
