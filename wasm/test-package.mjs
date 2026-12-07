import { mkdtempSync, rmSync, copyFileSync, readFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { execFileSync } from 'node:child_process';
import { fileURLToPath, pathToFileURL } from 'node:url';
import assert from 'node:assert/strict';

const root = fileURLToPath(new URL('.', import.meta.url));
const dir = mkdtempSync(join(tmpdir(), 'pixelsrc-package-'));
try {
  execFileSync(process.execPath, [join(root, 'sync-version.mjs'), '--check'], { stdio: 'inherit' });
  const packed = JSON.parse(execFileSync('npm', ['pack', '--json', '--pack-destination', dir], { cwd: root, encoding: 'utf8' }));
  execFileSync('npm', ['install', '--ignore-scripts', '--no-audit', '--no-fund', join(dir, packed[0].filename)], { cwd: dir, stdio: 'inherit' });
  const installed = join(dir, 'node_modules', '@stiwi', 'pixelsrc-wasm');
  const manifest = JSON.parse(readFileSync(join(installed, 'package.json'), 'utf8'));
  assert.equal(manifest.exports['.'].default, './pkg/pixelsrc.js');
  const browser = await import(pathToFileURL(join(installed, 'pkg/pixelsrc.js')));
  await browser.default({ module_or_path: readFileSync(join(installed, 'pkg/pixelsrc_bg.wasm')) });
  assert.ok(browser.prime(true).length > 0, 'Browser entry retains explicit initialization');
  copyFileSync(join(root, 'test.mjs'), join(dir, 'test.mjs'));
  execFileSync(process.execPath, ['-e', "import('@stiwi/pixelsrc-wasm')"], { cwd: dir, stdio: 'inherit' });
  execFileSync(process.execPath, ['test.mjs'], { cwd: dir, stdio: 'inherit' });
} finally {
  rmSync(dir, { recursive: true, force: true });
}
