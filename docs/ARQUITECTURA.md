# Arquitectura

```
crates/core    Modelo, animación, geometría, edición, registro de efectos, XML   (sin navegador)
crates/media   MP4/MOV (lectura y escritura), GIF, PNG, ZIP, WAV                 (sin navegador)
crates/render  Compositor wgpu: pasadas, caché, fusión, motion blur              (WebGPU / WebGL2)
crates/app     Interfaz, gestos, IndexedDB, Web Audio, WebCodecs, workers        (WebAssembly)
web/           Página, estilos, tipografías, iconos y service worker
```

`core` y `media` no dependen de la web y se prueban de forma nativa.

## Documento

`Project` es un árbol de `Layer`. El tiempo va en milisegundos y los fotogramas clave son
relativos al inicio de su capa. Toda propiedad animable es un `Prop` (1 a 4 componentes)
con una ruta estable, como `tf.pos` o `fx.12.radius`; la interfaz, el historial y el XML
se apoyan en esas rutas. Imágenes y videos son figuras con relleno de tipo *medio*, y una
capa de ajuste es una figura con relleno de tipo *fondo*.

El historial guarda instantáneas `Rc<Project>`. Un arrastre completo es un solo paso.

## Render

Por cada capa visible, de abajo arriba:

1. **Contenido** a la densidad con que se verá: figuras y texto con Canvas 2D subido
   directamente a textura, medios desde `VideoFrame`/`ImageBitmap`, grupos por recursión.
2. **Efectos** en el espacio local de la capa. Cada uno puede ampliar el margen y bajar la
   resolución de sus pasadas según el radio.
3. **Composición** por homografía inversa en el fragmento: da perspectiva, bordes suaves y
   desenfoque de movimiento (hasta 16 muestras) en una sola pasada.

**Caché.** Cada capa guarda su contenido y su resultado con efectos, indexados por una
huella de todo lo que los afecta. Si no cambia, solo se recompone. Además se conservan
fotogramas completos durante la reproducción (barra verde en la regla), con un límite de
72 MB en móviles y 320 MB en escritorio. Las texturas se reciclan.

**Previsualización adaptativa.** La densidad sigue al tamaño en pantalla y, al reproducir,
baja o sube entre 100 % y 25 % según el tiempo real por fotograma.

## Exportación

Ocurre en un Web Worker con su propio motor y un `OffscreenCanvas`, así que la interfaz no
se bloquea. El MP4 de origen se lee por trozos y se decodifica con `VideoDecoder`; si no es
posible, la ventana principal busca el fotograma en un `<video>`. `VideoEncoder` recibe los
fotogramas con contrapresión y el contenedor lo escribe `vaiven-media`. El audio se mezcla
con `OfflineAudioContext` usando el mismo grafo que la vista previa. GIF y PNG se comprimen
en paralelo en un grupo de workers que comparten el módulo WebAssembly ya compilado.

## Almacenamiento

IndexedDB `vaiven`: `projects` (JSON y miniatura), `media` (archivos por proyecto), `fonts`
y `settings`. Se guarda 0,9 s después del último cambio y al ocultar la página.
