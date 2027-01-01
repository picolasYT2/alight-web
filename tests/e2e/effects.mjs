// Explorador de efectos: renderiza la miniatura de cada uno y arma hojas de contacto.
import { launch, create, add, suite, OUT } from './lib.mjs';
const gl = process.argv.includes('--gl');
const s = suite('efectos' + (gl ? ' (WebGL2)' : ''));
const t = await launch({ gl });
const { page, errors } = t;
await create(page, { name: 'Efectos' });
await add(page, 'Estrella');
await page.locator('.tab', { hasText: 'Efectos' }).click();
await page.getByRole('button', { name: 'Añadir efecto' }).click();
const cats = await page.locator('.cat').allTextContents();
let total = 0;
for (let i = 0; i < cats.length; i++) {
  await page.locator('.cat').nth(i).click();
  const n = await page.locator('.fxcard').count();
  total += n;
  await page.waitForFunction(() => [...document.querySelectorAll('.fxcard canvas')].every((c) => c.getContext('2d').getImageData(84, 52, 1, 1).data[3] > 0), null, { timeout: 40000 }).catch(() => {});
  const r = await page.evaluate(() => {
    const cs = [...document.querySelectorAll('.fxcard')];
    const W = 168, H = 124, N = 6;
    const o = document.createElement('canvas'); o.width = W * N; o.height = H * Math.ceil(cs.length / N);
    const x = o.getContext('2d'); x.fillStyle = '#111'; x.fillRect(0, 0, o.width, o.height); x.font = '12px sans-serif';
    const bad = [];
    cs.forEach((c, k) => {
      const cv = c.querySelector('canvas'); const px = k % N * W, py = (k / N | 0) * H;
      x.drawImage(cv, px, py); x.fillStyle = '#fff'; x.fillText(c.textContent, px + 4, py + 118);
      if (cv.getContext('2d').getImageData(84, 52, 1, 1).data[3] === 0) bad.push(c.textContent);
    });
    return { url: o.toDataURL('image/png'), bad };
  });
  (await import('node:fs')).writeFileSync(`${OUT}/fx-${gl ? 'gl-' : ''}${i}.png`, Buffer.from(r.url.split(',')[1], 'base64'));
  s.ok(r.bad.length === 0, `${cats[i]}: ${n} efectos con imagen`, r.bad.join(', '));
}
s.ok(total > 130, `total: ${total} efectos`);
// Aplicar uno, animarlo y desactivarlo.
await page.getByLabel('Buscar efecto').fill('gaussiano');
await page.locator('.fxcard').first().click(); await page.waitForTimeout(300);
const st = () => page.evaluate(() => globalThis.vaiven.state());
s.ok((await st()).project.layers[0].effects[0]?.kind === 'blur_gauss', 'buscar y aplicar un efecto');
await page.locator('.fx .prop').first().getByRole('button', { name: 'Fotograma clave' }).click();
s.ok(Object.values((await st()).project.layers[0].effects[0].params).some((p) => p.keys?.length), 'los parámetros de efectos se animan');
const a = (await st());
await page.waitForTimeout(300);
s.ok(a.cacheHits + a.passes > 0, 'la caché de capas informa su actividad');
await t.close();
s.end(errors);
