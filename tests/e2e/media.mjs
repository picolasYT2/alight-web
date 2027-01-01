// Medios: importar imagen, video y audio; croma; reproducción sincronizada; XML y paquete.
import { launch, create, add, pixel, near, suite, OUT } from './lib.mjs';
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
// La matriz de color del decodificador varía entre sistemas: se exige el canal dominante.
const dom = (c, i) => c[i] > 190 && [0, 1, 2].every((k) => k === i || c[k] < 90);
const gl = process.argv.includes('--gl');
const s = suite('medios' + (gl ? ' (WebGL2)' : ''));
const D = OUT + '/medios' + (gl ? '-gl' : ''); fs.mkdirSync(D, { recursive: true });
const ff = (...a) => execFileSync('ffmpeg', ['-y', '-loglevel', 'error', ...a]);
// Video cuyo color cambia cada segundo: rojo, verde, azul. Permite comprobar el instante exacto.
ff('-f', 'lavfi', '-i', 'color=red:s=640x360:r=30:d=1[a];color=lime:s=640x360:r=30:d=1[b];color=blue:s=640x360:r=30:d=1[c];[a][b][c]concat=n=3,scale=out_color_matrix=bt709:out_range=tv', '-f', 'lavfi', '-i', 'sine=440:d=3', '-c:v', 'libx264', '-pix_fmt', 'yuv420p', '-g', '24', '-colorspace', 'bt709', '-color_primaries', 'bt709', '-color_trc', 'bt709', '-c:a', 'aac', '-shortest', D + '/rgb.mp4');
ff('-f', 'lavfi', '-i', 'color=0x00d030:s=640x360,drawbox=x=220:y=100:w=200:h=160:color=white:t=fill', '-frames:v', '1', D + '/croma.png');
ff('-f', 'lavfi', '-i', 'sine=880:d=2', D + '/tono.wav');
const t = await launch({ gl });
const { page, errors } = t;
const st = () => page.evaluate(() => globalThis.vaiven.state());
const bring = async (tile, file) => {
  await page.getByRole('button', { name: 'Añadir capa' }).click();
  const [fc] = await Promise.all([page.waitForEvent('filechooser'), page.locator('.tile', { hasText: tile }).first().click()]);
  const n = (await st()).project.layers.length;
  await fc.setFiles(file);
  await page.waitForFunction((n) => globalThis.vaiven.state().project.layers.length > n, n, { timeout: 15000 });
  await page.waitForTimeout(500);
};
const seek = async (ms) => { await page.keyboard.press('Home'); await page.evaluate(() => document.activeElement?.blur()); for (let i = 0; i < Math.floor(ms / 333.4 + .01); i++) await page.keyboard.press('Shift+ArrowRight'); await page.waitForTimeout(700); };
await create(page, { name: 'Medios' });
await bring('Video', D + '/rgb.mp4');
let q = await st();
s.ok(Math.abs(q.project.media[0].dur - 3000) < 60 && q.project.media[0].audio && q.audio === 1, 'video importado con duración y audio');
s.ok(dom(await pixel(page, .5, .3), 0), 'fotograma inicial rojo', JSON.stringify(await pixel(page, .5, .3)));
await seek(1340); s.ok(dom(await pixel(page, .5, .3), 1), 'a 1,3 s es verde', JSON.stringify(await pixel(page, .5, .3)));
await seek(2340); s.ok(dom(await pixel(page, .5, .3), 2), 'a 2,3 s es azul', JSON.stringify(await pixel(page, .5, .3)));
await page.keyboard.press('Home'); await page.keyboard.press(' '); await page.waitForTimeout(1600);
q = await st(); const c = await pixel(page, .5, .3);
s.ok(q.playing && q.time > 900, 'el video se reproduce', JSON.stringify([q.playing, q.time]));
await page.keyboard.press(' '); await page.waitForTimeout(300);
await page.locator('.tab', { hasText: 'Tiempo' }).click();
await page.getByRole('switch', { name: 'Invertir' }).click(); await seek(340);
s.ok(dom(await pixel(page, .5, .3), 2), 'invertido: empieza en azul', JSON.stringify(await pixel(page, .5, .3)));
await page.getByRole('button', { name: 'Extraer audio' }).click(); await page.waitForTimeout(150);
q = (await st()).project;
s.ok(q.layers.length === 2 && q.layers[1].kind.Audio && q.layers[0].clip.mute, 'extraer el audio a otra capa');
await page.screenshot({ path: OUT + '/media-video.png' });

await page.keyboard.press('Home');
await bring('Imagen', D + '/croma.png'); await page.waitForTimeout(300);
s.ok(near(await pixel(page, .1, .1), [0, 208, 48], 12), 'imagen importada');
await page.locator('.tab', { hasText: 'Efectos' }).click();
await page.getByRole('button', { name: 'Añadir efecto' }).click();
await page.getByLabel('Buscar efecto').fill('chroma'); await page.locator('.fxcard').first().click(); await page.waitForTimeout(600);
s.ok(dom(await pixel(page, .1, .3), 2) && near(await pixel(page, .42, .42), [255, 255, 255], 8), 'el croma deja ver el video y conserva el sujeto', JSON.stringify([await pixel(page, .1, .3), await pixel(page, .42, .42)]));
await page.screenshot({ path: OUT + '/media-croma.png' });
await bring('Audio', D + '/tono.wav');
q = (await st()).project;
s.ok(q.layers.some((l) => l.kind.Audio && Math.abs(l.end - l.start - 2000) < 40), 'audio importado con su duración');
await page.waitForTimeout(1300);

// XML y paquete: exportar, volver a importar y comparar.
await page.keyboard.press('Escape');
const grab = async (name) => { const [d] = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name }).click()]); const f = D + '/' + d.suggestedFilename(); await d.saveAs(f); return f; };
const xml = await grab('XML de Alight Motion'); const zip = await grab('Paquete del proyecto');
const x = fs.readFileSync(xml, 'utf8');
s.ok(x.includes('<scene ') && x.includes('fillVideo=') && x.includes('com.vaiven.effects.chroma'), 'XML exportado');
const orig = (await st()).project;
await page.getByRole('button', { name: 'Volver a proyectos' }).click(); await page.waitForSelector('.project');
const imp = async (f) => { const [fc] = await Promise.all([page.waitForEvent('filechooser'), page.getByRole('button', { name: 'Importar' }).click()]); await fc.setFiles(f); await page.waitForSelector('body.editing'); await page.waitForTimeout(1500); return (await st()).project; };
const z = await imp(zip);
const df = (a, b, p = '') => (typeof a !== 'object' || !a || !b) ? (a === b ? [] : [`${p}: ${a} → ${b}`]) : [...new Set([...Object.keys(a), ...Object.keys(b)])].flatMap((k) => df(a[k], b[k], p + '.' + k));
s.ok(!df(orig.layers, z.layers).length && z.media.every((m) => !m.missing), 'el paquete ZIP restaura capas y archivos', df(orig.layers, z.layers).slice(0, 5).join(' ') + JSON.stringify(z.media));
s.ok(dom(await pixel(page, .1, .3), 2), 'el proyecto importado se ve igual', JSON.stringify(await pixel(page, .1, .3)));
await page.getByRole('button', { name: 'Volver a proyectos' }).click(); await page.waitForSelector('.project');
const y = await imp(xml);
s.ok(y.layers.length === orig.layers.length && y.media.every((m) => m.missing), 'XML importado; los archivos quedan por ubicar');
await page.screenshot({ path: OUT + '/media-xml.png' });
await t.close();
s.end(errors);
