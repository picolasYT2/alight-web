# Programas internos que comparten el contrato de los efectos.

@effect _media "Medio en figura" gen
@param frame color "x, y, zoom, giro" #00000000
@param fit color "ancho, alto, máscara, muestras" #00000000
@param turn float "Rotación del archivo" 0
@pass
fn fx(p: vec2f) -> vec4f {
  let q = rot(p - frame.xy, -radians(frame.w)) / max(abs(frame.z), 1e-4) * sign(frame.z + 1e-9);
  let n = i32(fit.w);
  var c = vec4f(0.0);
  let st = px / f32(n) / max(abs(frame.z), 1e-4);
  for (var y = 0; y < 4; y = y + 1) {
    if (y >= n) { break; }
    for (var x = 0; x < 4; x = x + 1) {
      if (x >= n) { break; }
      let o = (vec2f(f32(x), f32(y)) + 0.5) * st - px * 0.5 / max(abs(frame.z), 1e-4);
      var t = (q + o) / fit.xy + 0.5;
      let k = step(0.0, t.x) * step(t.x, 1.0) * step(0.0, t.y) * step(t.y, 1.0);
      if (turn > 269.0) { t = vec2f(1.0 - t.y, t.x); }
      else if (turn > 179.0) { t = 1.0 - t; }
      else if (turn > 89.0) { t = vec2f(t.y, 1.0 - t.x); }
      c = c + textureSampleLevel(tex_src, lin, t, 0.0) * k;
    }
  }
  c = c / f32(n * n);
  if (fit.z > 0.5) { c = c * org(p).a; }
  return c;
}
@end

@effect _backdrop "Fondo en figura" gen
@param r0 color "fila 0" #00000000
@param r1 color "fila 1" #00000000
@param r2 color "fila 2" #00000000
@param mask float "máscara" 0
@pass
fn fx(p: vec2f) -> vec4f {
  let v = vec3f(p, 1.0);
  let w = dot(r2.xyz, v);
  if (w <= 1e-6) { return vec4f(0.0); }
  let t = vec2f(dot(r0.xyz, v), dot(r1.xyz, v)) / w;
  let k = step(0.0, t.x) * step(t.x, 1.0) * step(0.0, t.y) * step(t.y, 1.0);
  var c = textureSampleLevel(tex_src, lin, t, 0.0) * k;
  if (mask > 0.5) { c = c * org(p).a; }
  return c;
}
@end

@effect _over "Superponer original" gen
@pass
fn fx(p: vec2f) -> vec4f { return over(org(p), smp(p)); }
@end
