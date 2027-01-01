// Composición de una capa: homografía inversa por fragmento, suavizado de
// bordes, desenfoque de movimiento (hasta 16 muestras) y modos de fusión.
struct L {
  h: array<vec4f, 48>, // 3 filas por muestra: composición → local
  rect: vec4f,         // rectángulo local de la textura
  a: vec4f,            // opacidad, muestras, modo, usa recorte
  o: vec4f,            // ancho, alto de la composición; densidad; aislar
}
@group(0) @binding(0) var<uniform> U: L;
@group(0) @binding(1) var tex: texture_2d<f32>;
@group(0) @binding(2) var back: texture_2d<f32>;
@group(0) @binding(3) var clip: texture_2d<f32>;
@group(0) @binding(4) var lin: sampler;

struct VOut { @builtin(position) pos: vec4f, @location(0) uv: vec2f }
@vertex
fn vs(@builtin(vertex_index) i: u32) -> VOut {
  var o: VOut;
  let q = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
  o.pos = vec4f(q.x * 2.0 - 1.0, 1.0 - q.y * 2.0, 0.0, 1.0);
  o.uv = q;
  return o;
}

fn inv(k: i32, p: vec2f) -> vec3f {
  let v = vec3f(p, 1.0);
  return vec3f(dot(U.h[k * 3].xyz, v), dot(U.h[k * 3 + 1].xyz, v), dot(U.h[k * 3 + 2].xyz, v));
}
fn take(k: i32, p: vec2f) -> vec4f {
  let q = inv(k, p);
  if (q.z <= 1e-7) { return vec4f(0.0); }
  let e = 1.0 / U.o.z;
  let qx = inv(k, p + vec2f(e, 0.0)); let qy = inv(k, p + vec2f(0.0, e));
  let l = q.xy / q.z;
  let g = abs(qx.xy / max(qx.z, 1e-7) - l) + abs(qy.xy / max(qy.z, 1e-7) - l);
  let c = l - U.rect.xy;
  let d = min(c, U.rect.zw - c) / max(g, vec2f(1e-6)) + 0.5;
  let cov = clamp(d.x, 0.0, 1.0) * clamp(d.y, 0.0, 1.0);
  if (cov <= 0.0) { return vec4f(0.0); }
  let t = c / U.rect.zw;
  let ht = 0.5 / vec2f(textureDimensions(tex));
  // Cuatro tomas: reduce el aliasing al minificar;
  // solo actúa cuando hay más texeles que píxeles.
  let k2 = clamp(g / U.rect.zw * vec2f(textureDimensions(tex)) - 1.0, vec2f(0.0), vec2f(1.0));
  if (k2.x + k2.y <= 0.0) { return textureSampleLevel(tex, lin, clamp(t, ht, 1.0 - ht), 0.0) * cov; }
  let w = g / U.rect.zw * 0.25 * k2;
  let s = textureSampleLevel(tex, lin, clamp(t + vec2f(w.x, w.y), ht, 1.0 - ht), 0.0)
        + textureSampleLevel(tex, lin, clamp(t + vec2f(-w.x, w.y), ht, 1.0 - ht), 0.0)
        + textureSampleLevel(tex, lin, clamp(t + vec2f(w.x, -w.y), ht, 1.0 - ht), 0.0)
        + textureSampleLevel(tex, lin, clamp(t + vec2f(-w.x, -w.y), ht, 1.0 - ht), 0.0);
  return s * 0.25 * cov;
}

fn lum(c: vec3f) -> f32 { return dot(c, vec3f(0.3, 0.59, 0.11)); }
fn fit_gamut(c: vec3f) -> vec3f {
  let l = lum(c);
  let lo = min(c.r, min(c.g, c.b)); let hi = max(c.r, max(c.g, c.b));
  var o = c;
  if (lo < 0.0) { o = l + (o - l) * l / max(l - lo, 1e-5); }
  if (hi > 1.0) { o = l + (o - l) * (1.0 - l) / max(hi - l, 1e-5); }
  return o;
}
fn set_lum(c: vec3f, l: f32) -> vec3f { return fit_gamut(c + (l - lum(c))); }
fn sat(c: vec3f) -> f32 { return max(c.r, max(c.g, c.b)) - min(c.r, min(c.g, c.b)); }
fn set_sat(c: vec3f, s: f32) -> vec3f {
  let lo = min(c.r, min(c.g, c.b));
  return (c - lo) * s / max(sat(c), 1e-5);
}
fn burn(b: f32, s: f32) -> f32 {
  if (b >= 1.0) { return 1.0; }
  if (s <= 0.0) { return 0.0; }
  return 1.0 - min(1.0, (1.0 - b) / s);
}
fn dodge(b: f32, s: f32) -> f32 {
  if (b <= 0.0) { return 0.0; }
  if (s >= 1.0) { return 1.0; }
  return min(1.0, b / (1.0 - s));
}
// b: fondo, s: capa; ambos sin premultiplicar.
fn chan(m: i32, b: f32, s: f32) -> f32 {
  switch (m) {
    case 1: { return min(b, s); }
    case 2: { return b * s; }
    case 3: { return burn(b, s); }
    case 4: { return b + s - 1.0; }
    case 5: { return max(b, s); }
    case 6: { return b + s - b * s; }
    case 7: { return dodge(b, s); }
    case 8: { return b + s; }
    case 9: { if (b < 0.5) { return 2.0 * b * s; } return 1.0 - 2.0 * (1.0 - b) * (1.0 - s); }
    case 10: {
      if (s <= 0.5) { return b - (1.0 - 2.0 * s) * b * (1.0 - b); }
      var d = sqrt(b);
      if (b <= 0.25) { d = ((16.0 * b - 12.0) * b + 4.0) * b; }
      return b + (2.0 * s - 1.0) * (d - b);
    }
    case 11: { if (s < 0.5) { return 2.0 * b * s; } return 1.0 - 2.0 * (1.0 - b) * (1.0 - s); }
    case 12: { if (s < 0.5) { return burn(b, 2.0 * s); } return dodge(b, 2.0 * s - 1.0); }
    case 13: { return b + 2.0 * s - 1.0; }
    case 14: { if (s < 0.5) { return min(b, 2.0 * s); } return max(b, 2.0 * s - 1.0); }
    case 15: { return step(1.0, b + s); }
    case 16: { return abs(b - s); }
    case 17: { return b + s - 2.0 * b * s; }
    case 18: { return b - s; }
    case 19: { return b / max(s, 1e-4); }
    default: { return s; }
  }
}

@fragment
fn fs(i: VOut) -> @location(0) vec4f {
  let p = i.uv * U.o.xy;
  let n = i32(U.a.y);
  var c = vec4f(0.0);
  for (var k = 0; k < 16; k = k + 1) {
    if (k >= n) { break; }
    c = c + take(k, p);
  }
  c = c * (U.a.x / f32(n));
  if (U.a.w > 0.5) { c = c * textureSampleLevel(clip, lin, i.uv, 0.0).a; }
  let m = i32(U.a.z + 0.5);
  if (U.o.w > 0.5) { return c; }
  let b = textureSampleLevel(back, lin, i.uv, 0.0);
  if (m == 24) { return b * c.a; }
  if (m == 25) { return b * (1.0 - c.a); }
  if (m == 26) { return b * clamp(lum(c.rgb), 0.0, 1.0); }
  if (m == 27) { return b * (1.0 - clamp(lum(c.rgb), 0.0, 1.0)); }
  let cb = b.rgb / max(b.a, 1e-4); let cs = c.rgb / max(c.a, 1e-4);
  var r = vec3f(0.0);
  if (m == 20) { r = set_lum(set_sat(cs, sat(cb)), lum(cb)); }
  else if (m == 21) { r = set_lum(set_sat(cb, sat(cs)), lum(cb)); }
  else if (m == 22) { r = set_lum(cs, lum(cb)); }
  else if (m == 23) { r = set_lum(cb, lum(cs)); }
  else { r = vec3f(chan(m, cb.r, cs.r), chan(m, cb.g, cs.g), chan(m, cb.b, cs.b)); }
  r = clamp(r, vec3f(0.0), vec3f(1.0));
  return vec4f(c.rgb * (1.0 - b.a) + b.rgb * (1.0 - c.a) + r * (c.a * b.a), c.a + b.a - c.a * b.a);
}
