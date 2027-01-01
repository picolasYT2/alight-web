# Vaivén

Editor de animación y video que funciona por completo en el navegador. El motor, la
interfaz y los formatos están escritos en **Rust** y se ejecutan como **WebAssembly**,
con **WebGPU** (o **WebGL2** si no está disponible) y **WebCodecs**.

Es un programa original e independiente. No está afiliado a Alight Motion ni incluye
su código, recursos gráficos, textos o shaders. Sí puede **abrir y guardar proyectos
en su formato XML**.

## Qué hace

- Línea de tiempo multicapa: mover, recortar, dividir, reordenar, imantar, marcadores y zoom.
- Fotogramas clave en casi cualquier propiedad, con curvas Bézier editables, rebotes, elástica, escalones y repetición.
- Imágenes, video, audio, texto con animador por letras, 21 figuras paramétricas, pluma, nodos y dibujo libre.
- 139 efectos combinables, todos animables: desenfoques, color, croma, distorsión, estilizado, repetición, 3D, transiciones…
- Grupos anidados, máscaras, recorte a la capa inferior, 28 modos de fusión, vínculos, nulos, cámara 3D y desenfoque de movimiento.
- Exportación a MP4 (H.264, HEVC, VP9 o AV1, con audio), GIF, PNG y secuencia PNG.
- Guardado automático, deshacer, paquetes ZIP, instalación como aplicación y uso sin conexión.
- Interfaz adaptada a móviles (gestos de uno y dos dedos) y a escritorio (atajos de teclado).

Los archivos del usuario **no salen del dispositivo**: no hay servidor.

## Compilar

Requisitos: [Rust](https://rustup.rs) estable y Node 20 o posterior. El script instala
el destino `wasm32-unknown-unknown` y la versión exacta de `wasm-bindgen`.

```bash
scripts/build.sh          # producción, en dist/
scripts/build.sh --dev    # compilación rápida
npx serve dist            # cualquier servidor estático sirve
```

WebGPU y WebCodecs exigen `https://` o `localhost`. Añade `?gl=1` a la dirección para
forzar WebGL2.

## Probar

```bash
cargo test -p vaiven-core -p vaiven-media -p vaiven-render
tests/run.sh edit media export effects movil     # WebGPU
tests/run.sh edit:gl media:gl export:gl          # WebGL2
```

Las pruebas de navegador usan Playwright y `ffmpeg`; comprueban píxeles reales y
verifican los archivos exportados con `ffprobe`.

## Desplegar

`vercel.json` contiene todo lo necesario: al vincular el repositorio, cada `push` a la
rama principal publica en producción y las demás ramas generan una vista previa.
GitHub Actions compila y prueba cada cambio.

## Documentación

- [Arquitectura](docs/ARQUITECTURA.md)
- [Cómo escribir un efecto](docs/EFECTOS.md)
- [Compatibilidad y limitaciones](docs/LIMITACIONES.md)

Licencia MIT. Las tipografías incluidas conservan la suya: `web/fonts/LICENCIAS.txt`.
