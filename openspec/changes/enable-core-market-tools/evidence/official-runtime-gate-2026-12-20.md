# 官方包运行时门禁

2026-12-20，`main` 工作区基线 `816cd07`，改动未提交。维护者当天在三个选项里选择“仅官方包放行”：新增一道独立门禁，让宿主信任表授权的 `zero.*` 包可以在正式构建运行，第三方包和公开运行时继续关闭。本记录只覆盖门禁本身。Standard 仍未切换到包，任务 5.5 保持未勾选。

## 机制

- `src-tauri/src/plugins/protocol.rs` 新增 `OFFICIAL_PACKAGE_RUNTIME_ENABLED = true`、`package_runtime_enabled(plugin_id)` 和 `any_package_runtime_enabled()`。`PUBLIC_WEB_RUNTIME_ENABLED` 保持 `false`，`web_runtime_enabled()` 保留为构建级开关，供“任意包”的场合和开发预览市场地址使用。
- `publisher.rs` 新增 `is_trusted_identity` 和 `has_trusted_publishers`：身份是否恰好被宿主信任表中的某个发布者授权。它只决定适用哪道门禁；字节的发布者签名仍由市场分片加载、安装和记录复核各自校验。
- 读取点逐个改成按包判定：`compatibility::check_manifest`、`selection::issues`（经 `PluginHostCapabilities::permits`）、`background_runtime::initialize`、`document_runtime::available`。`package.rs` 的包检查经 `check_manifest` 得到同样的判定。`market.rs` 里选择开发预览市场地址的分支保持原样。
- `PluginHostCapabilities` 新增 `officialRuntimeEnabled`（门禁生效且信任表非空），TS 接口对称补上。

## 验证

- 新增 `plugins::market::history::tests::official_gate_admits_only_identities_a_trusted_publisher_may_release`：公开运行时关闭时，受信任表授权的身份在官方门禁关闭时得到 `runtime.unsupported`，打开后可选出候选；不在授权范围内的身份，以及门禁关闭时，仍不放行。
- `plugin_providers` 里针对真实 Paper 清单的集成断言改为按身份判定，维护者配置发布者公钥之后仍然成立。
- `cargo fmt --check`、`cargo check --locked` 通过。`cargo test --locked --no-fail-fast`（默认特性）29 个套件、734 通过、0 失败、3 忽略。
- core 形态（`--no-default-features --features screen-capture`，独立 target 目录）定向运行 history、protocol、compatibility、publisher、preinstall、updates、selection 的 lib 用例 35 项，以及 `build_profiles`、`plugin_market`、`plugin_official_install`、`plugin_providers` 共 21 项，全部通过。
- `pnpm build`（full）通过，`pnpm test` 850 通过、0 失败。前端只改了契约类型和一处测试夹具，体积图检查未重跑。

## 边界

- 宿主信任表目前为空，所以这个改动在维护者配置发布者公钥之前不改变任何实际行为。也没有在真实应用里观察过官方包在正式构建中运行。
- 公开运行时没有打开，第三方包在正式构建里仍然得到 `runtime.unsupported`。
- 这不是对任何包的发布批准：Standard 的切换、设备验收和发行仍各自独立。
- 没有提交、推送、上传或发布。
