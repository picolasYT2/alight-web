// Arranque mínimo: compila el módulo una vez y lo comparte con los workers.
import init, { start, project_json } from './pkg/vaiven.js';
const fail = (e) => {
  console.error(e);
  const b = document.querySelector('.boot p');
  if (b) b.textContent = 'No se pudo iniciar: ' + (e?.message ?? e) + '. Actualiza el navegador y vuelve a intentarlo.';
};
try {
  const url = new URL('./pkg/vaiven_bg.wasm', import.meta.url);
  await init({ module_or_path: url });
  await start();
  globalThis.vaiven = { state: () => JSON.parse(project_json()) };
  if ('serviceWorker' in navigator && location.protocol === 'https:') navigator.serviceWorker.register('/sw.js');
} catch (e) { fail(e); }
