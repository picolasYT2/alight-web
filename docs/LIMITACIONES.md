# Compatibilidad y limitaciones

## Navegadores

| | Edición | Exportar MP4 |
|---|---|---|
| Chrome, Edge y derivados | WebGPU o WebGL2 | Sí |
| Safari 16.4 o posterior | WebGPU o WebGL2 | Según versión y dispositivo |
| Firefox | WebGPU o WebGL2 | Según versión y sistema |

Las pruebas automáticas se ejecutan solo en Chromium. Los códecs dependen del navegador y
del sistema; si falta el elegido se usa otro y se avisa. Donde no hay codificador AAC, el
MP4 lleva audio Opus, que algunos reproductores antiguos no admiten.

## XML de Alight Motion

El formato no tiene especificación pública. El lector se escribió a partir de la estructura
conocida de esos archivos y **no se ha validado con una colección de proyectos reales**.

- Se conservan: capas, grupos, tiempos, transformaciones, claves y curvas Bézier, rellenos, bordes, texto, medios y modos de fusión.
- Los efectos con equivalente se convierten de forma **aproximada**: los shaders son propios y el resultado no es idéntico píxel a píxel.
- Los efectos y elementos sin equivalente se guardan intactos y se reescriben al exportar.
- Los efectos de Vaivén se exportan con identificador `com.vaiven.effects.*`, que otros programas ignorarán.
- El orden de apilado puede variar entre versiones: el diálogo de importación permite invertirlo.
- Para no perder nada, usa el paquete ZIP.

## Multimedia

- El audio se decodifica entero en memoria: unos 23 MB por minuto en estéreo.
- El remapeo de tiempo silencia el audio de la capa; cambiar la velocidad cambia el tono.
- El video invertido va más lento al exportar, porque hay que decodificar hacia atrás por bloques.
- Las imágenes se limitan a 4096 px de lado y la salida, a 3840 px.
- El MP4 se arma en memoria: los videos muy largos en 4K pueden agotarla en móviles.
- Los SVG se importan como imagen, no como trazados editables.
- Cada fotograma de GIF lleva su propia paleta: más calidad y más peso.

## Almacenamiento

Los proyectos viven en el navegador. Borrar los datos del sitio los elimina: exporta
paquetes ZIP como copia de seguridad.
