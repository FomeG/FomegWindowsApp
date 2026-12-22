// Chạy các module của app (src/lib/*.js, *.svelte.js) trong Node: `npm run test:js`. Rune được biên dịch bằng Svelte có sẵn.
// Biên dịch kiểu 'server' nên $effect không chạy: chỉ test được phần logic, không test được effect.
import { registerHooks } from 'node:module';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { compileModule } from 'svelte/compiler';

registerHooks({
  load(url, ctx, next) {
    if (url.endsWith('/package.json')) {
      // Vite cho import thẳng từng trường của tệp JSON
      const { version } = JSON.parse(readFileSync(fileURLToPath(url), 'utf8'));
      return { format: 'module', source: `export const version = ${JSON.stringify(version)};`, shortCircuit: true };
    }
    if (!url.startsWith('file:') || !/\/src\/.*\.js$/.test(url)) return next(url, ctx);
    const filename = fileURLToPath(url);
    let source = readFileSync(filename, 'utf8');
    if (url.endsWith('.svelte.js')) source = compileModule(source, { filename, generate: 'server', dev: false }).js.code;
    source = source.replaceAll('import.meta.env', '({ DEV: true, PROD: false })').replaceAll('import.meta.hot', 'undefined');
    return { format: 'module', source, shortCircuit: true };
  },
});

const saved = new Map();
globalThis.localStorage = {
  getItem: (k) => saved.get(k) ?? null,
  setItem: (k, v) => saved.set(k, String(v)),
  removeItem: (k) => saved.delete(k),
};
globalThis.document = { documentElement: { dataset: {}, lang: 'vi' } };
globalThis.location = { search: '' };
