# Independent plugin package builder

The five Zero tools provide independent package sources. Build a single tool with `pnpm package:plugins snap` or build all five with `pnpm package:plugins`. The output includes canonical candidates, development archives and digests under `build/plugin-tools/`. The public runtime and signed File engine have their own release gates.

GitHub Actions uses the same builder in one job per tool. The explicit development preview workflow publishes only development archives to a prerelease, then updates the development market index. See [plugin distribution](../../docs/plugins/publishing-github-releases.md).

`pnpm package:preinstall <output-dir> <archive.zplugin>... [--trust-config <public-json>]` lays out the `preinstall/` directory a Standard build ships: `preinstall.json`, each archive and, for `zero.*` identities, the publisher sidecar. An official archive must carry a signature the selected public trust accepts, or nothing is written. The index digest is measured from the bytes that ship. Other identities are copied as an ordinary import without a sidecar, which is how `example.*` preview archives exercise the seed path in a debug build. `pnpm package:desktop --profile core --debug --preinstall <directory>` ships such a directory as an installer resource for local verification: the script re-checks the layout, digests and publisher signatures before building and compares the copy inside the macOS `.app` afterwards. A profile with static tool modules refuses it, and a release installer accepts it only for a profile that declares its preinstalled tools. This does not make Standard use packages; see [packaging](../../docs/packaging.md).

Use the repository's locked Node 24 / pnpm 10.33 toolchain. Install dependencies with `pnpm install --frozen-lockfile` before building. The builder never installs dependencies or executes a plugin's Vite/PostCSS config, package scripts or environment files.

A trust table entry may add `"hostReleases": true`. That flag is the only way a publisher key may describe a host build; authority over plugin identities never implies it, and the flag must be a boolean. `node scripts/host-build-manifest.mjs` (also `pnpm host:build`) uses it for the host build manifest, which says what one Zero build offers to plugins:

```sh
node scripts/host-build-manifest.mjs create --profile core --output build/host-build/core/host-build.json
node scripts/host-build-manifest.mjs sign build/host-build/core/host-build.json --key-id <id> --private-key-file <pem> [--trust-config <public-json>] [--notes-file <json>]
node scripts/host-build-manifest.mjs verify build/host-build/core/host-build.json.signed.json [--trust-config <public-json>]
```

`create` runs the Rust example `host_capabilities` with the profile's own features and target and writes an unsigned manifest; `pnpm package:desktop` does the same after a build. `sign` reads a private key only when invoked explicitly and writes `<file>.signed.json` beside a copy of the input; release notes given with `--notes-file` are signed content. Rust `plugins/host_upgrade.rs` is the authority for the versioned, length-prefixed wire format, and both sides check the shared fixture `tests/fixtures/plugin-publisher/host-build-wire-v1.json`. See [the protocol status](../../docs/plugins/protocol-v1.md#宿主升级预检查).

```sh
node scripts/plugin-packages/build.mjs build /absolute/tool-root /absolute/public-sdk-root /absolute/output
node scripts/plugin-packages/build.mjs check /absolute/output/example.tool-1.0.0.zplugin
node --test tests/integration/pluginPackages/build.test.mjs
```

A plugin root contains `manifest.json`, `package.json`, `pnpm-lock.yaml`, the HTML `manifest.main` and its own source/assets. The manifest uses the existing Web v2 schema. Optional `background.main` names an existing `.js` source module, emitted under the same archive path. The archive has **root** `manifest.json`, HTML and assets, without an enclosing tool directory. `zero.*` is accepted as a build identity; only the host's publisher verifier may grant official identity.

The SDK root is an explicitly supplied separate directory with `package.json`, self-contained `index.ts` and optional source subpaths such as `react.tsx`. Imports use `@zero/sdk` or `@zero/sdk/react`. SDK files undergo the same transitive boundary checks and cannot reach back into `src/core`. A future published SDK distribution can adapt its entry layout explicitly; this CLI currently takes the standalone SDK source root.

```js
import { buildPluginPackage, checkPluginPackage } from './scripts/plugin-packages/build.mjs';

const result = await buildPluginPackage({
  pluginRoot, sdkRoot, outputDir,
  signal: abortController.signal,
  limits: { maxUnpackedBytes: 8 * 1024 * 1024 },
});
const inspection = await checkPluginPackage({ archivePath: result.output });
// checkPluginPackage also accepts { bytes: Buffer, signal, limits }.
// result: output, sha256, manifest, files, expandedBytes, archiveBytes,
//         sourceFiles, publisherVerified:false, releaseApproved:false.
```

The TypeScript compiler AST checks static/re-export/type-only/literal dynamic imports before Vite compiles. Local TS path aliases are resolved and checked by real path. Declared libraries are allowed only inside physical `node_modules` packages, including normal pnpm symlinks into its store; their dependencies must also be declared. Symlinks into host/peer source, native `@tauri-apps/*`, undeclared libraries, computed imports, plugin `require`, inherited tsconfig files and dynamic import globs fail. Vite's resolved runtime modules are checked too; `.d.ts` files are never substituted for a library's executable entry.

HTML/CSS asset references and `new URL(..., import.meta.url)` are checked before Vite's direct file reads. The initial supported asset syntax is deliberately conservative: local paths, quoted/unquoted HTML `src/href/poster/data`, CSS `url()` and quoted `@import`. HTML is parsed with the locked Vite distribution's bundled parse5; its actual asset-source registry is read through the TypeScript AST, with unsupported upstream layouts/filters failing closed. Encoded/escaped asset URLs, `srcset`, `imagesrcset`, asset-bearing `meta[content]`, SVG `xlink:href`, inline scripts and remote asset references are rejected; use explicit local module imports instead. The Vite parser/registry distribution paths are part of this locked build-tool dependency and require review if Vite changes its internal layout. This is a build provenance boundary, not a runtime sandbox for arbitrary JavaScript. Runtime permissions, CSP, session grants and provider checks remain required.

Defaults cap source files at 1024, aggregate source bytes at 32 MiB, expanded archive bytes at 32 MiB, compressed bytes at 16 MiB and elapsed work at 60 seconds. Options may lower these limits. Cancellation/deadline checks run during source traversal, Vite hooks, ZIP compression/decompression and before atomic output publication; synchronous compiler work yields only at those checkpoints. Failed builds remove their isolated temporary staging directory, preserve existing output and do not prepare shared test fixtures. Archive entries have fixed UTC timestamps, sorted paths and normalized modes, producing deterministic bytes under the same locked toolchain.

The lockfile's presence is required; this tool does not prove that an existing `node_modules` matches its integrity entries. That is the preceding frozen installation/CI gate's responsibility. The archive checker limits compressed and streaming expanded bytes, rejects unsafe/symlink paths and checks manifest entries. It intentionally does not replace the Rust installer's ZIP/transaction/compatibility/signature validation.
