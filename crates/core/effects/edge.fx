# Sombras, contornos y volumen de borde

@effect shadow "Sombra" edge
@param col color "Color" #000000b0
@param ang angle "Dirección" 45
@param dist float "Distancia" 16 0 500
@param radius float "Desenfoque" 18 0 200
@param only bool "Solo sombra" 0
@pad dist*1+radius*1
@common
fn spread(p: vec2f, d: vec2f) -> f32 {
  let n = clamp(i32(ceil(radius / px)), 1, 24);
  var c = 0.0; var w = 0.0;
  for (var i = -n; i <= n; i = i + 1) {
    let x = f32(i) / f32(n); let k = exp(-4.0 * x * x);
    c = c + k * smp(p + d * x * radius).a; w = w + k;
  }
  return c / w;
}
@pass auto:radius
fn fx(p: vec2f) -> vec4f { return vec4f(0.0, 0.0, 0.0, spread(p - rot(vec2f(dist, 0.0), radians(ang)), vec2f(1.0, 0.0))); }
@pass auto:radius
fn fx(p: vec2f) -> vec4f { return vec4f(0.0, 0.0, 0.0, spread(p, vec2f(0.0, 1.0))); }
@pass
fn fx(p: vec2f) -> vec4f {
  let s = pre(col.rgb, smp(p).a * col.a);
  if (only > 0.5) { return s; }
  return over(org(p), s);
}
@end

@effect long_shadow "Sombra larga" edge
@param col color "Color" #10101480
@param ang angle "Dirección" 45
@param len float "Longitud" 160 0 800
@param fade float "Desvanecer" 60 0 100
@pad len*1
@pass
fn fx(p: vec2f) -> vec4f {
  let d = rot(vec2f(1.0, 0.0), radians(ang)) * len;
  var a = 0.0; let j = hash21(p / px);
  for (var i = 0; i < 64; i = i + 1) {
    let u = (f32(i) + j) / 64.0;
    a = max(a, smp(p - d * u).a * (1.0 - u * fade * 0.01));
  }
  return over(smp(p), pre(col.rgb, a * col.a));
}
@end

@effect inner_shadow "Sombra interior" edge
@param col color "Color" #000000a0
@param ang angle "Dirección" 45
@param dist float "Distancia" 10 0 200
@param radius float "Desenfoque" 16 0 120
@pass
fn fx(p: vec2f) -> vec4f {
  let c = smp(p); let o = p - rot(vec2f(dist, 0.0), radians(ang)); var a = 0.0;
  for (var i = 0; i < 48; i = i + 1) {
    a = a + smp(o + rot(vec2f(sqrt((f32(i) + 0.5) / 48.0) * radius, 0.0), f32(i) * 2.39996)).a;
  }
  let k = (1.0 - a / 48.0) * col.a;
  return vec4f(mix(c.rgb, col.rgb * c.a, k), c.a);
}
@end

@effect outline "Contorno" edge
@param col color "Color" #ffffff
@param w float "Grosor" 8 0 80
@param soft float "Suavidad" 0 0 60
@param pos enum "Posición" 0 Fuera|Dentro|Solo contorno
@pad w*1+soft*1
@pass
fn fx(p: vec2f) -> vec4f {
  let c = smp(p); let r = w + soft; var a = 0.0;
  let inside = pos > 0.5 && pos < 1.5;
  for (var i = 0; i < 64; i = i + 1) {
    let ring = f32(i / 32 + 1) * 0.5;
    let q = smp(p + rot(vec2f(w * ring, 0.0), f32(i) * TAU / 32.0 + ring)).a;
    a = max(a, select(q, 1.0 - q, inside));
  }
  if (soft > 0.05) {
    var s = 0.0;
    for (var i = 0; i < 40; i = i + 1) {
      let q = smp(p + rot(vec2f(r * sqrt((f32(i) + 0.5) / 40.0), 0.0), f32(i) * 2.39996)).a;
      s = s + select(q, 1.0 - q, inside);
    }
    a = mix(a, smoothstep(0.0, 0.5, s / 40.0), clamp(soft / r, 0.0, 1.0));
  }
  a = a * col.a;
  if (inside) { return vec4f(mix(c.rgb, col.rgb * c.a, a), c.a); }
  if (pos > 1.5) { return pre(col.rgb, a * (1.0 - c.a)); }
  return over(c, pre(col.rgb, a));
}
@end

@effect neon "Contorno de neón" edge
@param col color "Color" #ff4fd8
@param w float "Grosor" 3 0.5 30
@param radius float "Halo" 40 1 200
@param amt float "Intensidad" 150 0 400
@param keep bool "Conservar relleno" 0
@pad radius*1+w*1
@pass
fn fx(p: vec2f) -> vec4f {
  var lo = 1.0; var hi = 0.0;
  for (var i = 0; i < 16; i = i + 1) {
    let a = smp(p + rot(vec2f(w * 0.5, 0.0), f32(i) * TAU / 16.0)).a;
    lo = min(lo, a); hi = max(hi, a);
  }
  return vec4f(0.0, 0.0, 0.0, hi - lo);
}
@pass auto:radius
fn fx(p: vec2f) -> vec4f {
  let n = clamp(i32(ceil(radius / px)), 1, 24); var c = 0.0; var k = 0.0;
  for (var i = -n; i <= n; i = i + 1) { let x = f32(i) / f32(n); let g = exp(-3.0 * abs(x)); c = c + g * smp(p + vec2f(x * radius, 0.0)).a; k = k + g; }
  return vec4f(0.0, 0.0, 0.0, c / k);
}
@pass auto:radius
fn fx(p: vec2f) -> vec4f {
  let n = clamp(i32(ceil(radius / px)), 1, 24); var c = 0.0; var k = 0.0;
  for (var i = -n; i <= n; i = i + 1) { let x = f32(i) / f32(n); let g = exp(-3.0 * abs(x)); c = c + g * smp(p + vec2f(0.0, x * radius)).a; k = k + g; }
  return vec4f(0.0, 0.0, 0.0, c / k);
}
@pass
fn fx(p: vec2f) -> vec4f {
  var lo = 1.0; var hi = 0.0;
  for (var i = 0; i < 16; i = i + 1) {
    let a = org(p + rot(vec2f(w * 0.5, 0.0), f32(i) * TAU / 16.0)).a;
    lo = min(lo, a); hi = max(hi, a);
  }
  let line = hi - lo; let g = clamp(pow(smp(p).a * 2.2, 0.8) * amt * 0.01, 0.0, 1.0);
  let t = over(pre(mix(col.rgb, vec3f(1.0), 0.75), line * col.a), pre(col.rgb, g * col.a));
  if (keep > 0.5) { return over(t, org(p)); }
  return t;
}
@end

@effect bevel "Bisel" edge
@param w float "Ancho" 10 1 60
@param ang angle "Luz" -135
@param amt float "Intensidad" 70 0 200
@param hi color "Brillo" #ffffff
@param lo color "Sombra" #000000
@pass
fn fx(p: vec2f) -> vec4f {
  let c = smp(p); var g = vec2f(0.0);
  for (var i = 0; i < 32; i = i + 1) {
    let v = rot(vec2f(1.0, 0.0), f32(i) * 2.39996); let r = w * sqrt((f32(i) + 0.5) / 32.0);
    g = g + v * smp(p + v * r).a;
  }
  let k = clamp(dot(g / 16.0, -rot(vec2f(1.0, 0.0), radians(ang))) * amt * 0.025, -1.0, 1.0);
  let o = select(mix(unp(c), lo.rgb, -k * lo.a), mix(unp(c), hi.rgb, k * hi.a), k > 0.0);
  return pre(o, c.a);
}
@end
