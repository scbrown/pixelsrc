import { readFileSync, writeFileSync } from 'node:fs';
import assert from 'node:assert/strict';

const cargo = readFileSync(new URL('../Cargo.toml', import.meta.url), 'utf8');
const version = cargo.match(/\[package\][\s\S]*?^version\s*=\s*"([^"]+)"/m)?.[1];
assert.ok(version, 'Cargo package version must be present');
const path = new URL('./package.json', import.meta.url);
const pkg = JSON.parse(readFileSync(path, 'utf8'));
if (process.argv.includes('--check')) {
  assert.equal(pkg.version, version, 'npm version must equal Cargo version');
} else {
  pkg.version = version;
  writeFileSync(path, `${JSON.stringify(pkg, null, 2)}\n`);
}
