# Cómo escribir un efecto

Los efectos viven en `crates/core/effects/*.fx`. De cada bloque salen el panel, los
fotogramas clave, el XML y el pipeline de GPU: no hay que tocar Rust.

```
@effect mi_tinte "Mi tinte" color
@param col color "Color" #ff6a3d
@param amt float "Intensidad" 50 0 100
@pad amt*0.5 + size*0.1
@pass
fn fx(p: vec2f) -> vec4f {
  let c = smp(p);
  return pre(mix(unp(c), col.rgb, amt * 0.01), c.a);
}
@end
```

- **Tipos:** `float def min max`, `angle def`, `bool def`, `enum def A|B|C`, `color #rrggbb[aa]`, `point x y`.
- **`@pad`**: margen extra alrededor de la capa (parámetro × factor; `size` es el lado mayor).
- **`@pass [escala | auto:parametro]`**: pasadas en orden; `auto` baja la resolución con radios grandes.
- **`@common`**: funciones compartidas. **`@timed`**: depende del tiempo sin claves. **`@motion`**: solo altera la transformación (lógica en `motion.rs`).

`p` son píxeles locales con origen en el centro de la capa e Y hacia abajo. Los colores van
premultiplicados. Funciones disponibles (`smp`, `org`, `smp_edge`, `noise`, `fbm`, `rgb2hsv`…)
en `crates/render/src/prelude.wgsl`.

`cargo test -p vaiven-render` valida cada efecto en WGSL y su traducción a GLSL ES 3.00.
