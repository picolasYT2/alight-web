// Utilidades de prueba: servidor estático y navegador con WebGPU por software.
import http from 'node:http';
import fs from 'node:fs';
import path from 'node:path';
import { createRequire } from 'node:module';
const require = createRequire(import.meta.url);
let pw;
try { pw = require('playwright'); } catch { pw = require(process.env.PLAYWRIGHT ?? '/opt/node22/lib/node_modules/playwright'); }
export const ROOT = path.resolve(import.meta.dirname, '../../dist');
export const OUT = path.resolve(import.meta.dirname, '../out');
fs.mkdirSync(OUT, { recursive: true });
const MIME = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.wasm': 'application/wasm', '.woff2': 'font/woff2', '.svg': 'image/svg+xml', '.png': 'image/png', '.webmanifest': 'application/manifest+json' };
export function serve() {
  return new Promise((ok) => {
    const s = http.createServer((q, r) => {
      const f = path.join(ROOT, decodeURIComponent(new URL(q.url, 'http://x').pathname));
      const p = f.endsWith('/') ? f + 'index.html' : f;
      if (!p.startsWith(ROOT) || !fs.existsSync(p)) { r.writeHead(404).end(); return; }
      r.writeHead(200, { 'content-type': MIME[path.extname(p)] ?? 'application/octet-stream' });
      fs.createReadStream(p).pipe(r);
    }).listen(0, () => ok({ url: `http://localhost:${s.address().port}/`, close: () => s.close() }));
  });
}
export async function launch({ mobile = false, gl = false } = {}) {
  // VAIVEN_URL permite probar un despliegue en lugar de dist/.
  const srv = process.env.VAIVEN_URL ? { url: process.env.VAIVEN_URL, close() {} } : await serve();
  const browser = await pw.chromium.launch({ ...(process.env.VAIVEN_URL && process.env.HTTPS_PROXY ? { proxy: { server: process.env.HTTPS_PROXY } } : {}), args: ['--enable-unsafe-webgpu', '--enable-unsafe-swiftshader', '--use-webgpu-adapter=swiftshader', '--use-vulkan=swiftshader', '--enable-features=Vulkan,DefaultANGLEVulkan,VulkanFromANGLE', '--use-angle=swiftshader', '--autoplay-policy=no-user-gesture-required'] });
  const ctx = await browser.newContext(mobile
    ? { viewport: { width: 390, height: 800 }, deviceScaleFactor: 2, hasTouch: true, isMobile: true, locale: 'es' }
    : { viewport: { width: 1360, height: 820 }, locale: 'es', acceptDownloads: true });
  const page = await ctx.newPage();
  page.setDefaultTimeout(8000);
  const errors = [];
  page.on('pageerror', (e) => errors.push('pageerror: ' + e.message.slice(0, 600)));
  page.on('console', (m) => { if (['error', 'warning'].includes(m.type()) && !/favicon|powerPreference|GPU stall|404|willReadFrequently/.test(m.text())) errors.push(m.type() + ': ' + m.text().slice(0, 900)); });
  await page.goto(srv.url + (gl ? '?gl=1' : ''));
  await page.waitForSelector('.home', { timeout: 30000 });
  const close = async () => { await browser.close(); srv.close(); };
  return { page, ctx, errors, close, url: srv.url };
}
export async function create(page, { name = 'Prueba', ratio = 0 } = {}) {
  await page.getByRole('button', { name: 'Nuevo proyecto' }).first().click();
  await page.getByLabel('Nombre').fill(name);
  await page.locator('.ratio').nth(ratio).click();
  await page.locator('.sheet').getByRole('button', { name: 'Crear' }).click();
  await page.waitForSelector('body.editing');
  await page.waitForFunction(() => /WebG/.test(document.querySelector('.badge').textContent), null, { timeout: 20000 });
}
export async function add(page, name) {
  await page.getByRole('button', { name: 'Añadir capa' }).click();
  await page.locator('.tile', { hasText: name }).first().click();
  await page.waitForTimeout(150);
}
/** Color medio RGBA en una fracción del lienzo visible. */
export async function pixel(page, fx, fy) {
  const box = await page.locator('canvas.gpu').boundingBox();
  const shot = await page.screenshot({ clip: { x: Math.round(box.x + box.width * fx), y: Math.round(box.y + box.height * fy), width: 2, height: 2 } });
  return page.evaluate(async (b64) => {
    const i = new Image(); i.src = 'data:image/png;base64,' + b64; await i.decode();
    const c = document.createElement('canvas'); c.width = c.height = 1; const x = c.getContext('2d'); x.drawImage(i, 0, 0, 1, 1);
    return [...x.getImageData(0, 0, 1, 1).data];
  }, shot.toString('base64'));
}
export const near = (a, b, t = 14) => a.slice(0, 3).every((v, i) => Math.abs(v - b[i]) <= t);
export function suite(name) {
  let bad = 0;
  return {
    ok(c, m, extra = '') { if (!c) bad++; console.log(`${c ? '  ok ' : ' FALLO'} ${m}${c ? '' : ' ' + extra}`); },
    end(errors = []) {
      for (const e of errors) { bad++; console.log(' ERROR', e); }
      console.log(`${name}: ${bad ? bad + ' fallos' : 'todo correcto'}`);
      process.exitCode = bad ? 1 : 0;
    },
  };
}
