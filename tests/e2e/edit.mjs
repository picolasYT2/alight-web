// Edición: capas, arrastre, fotogramas clave, curvas, grupos, máscaras, historial y guardado.
import { launch, create, add, pixel, near, suite, OUT } from './lib.mjs';
const gl = process.argv.includes('--gl');
const s = suite('edición' + (gl ? ' (WebGL2)' : ''));
const t = await launch({ gl });
const { page, errors } = t;
const st = () => page.evaluate(() => globalThis.vaiven.state());
const layer = async (i) => (await st()).project.layers[i];
const box = () => page.locator('canvas.gpu').boundingBox();
const at = async (fx, fy) => { const b = await box(); return [b.x + b.width * fx, b.y + b.height * fy]; };
const drag = async (a, b) => { await page.mouse.move(...a); await page.mouse.down(); await page.mouse.move((a[0] + b[0]) / 2, (a[1] + b[1]) / 2, { steps: 3 }); await page.mouse.move(...b, { steps: 3 }); await page.mouse.up(); await page.waitForTimeout(120); };
const tab = (n) => page.locator('.tab', { hasText: n }).click();
const setNum = async (row, name, v) => { const r = page.locator('.prop', { hasText: row }).first(); await r.locator('.scrub', { hasText: name }).first().click(); await page.locator('.scrub .num').fill(String(v)); await page.keyboard.press('Enter'); await page.waitForTimeout(80); };
const tl = async () => page.locator('canvas.tl').boundingBox();
const seekX = async (ms) => { const b = await tl(); const d = (await st()).project; const dur = Math.max(4000, ...d.layers.map((l) => l.end)); const z = (b.width - 190 - 40) / 4000; await page.mouse.click(b.x + 202 + ms * z, b.y + 12); await page.waitForTimeout(100); return dur; };

await create(page, { name: 'Edición' });
await add(page, 'Rectángulo');
await page.waitForTimeout(400);
s.ok((await st()).backend === (gl ? 'WebGL2' : 'WebGPU'), 'motor gráfico esperado');
s.ok(near(await pixel(page, .5, .5), [255, 106, 61]), 'el rectángulo se dibuja con su color');
s.ok(near(await pixel(page, .2, .5), [0, 0, 0]), 'el fondo es negro');

await drag(await at(.5, .5), await at(.3, .5));
let l = await layer(0);
s.ok(Math.abs(l.tf.pos.v[0] - 576) < 30, 'arrastrar en el lienzo mueve la capa', l.tf.pos.v[0]);
s.ok(near(await pixel(page, .3, .5), [255, 106, 61]), 'la capa se ve en su nueva posición');
await page.keyboard.press('Control+z'); await page.waitForTimeout(100);
s.ok((await layer(0)).tf.pos.v[0] === 960, 'deshacer un arrastre es un solo paso');
await page.keyboard.press('Control+Shift+z'); await page.waitForTimeout(100);
s.ok((await layer(0)).tf.pos.v[0] < 620, 'rehacer');

await tab('Mover');
await seekX(0);
await page.locator('.prop', { hasText: 'Posición' }).getByRole('button', { name: 'Fotograma clave' }).click();
await seekX(2000);
await setNum('Posición', 'X', 1344);
l = await layer(0);
s.ok(l.tf.pos.keys?.length === 2, 'cambiar un valor animado crea un fotograma clave', JSON.stringify(l.tf.pos));
await seekX(1000); await page.waitForTimeout(200);
s.ok(near(await pixel(page, .53, .42), [255, 106, 61]), 'la interpolación lineal pasa por el centro');
await page.locator('.prop', { hasText: 'Posición' }).getByRole('button', { name: 'Curva de animación' }).click();
await page.locator('.preset', { hasText: 'Mantener' }).click(); await page.waitForTimeout(250);
s.ok(near(await pixel(page, .33, .42), [255, 106, 61]), 'la curva «Mantener» conserva el valor inicial');
await page.locator('.preset', { hasText: 'Suave' }).click(); await page.waitForTimeout(250);
const cv = await page.locator('canvas.curve').boundingBox();
const before = JSON.stringify((await layer(0)).tf.pos.keys[0].e);
await drag([cv.x + cv.width * .44, cv.y + cv.height * .7], [cv.x + cv.width * .8, cv.y + cv.height * .7]);
s.ok(JSON.stringify((await layer(0)).tf.pos.keys[0].e) !== before, 'los tiradores modifican la Bézier');
await page.screenshot({ path: OUT + '/edit-curva.png' });

// División, duplicado y recorte en la línea de tiempo.
await page.keyboard.press('s'); await page.waitForTimeout(100);
let p = (await st()).project;
s.ok(p.layers.length === 2 && p.layers[1].end === p.layers[0].start, 'dividir en el cabezal');
await page.keyboard.press('Control+z'); await page.waitForTimeout(80);
const b = await tl(); const z = (b.width - 230) / 4000;
await page.mouse.click(b.x + 202 + 1500 * z, b.y + 48);
await drag([b.x + 202 + 3000 * z + 5, b.y + 48], [b.x + 202 + 2200 * z, b.y + 48]);
l = await layer(0);
s.ok(l.end > 2000 && l.end < 2400, 'arrastrar el borde recorta la capa', l.end);
await drag([b.x + 202 + 1200 * z, b.y + 40], [b.x + 202 + 1700 * z, b.y + 40]);
l = await layer(0);
s.ok(l.start > 350 && l.start < 650, 'arrastrar la capa la desplaza en el tiempo', l.start);

// Máscara: una elipse recorta un rectángulo blanco.
await page.keyboard.press('Control+a'); await page.keyboard.press('Delete');
await seekX(0);
await add(page, 'Rectángulo'); await tab('Forma'); await setNum('Tamaño', 'Ancho', 1900); await setNum('Tamaño', 'Alto', 1000);
await add(page, 'Elipse');
await page.keyboard.press('Control+a');
await page.locator('.act', { hasText: 'Enmascarar' }).click(); await page.waitForTimeout(350);
p = (await st()).project;
s.ok(p.layers.length === 1 && p.layers[0].kind.Group?.layers.length === 2, 'enmascarar crea un grupo');
s.ok(near(await pixel(page, .53, .42), [255, 106, 61]) && near(await pixel(page, .2, .5), [0, 0, 0]), 'la máscara recorta al contorno de la elipse');
await page.screenshot({ path: OUT + '/edit-mascara.png' });

// Fusión.
await add(page, 'Rectángulo'); await tab('Forma'); await setNum('Tamaño', 'Ancho', 1900); await setNum('Tamaño', 'Alto', 1000);
await tab('Mezcla'); await page.locator('.opt', { hasText: 'Diferencia' }).click(); await page.waitForTimeout(300);
s.ok(near(await pixel(page, .5, .5), [0, 0, 0]) && near(await pixel(page, .1, .5), [255, 106, 61]), 'modo Diferencia correcto', JSON.stringify([await pixel(page, .5, .5), await pixel(page, .1, .5)]));
await page.keyboard.press('Delete');

// Dibujo libre y pluma.
await page.getByRole('button', { name: 'Dibujar' }).click();
await drag(await at(.2, .2), await at(.6, .25));
await page.getByRole('button', { name: 'Dibujar' }).click();
l = await layer(0);
s.ok(l.kind.Path?.contours.length === 1 && l.strokes.length === 1, 'el dibujo libre crea un trazado');
await page.getByRole('button', { name: 'Pluma' }).click();
for (const q of [[.6, .6], [.8, .6], [.7, .8]]) await page.mouse.click(...(await at(...q)));
await page.mouse.click(...(await at(.6, .6))); await page.waitForTimeout(300);
l = await layer(0);
s.ok(l.kind.Path?.contours[0].closed && l.kind.Path.contours[0].nodes.length === 3, 'la pluma cierra un triángulo');
s.ok(near(await pixel(page, .7, .68), [255, 106, 61]), 'el triángulo se rellena');
await page.keyboard.press('Escape');

// Texto con animador.
await add(page, 'Texto');
await page.getByLabel('Texto', { exact: true }).last().fill('ÁÑ 🙂 ok'); await page.waitForTimeout(200);
await page.getByRole('switch', { name: 'Activar animador' }).click();
await page.getByRole('button', { name: 'Animar entrada' }).click(); await page.waitForTimeout(150);
l = await layer(0);
s.ok(l.kind.Text.text === 'ÁÑ 🙂 ok' && l.kind.Text.anim.progress.keys.length === 2, 'texto editable y animador con claves');

// Reproducción y caché.
await seekX(0);
await page.keyboard.press(' '); await page.waitForTimeout(1500);
let q = await st();
s.ok(q.playing && q.time > 700, 'la reproducción avanza', q.time);
await page.keyboard.press(' ');
// Persistencia tras recargar.
await page.waitForTimeout(1400);
const ref = (await st()).project;
await page.reload(); await page.waitForSelector('.project', { timeout: 20000 });
s.ok(await page.locator('.project img').count() === 1, 'el proyecto guardado muestra miniatura');
await page.screenshot({ path: OUT + '/edit-inicio.png' });
await page.locator('.popen').first().click(); await page.waitForSelector('body.editing'); await page.waitForTimeout(900);
const now = (await st()).project;
s.ok(JSON.stringify(now.layers) === JSON.stringify(ref.layers), 'el guardado automático restaura el proyecto idéntico');
await t.close();
s.end(errors);
