# Corrección de color y luz

@effect col_basic "Brillo y contraste" color
@param bri float "Brillo" 0 -100 100
@param con float "Contraste" 20 -100 100
@param sat float "Saturación" 0 -100 100
@param gam float "Gamma" 1 0.1 4
@pass
fn fx(p: vec2f) -> vec4f {
  let c = smp(p); var o = unp(c);
  o = o + bri * 0.01;
  let k = select(1.0 + con * 0.01, 1.0 + con * 0.03, con > 0.0);
  o = (o - 0.5) * k + 0.5;
  o = mix(vec3f(luma(o)), o, 1.0 + sat * 0.01 * select(1.0, 2.0, sat > 0.0));
  o = pow(clamp(o, vec3f(0.0), vec3f(1.0)), vec3f(1.0 / max(gam, 0.05)));
  return pre(o, c.a);
}
@end

@effect col_expo "Exposición" color
@param ev float "Pasos (EV)" 0.7 -5 5
@param off float "Nivel negro" 0 -50 50
@pass
fn fx(p: vec2f) -> vec4f {
  let c = smp(p);
  // Trabaja en luz lineal aproximada y comprime las altas luces.
  var o = pow(unp(c), vec3f(2.2)) * exp2(ev) + off * 0.005;
  o = max(o, vec3f(0.0));
  let k = max(o - 0.8, vec3f(0.0));
  o = min(o, vec3f(0.8)) + 0.2 * (1.0 - exp(-k / 0.2));
  return pre(pow(o, vec3f(1.0 / 2.2)), c.a);
}
@end

@effect col_hsl "Tono y saturación" color
@param hue angle "Tono" 30
@param sat float "Saturación" 0 -100 200
@param val float "Luminosidad" 0 -100 100
@param tint bool "Colorear" 0
@pass
fn fx(p: vec2f) -> vec4f {
  let c = smp(p); var h = rgb2hsv(unp(c));
  if (tint > 0.5) { h = vec3f(fract(hue / 360.0), clamp(0.5 + sat * 0.005, 0.0, 1.0), luma(unp(c))); }
  else { h = vec3f(fract(h.x + hue / 360.0), clamp(h.y * (1.0 + sat * 0.01), 0.0, 1.0), h.z); }
  let o = hsv2rgb(h);
  let v = val * 0.01;
  return pre(select(o * (1.0 + v), o + (1.0 - o) * v, v > 0.0), c.a);
}
@end

@effect col_balance "Balance de color" color
@param sh color "Sombras" #7a80a0
@param md color "Medios" #808080
@param hi color "Luces" #a08a70
@param amt float "Intensidad" 100 0 200
@pass
fn fx(p: vec2f) -> vec4f {
  let c = smp(p); let o = unp(c); let l = luma(o);
  let a = pow(1.0 - l, 2.0); let b = l * l; let m = 1.0 - a - b;
  let d = (sh.rgb - 0.5) * a + (md.rgb - 0.5) * m + (hi.rgb - 0.5) * b;
  return pre(clamp(o + d * amt * 0.012, vec3f(0.0), vec3f(1.0)), c.a);
}
@end

@effect col_levels "Niveles" color
@param ib float "Negro de entrada" 10 0 254
@param iw float "Blanco de entrada" 235 1 255
@param gam float "Medios" 1 0.1 5
@param ob float "Negro de salida" 0 0 255
@param ow float "Blanco de salida" 255 0 255
@param ch enum "Canal" 0 RGB|Rojo|Verde|Azul
@pass
fn fx(p: vec2f) -> vec4f {
  let c = smp(p); let o = unp(c) * 255.0;
  let x = clamp((o - ib) / max(iw - ib, 1.0), vec3f(0.0), vec3f(1.0));
  let y = mix(vec3f(ob), vec3f(ow), pow(x, vec3f(1.0 / max(gam, 0.05))));
  var m = vec3f(1.0);
  if (ch > 2.5) { m = vec3f(0.0, 0.0, 1.0); } else if (ch > 1.5) { m = vec3f(0.0, 1.0, 0.0); } else if (ch > 0.5) { m = vec3f(1.0, 0.0, 0.0); }
  return pre(mix(o, y, m) / 255.0, c.a);
}
@end

@effect col_curves "Curvas" color
@param y0 float "Negros" 0 0 100
@param y1 float "Sombras" 18 0 100
@param y2 float "Medios" 50 0 100
@param y3 float "Luces" 82 0 100
@param y4 float "Blancos" 100 0 100
@param ch enum "Canal" 0 RGB|Rojo|Verde|Azul
@common
fn curve(x: f32) -> f32 {
  let u = clamp(x, 0.0, 1.0) * 4.0;
  var a = y0; var b = y0; var c = y1; var d = y2; var f = u;
  if (u >= 3.0) { a = y2; b = y3; c = y4; d = y4; f = u - 3.0; }
  else if (u >= 2.0) { a = y1; b = y2; c = y3; d = y4; f = u - 2.0; }
  else if (u >= 1.0) { a = y0; b = y1; c = y2; d = y3; f = u - 1.0; }
  let m0 = (c - a) * 0.5; let m1 = (d - b) * 0.5;
  let f2 = f * f; let f3 = f2 * f;
  return clamp(((2.0 * f3 - 3.0 * f2 + 1.0) * b + (f3 - 2.0 * f2 + f) * m0 + (3.0 * f2 - 2.0 * f3) * c + (f3 - f2) * m1) * 0.01, 0.0, 1.0);
}
@pass
fn fx(p: vec2f) -> vec4f {
  let c = smp(p); let o = unp(c);
  let y = vec3f(curve(o.r), curve(o.g), curve(o.b));
  var m = vec3f(1.0);
  if (ch > 2.5) { m = vec3f(0.0, 0.0, 1.0); } else if (ch > 1.5) { m = vec3f(0.0, 1.0, 0.0); } else if (ch > 0.5) { m = vec3f(1.0, 0.0, 0.0); }
  return pre(mix(o, y, m), c.a);
}
@end

@effect col_temp "Temperatura" color
@param temp float "Temperatura" 30 -100 100
@param tint float "Matiz" 0 -100 100
@param vib float "Intensidad de color" 0 -100 100
@pass
fn fx(p: vec2f) -> vec4f {
  let c = smp(p); let o = unp(c);
  let k = vec3f(1.0 + temp * 0.003, 1.0 - tint * 0.0025, 1.0 - temp * 0.003);
  var r = o * k;
  r = r * luma(o) / max(luma(r), 1e-4);
  let s = max(r.r, max(r.g, r.b)) - min(r.r, min(r.g, r.b));
  r = mix(vec3f(luma(r)), r, 1.0 + vib * 0.01 * (1.0 - s));
  return pre(clamp(r, vec3f(0.0), vec3f(1.0)), c.a);
}
@end

@effect col_light "Luces y sombras" color
@param hi float "Luces" -40 -100 100
@param sh float "Sombras" 40 -100 100
@param radius float "Radio local" 30 1 120
@pass
fn fx(p: vec2f) -> vec4f {
  let c = smp(p); var b = 0.0;
  for (var i = 0; i < 24; i = i + 1) {
    let a = f32(i) * 2.39996; let r = sqrt((f32(i) + 0.5) / 24.0) * radius;
    b = b + luma(smp_clamp(p + vec2f(cos(a), sin(a)) * r).rgb);
  }
  b = b / 24.0;
  let o = unp(c);
  let g = exp2(sh * 0.012 * pow(1.0 - b, 3.0) * 1.6 + hi * 0.012 * pow(b, 3.0));
  return pre(clamp(o * g, vec3f(0.0), vec3f(1.0)), c.a);
}
@end

@effect col_mono "Monocromo" color
@param amt float "Intensidad" 100 0 100
@param wr float "Peso rojo" 30 0 200
@param wg float "Peso verde" 59 0 200
@param wb float "Peso azul" 11 0 200
@param tint color "Teñir" #ffffff
@pass
fn fx(p: vec2f) -> vec4f {
  let c = smp(p); let o = unp(c);
  let l = dot(o, vec3f(wr, wg, wb)) * 0.01;
  return pre(clamp(mix(o, l * tint.rgb, amt * 0.01), vec3f(0.0), vec3f(1.0)), c.a);
}
@end

@effect col_invert "Invertir" color
@param amt float "Intensidad" 100 0 100
@param ch enum "Qué invertir" 0 RGB|Luminosidad|Tono
@pass
fn fx(p: vec2f) -> vec4f {
  let c = smp(p); let o = unp(c); var r = 1.0 - o;
  if (ch > 1.5) { let h = rgb2hsv(o); r = hsv2rgb(vec3f(fract(h.x + 0.5), h.y, h.z)); }
  else if (ch > 0.5) { let h = rgb2hsv(1.0 - o); r = hsv2rgb(vec3f(fract(h.x + 0.5), h.y, h.z)); }
  return pre(mix(o, r, amt * 0.01), c.a);
}
@end

@effect col_grad "Mapa de degradado" color
@param c0 color "Sombras" #1b0b3b
@param c1 color "Medios" #e0457b
@param c2 color "Luces" #ffe7a3
@param mid float "Punto medio" 50 1 99
@param amt float "Intensidad" 100 0 100
@pass
fn fx(p: vec2f) -> vec4f {
  let c = smp(p); let o = unp(c); let l = luma(o); let m = mid * 0.01;
  let g = select(mix(c0.rgb, c1.rgb, l / m), mix(c1.rgb, c2.rgb, (l - m) / (1.0 - m)), l > m);
  return pre(mix(o, g, amt * 0.01), c.a);
}
@end

@effect col_replace "Reemplazar color" color
@param c_from color "Color original" #3060ff
@param c_to color "Color nuevo" #ff5030
@param tol float "Tolerancia" 20 0 100
@param soft float "Suavidad" 15 1 100
@pass
fn fx(p: vec2f) -> vec4f {
  let c = smp(p); let o = unp(c);
  let h = rgb2hsv(o); let a = rgb2hsv(c_from.rgb); let b = rgb2hsv(c_to.rgb);
  let dh = abs(fract(h.x - a.x + 0.5) - 0.5) * 2.0;
  let d = dh * 1.6 * min(h.y, a.y) * 2.0 + abs(h.y - a.y) * 0.4 + abs(h.z - a.z) * 0.15;
  let k = 1.0 - smoothstep(tol * 0.01, (tol + soft) * 0.01, d);
  let n = hsv2rgb(vec3f(fract(h.x + b.x - a.x), clamp(h.y * b.y / max(a.y, 0.05), 0.0, 1.0), clamp(h.z * b.z / max(a.z, 0.05), 0.0, 1.0)));
  return pre(mix(o, n, k), c.a);
}
@end

@effect col_solo "Aislar color" color
@param keep color "Color a conservar" #ff3030
@param tol float "Tolerancia" 20 0 100
@param soft float "Suavidad" 15 1 100
@pass
fn fx(p: vec2f) -> vec4f {
  let c = smp(p); let o = unp(c);
  let d = abs(fract(rgb2hsv(o).x - rgb2hsv(keep.rgb).x + 0.5) - 0.5) * 2.0;
  let k = smoothstep(tol * 0.005, (tol + soft) * 0.005, d);
  return pre(mix(o, vec3f(luma(o)), k), c.a);
}
@end

@effect col_fill "Rellenar de color" color
@param col color "Color" #ff6a3d
@param amt float "Intensidad" 100 0 100
@param keepl bool "Conservar luz" 0
@pass
fn fx(p: vec2f) -> vec4f {
  let c = smp(p); let o = unp(c);
  let t = select(col.rgb, clamp(col.rgb * luma(o) / max(luma(col.rgb), 0.05), vec3f(0.0), vec3f(1.0)), keepl > 0.5);
  return pre(mix(o, t, amt * 0.01 * col.a), c.a);
}
@end

@effect col_film "Aspecto de película" color
@param look enum "Aspecto" 0 Cian y naranja|Desvaído|Noche|Dorado|Sepia|Alto contraste
@param amt float "Intensidad" 80 0 100
@pass
fn fx(p: vec2f) -> vec4f {
  let c = smp(p); let o = unp(c); let l = luma(o); var r = o;
  let s = o * o * (3.0 - 2.0 * o);
  if (look < 0.5) { r = mix(s, s * mix(vec3f(0.75, 1.03, 1.15), vec3f(1.18, 1.0, 0.78), smoothstep(0.2, 0.75, l)), 0.9); }
  else if (look < 1.5) { r = mix(vec3f(l), o, 0.65) * 0.82 + vec3f(0.10, 0.10, 0.13); }
  else if (look < 2.5) { r = mix(vec3f(l), o, 0.4) * vec3f(0.38, 0.52, 0.85); }
  else if (look < 3.5) { r = pow(o, vec3f(0.9, 1.0, 1.25)) * vec3f(1.1, 1.0, 0.8); }
  else if (look < 4.5) { r = l * vec3f(1.08, 0.88, 0.66) + vec3f(0.04, 0.02, 0.0); }
  else { r = mix(vec3f(luma(s)), s, 1.15); r = r * r * (3.0 - 2.0 * r); }
  return pre(clamp(mix(o, r, amt * 0.01), vec3f(0.0), vec3f(1.0)), c.a);
}
@end

@effect glow "Resplandor" color
@param radius float "Radio" 40 1 300
@param amt float "Intensidad" 120 0 500
@param thr float "Umbral de luz" 35 0 100
@param tint color "Color" #ffffff
@param flat_c bool "Usar color fijo" 0
@pad radius*1
@common
fn spread(p: vec2f, d: vec2f) -> vec4f {
  let n = clamp(i32(ceil(radius / px)), 1, 24);
  var c = vec4f(0.0); var w = 0.0;
  for (var i = -n; i <= n; i = i + 1) {
    let x = f32(i) / f32(n); let k = exp(-4.5 * x * x);
    c = c + k * smp(p + d * x * radius); w = w + k;
  }
  return c / w;
}
@pass auto:radius
fn fx(p: vec2f) -> vec4f {
  let c = smp(p); let l = luma(unp(c));
  let k = smoothstep(thr * 0.01 - 0.05, thr * 0.01 + 0.25, l + 0.001);
  return vec4f(mix(c.rgb, vec3f(c.a), flat_c), c.a) * k;
}
@pass auto:radius
fn fx(p: vec2f) -> vec4f { return spread(p, vec2f(1.0, 0.0)); }
@pass auto:radius
fn fx(p: vec2f) -> vec4f { return spread(p, vec2f(0.0, 1.0)); }
@pass
fn fx(p: vec2f) -> vec4f {
  let c = org(p); let g = clamp(smp(p) * amt * 0.01, vec4f(0.0), vec4f(1.0));
  let t = vec4f(g.rgb * tint.rgb, g.a) * tint.a;
  return vec4f(1.0 - (1.0 - c.rgb) * (1.0 - t.rgb), 1.0 - (1.0 - c.a) * (1.0 - t.a));
}
@end

@effect rays "Rayos de luz" color
@param center point "Origen" 0 -200
@param len float "Longitud" 60 0 100
@param amt float "Intensidad" 120 0 400
@param thr float "Umbral" 50 0 100
@param tint color "Color" #fff1cc
@pass
fn fx(p: vec2f) -> vec4f {
  let d = (center - p) * len * 0.01;
  var g = vec3f(0.0); let j = hash21(p / px);
  for (var i = 0; i < 56; i = i + 1) {
    let u = (f32(i) + j) / 56.0;
    let s = smp(p + d * u);
    g = g + s.rgb * smoothstep(thr * 0.01, thr * 0.01 + 0.2, luma(s.rgb)) * (1.0 - u);
  }
  let c = smp(p); let r = clamp(g * tint.rgb * amt * 0.0008 * tint.a, vec3f(0.0), vec3f(1.0));
  let o = 1.0 - (1.0 - c.rgb) * (1.0 - r);
  return vec4f(o, max(c.a, max(r.r, max(r.g, r.b))));
}
@end
