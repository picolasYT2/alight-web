// Funcionamiento sin conexión: red primero para la aplicación, caché para fuentes.
const NAME = 'vaiven-__BUILD__';
self.addEventListener('install', (e) => e.waitUntil(caches.open(NAME)
  .then((c) => c.addAll(['/', '/style.css', '/main.js', '/worker.js', '/pkg/vaiven.js', '/pkg/vaiven_bg.wasm', '/fonts/inter.woff2', '/icons/icon.svg']))
  .then(() => self.skipWaiting())));
self.addEventListener('activate', (e) => e.waitUntil(caches.keys()
  .then((k) => Promise.all(k.filter((n) => n !== NAME).map((n) => caches.delete(n)))).then(() => self.clients.claim())));
self.addEventListener('fetch', (e) => {
  const u = new URL(e.request.url);
  if (e.request.method !== 'GET' || u.origin !== location.origin) return;
  const save = (r) => { if (r.ok) { const c = r.clone(); caches.open(NAME).then((k) => k.put(e.request, c)); } return r; };
  if (u.pathname.startsWith('/fonts/')) {
    e.respondWith(caches.match(e.request).then((r) => r || fetch(e.request).then(save)));
  } else {
    e.respondWith(fetch(e.request).then(save).catch(() => caches.match(e.request).then((r) => r || caches.match('/'))));
  }
});
