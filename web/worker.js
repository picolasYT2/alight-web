// Carga el mismo módulo WebAssembly dentro de un worker.
import init, { worker_start, worker_message } from './pkg/vaiven.js';
let ready;
self.onmessage = async (e) => {
  if (e.data.cmd === 'init') {
    ready = init({ module_or_path: e.data.module }).then(worker_start);
    return;
  }
  await ready;
  worker_message(e.data);
};
