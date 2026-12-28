# Zero 试用打包与 core 市场体验

| Profile | 内置工具 | 用途 |
| --- | --- | --- |
| core | 无 | 新版目标为从市场按需安装；旧 0.1.0 包仅有宿主试用能力 |
| standard | Awake、Paper、Snap、Launch | 四工具本地试用 |
| full（默认开发） | 上述四工具及 File | 保留现有开发路径 |

当前分支宿主和五工具初始版本均为 `0.1.0`。独立工具按实际宿主能力检查兼容性。下载试用包时，在 Actions 核对产物对应的提交和 SHA-256。

core/standard 均不预装缺席工具，且不复制 File 引擎资源。安装包名称含版本、配置、平台、架构和格式；安装后均叫 Zero，使用同一 com.watson.ztool 标识与 ~/.zero 数据目录，顺序替换安装。两版不能同时作为不同应用运行。切换配置保留缺席工具记录，当前包不显示它们；现存系统搜索入口不会主动删除，点击缺席工具的旧入口不会启动该工具。

体验四个工具请选择 `Zero_0.1.0_standard_macos_aarch64_dmg.dmg`（macOS Apple Silicon）或对应的 Windows standard 包。退出 Zero 后替换应用即可；无需删除 `~/.zero`。core 的“恢复内置工具”不能下载或补入编译时已排除的原生模块。源码修复后，core 会禁用该按钮并说明原因；旧安装包仍可能显示无效的恢复成功提示。

默认扩展市场读取仓库根目录的 [market.json](../market.json)，目前含五工具介绍目录，但实际安装条目 `plugins` 仍为空，没有可下载扩展。官网 `/plugins/` 与 `/en/plugins/` 通过生成并校验的快照共用这份目录；本地页面不代表已部署。五个内置工具并未作为市场 `.zplugin` 发布；公开 Web runtime 的状态见[协议说明](plugins/protocol-v1.md)。索引必须合入远程 main 后才会被已安装应用读取，本地新增文件不等于线上修复；HTTP 状态检查和界面提示的修复也需要重新构建安装包。

## 本机打包

使用 Node 24、pnpm 10.33.0、Rust stable 和平台原生构建工具：

```bash
pnpm install --frozen-lockfile
pnpm package:desktop --profile core --target aarch64-apple-darwin --ci
pnpm package:desktop --profile standard --target aarch64-apple-darwin --ci
```

产物在 build/packages/core 和 build/packages/standard（被 Git 忽略）。官方 macOS 打包仅提供 Apple Silicon（M 系列，aarch64-apple-darwin）；Windows 在 Windows 上使用 x86_64-pc-windows-msvc。脚本统一控制前端配置和 Cargo features，并使用锁文件。core 的 Cargo 特性 `screen-capture` 同时带入 macOS Vision：安装后的 Snap 包依靠它完成截图、钉图与文字识别。Windows 的 core 没有包的识别提供方，Snap 包在那里只打开系统截图工具。

每组包含安装包、sizes.json、sizes.md、SHA256SUMS.txt。比较同平台/同架构/同格式安装包；bytes 是下载文件原始字节，MiB 为 bytes/1048576。installedAppBytes 单列 macOS .app 的文件内容体积。Windows 不把安装器体积误当安装后体积。

构建成功后，脚本用同一组 Cargo 特性和 target 再运行一次 Rust 示例 `host_capabilities`，把构建自报的宿主版本、平台、架构、配置、API 版本和能力表写成 `build/host-build/<profile>/host-build.json`（debug 在 `build/host-build/debug/<profile>/`），并把构建标识与这一步的耗时写进 sizes.md。这一步多一次示例的编译和链接，不在安装包里，也不属于发行资产。清单回答的是“这个构建向插件提供什么”，供宿主的升级预检查使用；能力规则只存在于 Rust 一侧，脚本只做核对。清单此时未签名，签名是单独一步：`pnpm host:build sign <清单> --key-id <id> --private-key-file <pem>` 要求该公钥在信任表里显式标了 `hostReleases: true`，输出 `<清单>.signed.json`。目前没有条目设置这个标记，正式构建也还没有读取目标构建的来源，见[宿主升级预检查](plugins/protocol-v1.md#宿主升级预检查)。

## GitHub Actions 下载

1. 在 Actions 中选择 **Package Zero**，点击 **Run workflow**，profile 选 both/core/standard。
2. 工作流构建 Apple Silicon macOS DMG 和 Windows x64 MSI/NSIS；core/standard 共四组产物，不再构建 Intel macOS 安装包。
3. 完成后在该 run 的 Artifacts 下载对应版本/profile/target ZIP，解压后核对 SHA256SUMS.txt。run summary 可直接查看体积。

手动运行只产生 Actions artifacts，不创建 tag 或 Release。推送与应用版本一致的 tag 时（当前为 `v0.1.0`），构建成功后附加到对应 **Draft Release**，保持草稿状态。已发布 Release 的附件拒绝覆盖；不自动发布。

本次为本地试用包，未接入开发者证书签名/Apple 公证或 Windows Authenticode。macOS 默认使用完整 .app 的 ad-hoc 签名（signingIdentity 为 -；如提供 APPLE_SIGNING_IDENTITY 则使用该身份）；下载包可能受 Gatekeeper/Windows SmartScreen 提示限制。File 发行策略保持不变；full 的构建成功不代表其签名引擎已获批准。

## 预装包目录（尚未接入正式 standard）

`pnpm package:preinstall <输出目录> <包>...` 把 `.zplugin` 及 `zero.*` 的签名 sidecar 组装成宿主可读取的 `preinstall/` 目录，索引摘要取自实际交付的字节。官方包必须带有 `src-tauri/plugin-publishers.json` 认可的签名。该信任表已登记维护者的发布者公钥（`watson-ed25519-2026`，授权五个官方身份），对应私钥由维护者在仓库外保管；签出官方包后才能组装含官方包的目录，这条路尚未用真实官方签名包走通。

`pnpm package:desktop --profile core --debug --preinstall <目录>` 把这样一个目录作为安装包资源交付，用于在本机走通“安装器自带的预装目录”这条启动路径。构建前脚本重新核对目录布局、每个摘要和官方签名；构建后把 `.app` 内的副本与已核对的目录逐字节比较，并把包列表和比较结果写进 `sizes.json` 的 `preinstall`。Windows 安装器把资源嵌在安装程序里，脚本不做这一步比较。debug 产物在 `build/packages/debug/<profile>`，文件名带 `_debug`，不替换试用包。Tauri 同时会把资源复制到 Cargo 输出目录，所以该目录下的裸可执行文件启动时同样能读到它。

规则不随参数放宽：带静态工具模块的 profile（full 和当前的 standard）一律拒绝，因为同一个 ID 不能同时有静态模块和包；正式安装包只有在 profile 声明了预装工具时才接受该目录，并且必须恰好是这些官方工具、版本与本检出的工具清单一致。目前没有 profile 声明预装工具，所以这条路径现在只用于开发验证。试用 standard 仍内置四个静态工具。切换条件见[预装种子记录](../openspec/changes/enable-core-market-tools/evidence/preinstall-seed-2026-12-14.md)，打包路径的验证见[预装打包记录](../openspec/changes/enable-core-market-tools/evidence/preinstall-packaging-2026-12-20.md)。

## 验证边界

本机构建、前端模块排除、Rust 编译/自动测试、DMG 内容/启动、Hosted Actions 与 Windows 安装实机验证分别记录于 [变更证据](../openspec/changes/package-zero-trial-profiles/evidence/verification.md)。本机证据不代表其他平台通过。
