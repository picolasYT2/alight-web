// Exportación real: MP4, GIF, PNG y secuencia, verificados con ffprobe/ffmpeg.
import { launch, create, add, suite, OUT } from './lib.mjs';
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
const gl = process.argv.includes('--gl');
const s = suite('exportación' + (gl ? ' (WebGL2)' : ''));
const D = OUT + '/export' + (gl ? '-gl' : ''); fs.mkdirSync(D, { recursive: true });
const ff = (...a) => execFileSync('ffmpeg', ['-y', '-loglevel', 'error', ...a]);
ff('-f', 'lavfi', '-i', 'color=red:s=320x180:r=30:d=0.5[a];color=lime:s=320x180:r=30:d=0.5[b];[a][b]concat=n=2', '-f', 'lavfi', '-i', 'sine=440:d=1', '-c:v', 'libx264', '-pix_fmt', 'yuv420p', '-bf', '2', '-c:a', 'aac', D + '/in.mp4');
const t = await launch({ gl });
const { page, errors } = t;
const st = () => page.evaluate(() => globalThis.vaiven.state());
await create(page, { name: 'Salida' });
await page.getByRole('button', { name: 'Añadir capa' }).click();
const [fc] = await Promise.all([page.waitForEvent('filechooser'), page.locator('.tile', { hasText: 'Video' }).first().click()]);
await fc.setFiles(D + '/in.mp4');
await page.waitForFunction(() => globalThis.vaiven.state().project.layers.length === 1);
await add(page, 'Texto');
await page.locator('.tab', { hasText: 'Tiempo' }).click();
await page.locator('.scrub', { hasText: 'Termina' }).click(); await page.locator('.scrub .num').fill('1'); await page.keyboard.press('Enter');
await page.waitForTimeout(300);
s.ok(Math.max(...(await st()).project.layers.map((l) => l.end)) <= 1034, 'proyecto de un segundo');
async function out(kind, res, tweak) {
  await page.getByRole('button', { name: 'Exportar', exact: true }).click();
  await page.locator('.sheet .seg button', { hasText: kind }).click();
  await page.getByLabel('Tamaño').selectOption({ index: res });
  if (tweak) await tweak();
  const t0 = Date.now();
  await page.locator('.sheet .btn.main').click();
  await page.waitForSelector('.sheet .done, .sheet .warn', { timeout: 60000 });
  if (await page.locator('.sheet .warn').count()) { s.ok(false, kind, await page.locator('.sheet').innerText()); await page.keyboard.press('Escape'); return null; }
  const name = await page.locator('.done').getAttribute('data-name');
  const b64 = await page.evaluate(async () => { const a = new Uint8Array(await globalThis.__vaivenExport.blob.arrayBuffer()); let r = ''; for (let i = 0; i < a.length; i += 32768) r += String.fromCharCode(...a.subarray(i, i + 32768)); return btoa(r); });
  const f = D + '/' + kind.replace(/\W+/g, '') + '.' + name.split('.').pop();
  fs.writeFileSync(f, Buffer.from(b64, 'base64'));
  console.log(`       ${name}: ${(fs.statSync(f).size / 1024).toFixed(0)} KB en ${((Date.now() - t0) / 1000).toFixed(1)} s`);
  await page.locator('.sheet').getByRole('button', { name: 'Cerrar' }).last().click();
  return f;
}
const probe = (f) => JSON.parse(execFileSync('ffprobe', ['-v', 'error', '-count_frames', '-show_streams', '-show_format', '-of', 'json', f]));
const rgb = (f, at, x = 10, y = 10) => [...execFileSync('ffmpeg', ['-loglevel', 'error', '-ss', String(at), '-i', f, '-frames:v', '1', '-vf', `crop=2:2:${x}:${y},format=rgb24`, '-f', 'rawvideo', '-'])].slice(0, 3);
let f = await out('Video', 1);
if (f) {
  const p = probe(f); const v = p.streams.find((x) => x.codec_type === 'video'); const a = p.streams.find((x) => x.codec_type === 'audio');
  s.ok(v.codec_name === 'h264' && v.width === 640 && v.height === 360, 'MP4 H.264 640×360', JSON.stringify([v.codec_name, v.width, v.height]));
  s.ok(v.nb_read_frames === '30' && Math.abs(v.duration - 1) < .02, '30 fotogramas en 1 s', v.nb_read_frames + ' ' + v.duration);
  s.ok(a && Math.abs(a.duration - 1) < .08, 'pista de audio de 1 s', a?.duration);
  const [r, g] = [rgb(f, .2), rgb(f, .8)];
  s.ok(r[0] > 220 && r[1] < 40, 'rojo al inicio', r.join()); s.ok(g[1] > 200 && g[0] < 60, 'verde al final: fotogramas exactos', g.join());
  const edge = [rgb(f, .45), rgb(f, .517)];
  s.ok(edge[0][0] > 200 && edge[1][1] > 200, 'el cambio de color cae en el fotograma 15', JSON.stringify(edge));
  const vol = execFileSync('ffmpeg', ['-i', f, '-af', 'volumedetect', '-vn', '-f', 'null', '-'], { stdio: ['ignore', 'pipe', 'pipe'] });
  const e = (await import('node:child_process')).spawnSync('ffmpeg', ['-i', f, '-af', 'volumedetect', '-vn', '-f', 'null', '-']).stderr.toString();
  s.ok(parseFloat(/max_volume: (-?[\d.]+)/.exec(e)?.[1]) > -30, 'el audio no está en silencio', /max_volume.*/.exec(e)?.[0]); void vol;
}
f = await out('GIF', 0);
if (f) { const v = probe(f).streams[0]; s.ok(v.codec_name === 'gif' && +v.nb_read_frames >= 25, 'GIF animado', JSON.stringify([v.codec_name, v.nb_read_frames])); const g = rgb(f, .8); s.ok(g[1] > 200 && g[0] < 60, 'colores del GIF', g.join()); }
f = await out('Imagen', 1, async () => { await page.getByRole('switch', { name: 'Fondo transparente' }).click(); });
if (f) { const v = probe(f).streams[0]; s.ok(v.codec_name === 'png' && v.width === 640, 'PNG del fotograma actual'); }
f = await out('Secuencia', 0);
if (f) { const l = execFileSync('python3', ['-I', '-c', 'import sys,zipfile;z=zipfile.ZipFile(sys.argv[1]);print(len(z.namelist()),z.testzip())', f]).toString().trim(); s.ok(l === '30 None', 'ZIP con 30 PNG íntegros', l); }
// Cancelar deja el editor utilizable.
await page.getByRole('button', { name: 'Exportar', exact: true }).click(); await page.locator('.sheet .btn.main').click();
await page.getByRole('button', { name: 'Cancelar' }).click(); await page.waitForTimeout(200);
await page.keyboard.press('ArrowRight'); await page.waitForTimeout(300);
s.ok((await st()).time > 0, 'cancelar devuelve el control al editor');
await t.close();
s.end(errors);
