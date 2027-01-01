# Generadores: dibujan dentro de la silueta de la capa

@effect gen_noise "Ruido fractal" gen
@timed
@param c0 color "Color A" #101020
@param c1 color "Color B" #e8e4ff
@param sc float "Escala" 160 2 2000
@param speed float "Evolución" 0.4 0 10
@param flow point "Flujo por segundo" 0 0
@param con float "Contraste" 60 0 300
@param amt float "Mezcla" 100 0 100
@pass
fn fx(p: vec2f) -> vec4f {
  let c = smp(p);
  let n = clamp((fbm((p - flow * time) / max(sc, 1.0) + seed, time * speed) - 0.5) * (1.0 + con * 0.03) + 0.5, 0.0, 1.0);
  let g = mix(c0, c1, n);
  return pre(mix(unp(c), g.rgb, amt * 0.01 * g.a), c.a);
}
@end

@effect gen_plasma "Degradado vivo" gen
@timed
@param c0 color "Color 1" #ff5f6d
@param c1 color "Color 2" #ffc371
@param c2 color "Color 3" #5b5bea
@param c3 color "Color 4" #16c7c1
@param speed float "Velocidad" 0.5 0 10
@param sc float "Escala" 100 10 400
@param amt float "Mezcla" 100 0 100
@pass
fn fx(p: vec2f) -> vec4f {
  let c = smp(p); let q = p / max(size.x, size.y) * 200.0 / sc; let t = time * speed;
  // Cuatro focos en órbita; cada píxel promedia por cercanía.
  let w0 = exp(-3.0 * distance(q, 0.6 * vec2f(sin(t * 0.7), cos(t * 0.9))));
  let w1 = exp(-3.0 * distance(q, 0.7 * vec2f(cos(t * 0.5 + 1.0), sin(t * 0.8 + 2.0))));
  let w2 = exp(-3.0 * distance(q, 0.7 * vec2f(sin(t * 0.6 + 4.0), cos(t * 0.4 + 1.5))));
  let w3 = exp(-3.0 * distance(q, 0.6 * vec2f(cos(t * 0.9 + 3.0), sin(t * 0.6 + 5.0))));
  let g = (c0.rgb * w0 + c1.rgb * w1 + c2.rgb * w2 + c3.rgb * w3) / max(w0 + w1 + w2 + w3, 1e-4);
  return pre(mix(unp(c), g, amt * 0.01), c.a);
}
@end

@effect gen_grid "Cuadrícula" gen
@param col color "Color" #ffffff
@param gap float "Separación" 60 4 1000
@param w float "Grosor" 2 0.2 100
@param ang angle "Giro" 0
@param off point "Desplazamiento" 0 0
@param kind enum "Tipo" 0 Líneas|Puntos|Cruces
@pass
fn fx(p: vec2f) -> vec4f {
  let c = smp(p); let q = rot(p - off, -radians(ang));
  let f = abs(q - gap * floor(q / gap + 0.5)); let e = px * 0.75;
  var d = min(f.x, f.y) - w * 0.5;
  if (kind > 1.5) { d = max(d, max(f.x, f.y) - gap * 0.15); } else if (kind > 0.5) { d = length(f) - w; }
  let k = (1.0 - smoothstep(-e, e, d)) * col.a * c.a;
  return over(pre(col.rgb, k), c);
}
@end

@effect gen_check "Ajedrez" gen
@param c0 color "Color A" #202028
@param c1 color "Color B" #f2f0ff
@param gap float "Tamaño" 60 2 1000
@param ang angle "Giro" 0
@param off point "Desplazamiento" 0 0
@pass
fn fx(p: vec2f) -> vec4f {
  let c = smp(p); let q = rot(p - off, -radians(ang)) / gap;
  let d = abs(fract(q * 0.5) * 2.0 - 1.0) - 0.5; let e = px / gap;
  let s = clamp(d / e * 0.5, vec2f(-0.5), vec2f(0.5));
  let k = 0.5 - 2.0 * s.x * s.y; let g = mix(c0, c1, k);
  return over(pre(g.rgb, g.a * c.a), c);
}
@end

@effect gen_stripes "Franjas" gen
@param col color "Color" #ffffff
@param gap float "Separación" 40 2 1000
@param duty float "Ancho %" 50 1 99
@param ang angle "Giro" 45
@param off float "Desplazamiento" 0 -5000 5000
@param soft float "Suavidad" 0 0 100
@pass
fn fx(p: vec2f) -> vec4f {
  let c = smp(p); let x = (rot(p, -radians(ang)).x - off) / gap;
  let f = abs(fract(x) - 0.5) * 2.0; let e = px / gap * 2.0 + soft * 0.01;
  let k = 1.0 - smoothstep(duty * 0.01 - e * 0.5, duty * 0.01 + e * 0.5, f);
  return over(pre(col.rgb, k * col.a * c.a), c);
}
@end

@effect gen_burst "Destello radial" gen
@timed
@param col color "Color" #ffe08a
@param n float "Rayos" 16 2 100
@param duty float "Ancho %" 50 1 99
@param spin float "Giro (°/s)" 15 -720 720
@param center point "Centro" 0 0
@param fade float "Desvanecer" 0 0 100
@pass
fn fx(p: vec2f) -> vec4f {
  let c = smp(p); let v = p - center;
  let a = (atan2(v.y, v.x) + radians(spin) * time) / TAU * floor(n + 0.5);
  let f = abs(fract(a) - 0.5) * 2.0; let e = px * n / max(length(v), 1.0);
  let k = (1.0 - smoothstep(duty * 0.01 - e, duty * 0.01 + e, f)) * (1.0 - fade * 0.01 * clamp(length(v) / length(hs), 0.0, 1.0));
  return over(pre(col.rgb, k * col.a * c.a), c);
}
@end

@effect gen_particles "Partículas" gen
@timed
@param col color "Color" #ffffff
@param gap float "Separación" 90 10 600
@param r float "Tamaño" 5 0.3 120
@param vel point "Velocidad" 0 90
@param sway float "Vaivén" 30 0 400
@param twk float "Titileo" 50 0 100
@param soft float "Suavidad" 50 0 100
@pass
fn fx(p: vec2f) -> vec4f {
  let c = smp(p); var k = 0.0;
  for (var l = 0; l < 3; l = l + 1) {
    // Tres planos con paralaje.
    let z = 1.0 - f32(l) * 0.28; let g = gap * z;
    let q = (p - vel * time * z) / g + f32(l) * 17.3; let b = floor(q);
    for (var i = 0; i < 9; i = i + 1) {
      let id = b + vec2f(f32(i % 3) - 1.0, f32(i / 3) - 1.0); let h = hash22(id + seed * 0.37);
      let o = id + h + vec2f(sin(time * (0.6 + h.y) + h.x * TAU) * sway / g * 0.4, 0.0);
      let s = r * z * (0.4 + 0.9 * h.y); let d = distance(q, o) * g;
      let t = 1.0 - twk * 0.01 * (0.5 + 0.5 * sin(time * (2.0 + 5.0 * h.x) + h.y * TAU));
      let e = max(s * soft * 0.01, px);
      k = max(k, (1.0 - smoothstep(s - e, s + e * 0.5, d)) * t * z);
    }
  }
  return over(pre(col.rgb, k * col.a * c.a), c);
}
@end

@effect gen_flare "Destello de lente" gen
@param pos point "Posición" -150 -100
@param col color "Color" #ffd9a0
@param sc float "Tamaño" 100 5 600
@param amt float "Intensidad" 100 0 300
@param ghosts float "Reflejos" 60 0 200
@pass
fn fx(p: vec2f) -> vec4f {
  let c = smp(p); let u = sc * 1.2; let v = p - pos; let d = length(v) / u;
  var g = col.rgb * (exp(-d * 3.5) * 1.2 + 0.05 / (d * d + 0.04) * 0.25);
  let a = atan2(v.y, v.x);
  g = g + col.rgb * pow(abs(cos(a * 3.0 + 0.4)), 40.0) * exp(-d * 1.6) * 0.5;
  g = g + col.rgb * exp(-abs(v.y) / u * 30.0) * exp(-abs(v.x) / u * 0.9) * 0.55;
  for (var i = 1; i < 6; i = i + 1) {
    let k = f32(i); let q = pos * (1.0 - k * 0.48); let r = u * (0.12 + 0.16 * hash21(vec2f(k, 3.0)));
    let e = length(p - q) / r;
    g = g + hsv2rgb(vec3f(fract(k * 0.21), 0.5, 1.0)) * (smoothstep(1.0, 0.85, e) * (0.25 + 0.5 * e)) * ghosts * 0.0022;
  }
  g = clamp(g * amt * 0.01 * col.a, vec3f(0.0), vec3f(1.0));
  return vec4f(1.0 - (1.0 - c.rgb) * (1.0 - g), max(c.a, max(g.r, max(g.g, g.b))));
}
@end

@effect gen_gradient "Degradado" gen
@param c0 color "Color inicial" #ff6a3dff
@param c1 color "Color final" #6a3dffff
@param p0 point "Inicio" 0 -150
@param p1 point "Fin" 0 150
@param kind enum "Tipo" 0 Lineal|Radial
@param amt float "Mezcla" 100 0 100
@pass
fn fx(p: vec2f) -> vec4f {
  let c = smp(p); let d = p1 - p0;
  var k = dot(p - p0, d) / max(dot(d, d), 1e-3);
  if (kind > 0.5) { k = length(p - p0) / max(length(d), 1e-3); }
  let g = mix(c0, c1, clamp(k, 0.0, 1.0)); let n = (hash21(p / px) - 0.5) / 255.0;
  return pre(clamp(mix(unp(c), g.rgb + n, amt * 0.01 * g.a), vec3f(0.0), vec3f(1.0)), c.a);
}
@end
