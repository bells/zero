import fs from 'node:fs/promises';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { isDeepStrictEqual } from 'node:util';
import { buildPluginPackage, checkPluginPackage } from './build.mjs';
import { stageRelease } from './history.mjs';
import { checkVersion, pluginDirectory, root, setVersion } from './versions.mjs';

export async function prepareRelease(tool, tag, archive, base = root) {
  if (!tag || !archive) throw new Error('Release preparation requires a tag and an archive');
  const manifest = await checkVersion(tool, tag, base);
  const filename = `${manifest.id}-${manifest.version}.zplugin`;
  const stat = await fs.lstat(archive);
  if (!stat.isFile() || stat.size > 16 * 1024 * 1024 || path.basename(archive) !== filename) {
    throw new Error('Invalid release archive name or size');
  }
  const report = await checkPluginPackage({ bytes: await fs.readFile(archive) });
  if (!isDeepStrictEqual(report.manifest, manifest)) throw new Error('Archive differs from source manifest');
  return { tag, filename, manifest, sha256: report.sha256, make_latest: 'false', releaseApproved: false };
}

export async function runPlugin([action, tool, value, archive, ...extra], base = root) {
  const pluginRoot = path.join(pluginDirectory(tool, base), 'package');
  if (!extra.length && action === 'stage') {
    const plan = await prepareRelease(tool, value, archive, base);
    return stageRelease({ base, plan, archivePath: archive });
  }
  if (!extra.length && action === 'release') return prepareRelease(tool, value, archive, base);
  if (archive === undefined) {
    if (action === 'version') return setVersion(tool, value, base);
    if (action === 'check') return checkVersion(tool, value, base);
    if (action === 'build') {
      await checkVersion(tool, undefined, base);
      const outputDir = value ?? path.join(base, 'build/plugin-tools/archives');
      const { output, sha256 } = await buildPluginPackage({
        pluginRoot,
        sdkRoot: path.join(base, 'src/sdk'),
        outputDir,
      });
      return { output, sha256 };
    }
  }
  throw new Error(
    'Usage: pnpm plugin version <tool> <version> | check <tool> [tag] | build <tool> [output] | release|stage <tool> <tag> <archive>',
  );
}

if (process.argv[1] && import.meta.url === pathToFileURL(path.resolve(process.argv[1])).href) {
  runPlugin(process.argv.slice(2))
    .then((result) => console.log(JSON.stringify(result, null, 2)))
    .catch((error) => {
      console.error(error.message);
      process.exitCode = 1;
    });
}
