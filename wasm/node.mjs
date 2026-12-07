import { readFile } from 'node:fs/promises';
import init from './pkg/pixelsrc.js';

await init({ module_or_path: await readFile(new URL('./pkg/pixelsrc_bg.wasm', import.meta.url)) });

export * from './pkg/pixelsrc.js';
export { default } from './pkg/pixelsrc.js';
