// Contrato común de los efectos de Vaivén.
// Coordenadas: píxeles locales de la capa, origen en su centro, Y hacia abajo.
// Los colores de textura están premultiplicados por alfa.

struct Uni {
  src: vec4f,   // rectángulo de la entrada: x, y, ancho, alto
  orig: vec4f,  // rectángulo de la entrada original del efecto
  dst: vec4f,   // rectángulo de la salida
  size: vec4f,  // ancho, alto del contenido; tiempo (s); densidad (px por unidad)
  misc: vec4f,  // duración de capa (s), semilla, progreso 0..1, sin uso
  p: array<vec4f, 10>,
}
@group(0) @binding(0) var<uniform> U: Uni;
@group(0) @binding(1) var tex_src: texture_2d<f32>;
@group(0) @binding(2) var tex_orig: texture_2d<f32>;
@group(0) @binding(3) var lin: sampler;

const PI: f32 = 3.14159265359;
const TAU: f32 = 6.28318530718;

var<private> size: vec2f;  // tamaño del contenido
var<private> hs: vec2f;    // mitad del tamaño
var<private> time: f32;    // segundos desde el inicio de la capa
var<private> dur: f32;     // duración de la capa en segundos
var<private> seed: f32;
var<private> px: f32;      // tamaño de un píxel de salida en unidades locales

// Muestra la pasada anterior; transparente fuera de su rectángulo.
fn smp(p: vec2f) -> vec4f {
  let t = (p - U.src.xy) / U.src.zw;
  let a = step(0.0, t.x) * step(t.x, 1.0) * step(0.0, t.y) * step(t.y, 1.0);
  return textureSampleLevel(tex_src, lin, t, 0.0) * a;
}
// Muestra la entrada original del efecto.
fn org(p: vec2f) -> vec4f {
  let t = (p - U.orig.xy) / U.orig.zw;
  let a = step(0.0, t.x) * step(t.x, 1.0) * step(0.0, t.y) * step(t.y, 1.0);
  return textureSampleLevel(tex_orig, lin, t, 0.0) * a;
}
// Variantes de borde sobre el rectángulo del contenido.
fn smp_clamp(p: vec2f) -> vec4f { return smp(clamp(p, -hs + 0.5, hs - 0.5)); }
fn smp_tile(p: vec2f) -> vec4f {
  let q = p + hs;
  return smp_clamp(q - floor(q / size) * size - hs);
}
fn smp_mirror(p: vec2f) -> vec4f {
  let q = (p + hs) / size;
  let f = abs(q - 2.0 * floor(q * 0.5 + 0.5));
  return smp_clamp(f * size - hs);
}
// modo: 0 transparente, 1 repetir borde, 2 mosaico, 3 espejo
fn smp_edge(p: vec2f, mode: f32) -> vec4f {
  if (mode < 0.5) { return smp(p); }
  if (mode < 1.5) { return smp_clamp(p); }
  if (mode < 2.5) { return smp_tile(p); }
  return smp_mirror(p);
}

fn unp(c: vec4f) -> vec3f { return c.rgb / max(c.a, 1e-4); }
fn pre(rgb: vec3f, a: f32) -> vec4f { return vec4f(rgb * a, a); }
fn over(top: vec4f, bottom: vec4f) -> vec4f { return top + bottom * (1.0 - top.a); }
fn luma(c: vec3f) -> f32 { return dot(c, vec3f(0.2126, 0.7152, 0.0722)); }
fn rot(v: vec2f, a: f32) -> vec2f {
  let s = sin(a); let c = cos(a);
  return vec2f(c * v.x - s * v.y, s * v.x + c * v.y);
}
fn hash21(p: vec2f) -> f32 {
  var q = fract(vec3f(p.x, p.y, p.x) * vec3f(0.1031, 0.1030, 0.0973));
  q = q + dot(q, q.yzx + 33.33);
  return fract((q.x + q.y) * q.z);
}
fn hash22(p: vec2f) -> vec2f { return vec2f(hash21(p), hash21(p + vec2f(37.17, 91.73))); }
// Ruido de valor suave en 0..1.
fn noise(p: vec2f) -> f32 {
  let i = floor(p); let f = fract(p);
  let u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
  return mix(mix(hash21(i), hash21(i + vec2f(1.0, 0.0)), u.x),
             mix(hash21(i + vec2f(0.0, 1.0)), hash21(i + vec2f(1.0, 1.0)), u.x), u.y);
}
// Ruido de valor con evolución temporal continua.
fn noise3(p: vec2f, z: f32) -> f32 {
  let k = floor(z); let f = fract(z);
  let o = vec2f(17.3, 9.1);
  return mix(noise(p + o * k), noise(p + o * (k + 1.0)), f * f * (3.0 - 2.0 * f));
}
fn fbm(p: vec2f, z: f32) -> f32 {
  var v = 0.0; var a = 0.5; var q = p;
  for (var i = 0; i < 5; i = i + 1) {
    v = v + a * noise3(q, z);
    q = rot(q, 0.6) * 2.03 + vec2f(5.2, 1.3);
    a = a * 0.5;
  }
  return v / 0.96875;
}
fn rgb2hsv(c: vec3f) -> vec3f {
  let mx = max(c.r, max(c.g, c.b)); let mn = min(c.r, min(c.g, c.b));
  let d = mx - mn;
  var h = 0.0;
  if (d > 1e-5) {
    if (mx == c.r) { h = (c.g - c.b) / d; }
    else if (mx == c.g) { h = (c.b - c.r) / d + 2.0; }
    else { h = (c.r - c.g) / d + 4.0; }
    h = fract(h / 6.0);
  }
  return vec3f(h, d / max(mx, 1e-5), mx);
}
fn hsv2rgb(c: vec3f) -> vec3f {
  let k = abs(fract(vec3f(c.x) + vec3f(1.0, 2.0 / 3.0, 1.0 / 3.0)) * 6.0 - 3.0);
  return c.z * mix(vec3f(1.0), clamp(k - 1.0, vec3f(0.0), vec3f(1.0)), c.y);
}

struct VOut { @builtin(position) pos: vec4f, @location(0) uv: vec2f }
@vertex
fn vs(@builtin(vertex_index) i: u32) -> VOut {
  var o: VOut;
  let q = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
  o.pos = vec4f(q.x * 2.0 - 1.0, 1.0 - q.y * 2.0, 0.0, 1.0);
  o.uv = q;
  return o;
}
fn setup() {
  size = U.size.xy; hs = size * 0.5;
  time = U.size.z; px = 1.0 / U.size.w;
  dur = U.misc.x; seed = U.misc.y;
}
