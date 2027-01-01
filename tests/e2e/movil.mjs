// Móvil: gestos táctiles reales (CDP) y rendimiento con muchas capas.
import { launch, create, add, suite, OUT } from './lib.mjs';
const s = suite('móvil y rendimiento');
const t = await launch({ mobile: true });
const { page, ctx, errors } = t;
const st = () => page.evaluate(() => globalThis.vaiven.state());
const cdp = await ctx.newCDPSession(page);
const touch = (type, pts) => cdp.send('Input.dispatchTouchEvent', { type, touchPoints: pts.map(([x, y], id) => ({ x, y, id })) });
const swipe = async (a, b, n = 6) => { await touch('touchStart', [a]); for (let i = 1; i <= n; i++) await touch('touchMove', [[a[0] + (b[0] - a[0]) * i / n, a[1] + (b[1] - a[1]) * i / n]]); await touch('touchEnd', []); await page.waitForTimeout(120); };
await create(page, { name: 'Móvil', ratio: 1 });
await add(page, 'Rectángulo');
const c = await page.locator('canvas.gpu').boundingBox(); const m = [c.x + c.width / 2, c.y + c.height / 2];
await swipe(m, [m[0] + 30, m[1] + 40]);
let l = (await st()).project.layers[0];
s.ok(l.tf.pos.v[0] > 600 && l.tf.pos.v[1] > 1050, 'un dedo mueve la capa', JSON.stringify(l.tf.pos.v));
const o = [m[0] + 30, m[1] + 40];
await touch('touchStart', [[o[0] - 30, o[1]]]); await touch('touchStart', [[o[0] - 30, o[1]], [o[0] + 30, o[1]]]);
for (let i = 1; i <= 6; i++) { const r = 30 + i * 6, a = i * .1; await touch('touchMove', [[o[0] - r * Math.cos(a), o[1] - r * Math.sin(a)], [o[0] + r * Math.cos(a), o[1] + r * Math.sin(a)]]); }
await touch('touchEnd', []); await page.waitForTimeout(150);
l = (await st()).project.layers[0];
s.ok(l.tf.scale.v[0] > 1.7 && l.tf.scale.v[0] < 2.6, 'pellizcar escala', l.tf.scale.v[0]);
s.ok(l.tf.rot.v[2] > 20 && l.tf.rot.v[2] < 50, 'girar con dos dedos rota', l.tf.rot.v[2]);
const b = await page.locator('canvas.tl').boundingBox();
await swipe([b.x + 120, b.y + 12], [b.x + 220, b.y + 12]);
s.ok((await st()).time > 500, 'arrastrar la regla mueve el cabezal', (await st()).time);
await add(page, 'Elipse'); await page.waitForTimeout(200);
const ids = (await st()).project.layers.map((x) => x.id);
await touch('touchStart', [[b.x + 50, b.y + 50]]); await page.waitForTimeout(600);
await touch('touchMove', [[b.x + 50, b.y + 80]]); await touch('touchMove', [[b.x + 50, b.y + 90]]); await touch('touchEnd', []); await page.waitForTimeout(150);
s.ok((await st()).project.layers[0].id === ids[1], 'mantener pulsado y arrastrar reordena capas');
const w = await page.evaluate(() => [document.documentElement.scrollWidth, innerWidth]);
s.ok(w[0] <= w[1], 'sin desbordamiento horizontal', w.join());
await page.screenshot({ path: OUT + '/movil.png' });
// Rendimiento: 32 capas estáticas más una animada deben resolverse desde la caché.
await page.keyboard.press('Control+a');
for (let i = 0; i < 4; i++) { await page.keyboard.press('Control+a'); await page.keyboard.press('Control+d'); await page.waitForTimeout(150); }
await page.keyboard.press('Escape'); await page.keyboard.press('Home'); await page.waitForTimeout(500);
await page.keyboard.press('ArrowRight'); await page.waitForTimeout(300);
let q = await st(); const act = q.project.layers.filter((x) => q.time >= x.start && q.time < x.end).length;
s.ok(q.project.layers.length === 32 && q.cacheHits === act && q.passes === act + 1, `${act} capas visibles: ${q.cacheHits} servidas desde la caché, ${q.passes} pasadas`, JSON.stringify([q.project.layers.length, q.cacheHits]));
await page.getByRole('button', { name: 'Repetir' }).click();
const n0 = q.shown, t0 = Date.now(); await page.keyboard.press(' ');
// En equipos sin GPU el ritmo varía mucho: se exige que avance, no una cifra.
const moved = await page.waitForFunction((n) => { const v = globalThis.vaiven.state(); return v.playing && v.shown > n + 10; }, n0, { timeout: 20000 }).then(() => true, () => false);
q = await st(); await page.keyboard.press(' ');
console.log(`       ${((q.shown - n0) / ((Date.now() - t0) / 1000)).toFixed(0)} fps por software, nivel ${q.level}, GPU ${(q.gpuBytes / 1e6).toFixed(0)} MB`);
s.ok(moved, 'la reproducción continúa con 32 capas y baja la calidad si hace falta', `${q.shown - n0} fotogramas`);
await t.close();
s.end(errors);
