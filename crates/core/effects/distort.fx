# Distorsión: desplazan la posición de muestreo de la capa.
# `edg(p, q, m)` muestrea en q con borde suavizado; si m > 0 rellena según el modo
# de borde y recorta el resultado al rectángulo del contenido.

@effect waves "Ondas" distort
@param amp float "Amplitud" 22 0 300
@param wlen float "Longitud de onda" 180 4 2000
@param ang angle "Dirección" 0
@param phase angle "Fase" 0
@param speed float "Velocidad" 0.5 -10 10
@param form enum "Forma" 0 Seno|Triángulo|Cuadrada|Sierra
@param brd enum "Bordes" 0 Transparente|Extender|Mosaico|Espejo
@pad amp*1
@timed
@common
fn edg(p: vec2f, q: vec2f, m: f32) -> vec4f {
  let inn = m > 0.5;
  let r = select(U.src, vec4f(-hs, size), inn); let v = select(q, p, inn);
  let d = min(v - r.xy, r.xy + r.zw - v) / px + 0.5;
  let k = clamp(min(d.x, d.y), 0.0, 1.0);
  if (k <= 0.0) { return vec4f(0.0); }
  if (inn) { return smp_edge(q, m) * k; }
  return smp(clamp(q, r.xy + 0.25 * px, r.xy + r.zw - 0.25 * px)) * k;
}
fn wav(x: f32) -> f32 {
  if (form < 0.5) { return sin(TAU * x); }
  if (form < 1.5) { return 1.0 - 4.0 * abs(fract(x + 0.25) - 0.5); }
  if (form < 2.5) { return clamp(sin(TAU * x) * 8.0, -1.0, 1.0); }
  return fract(x) * 2.0 - 1.0;
}
@pass
fn fx(p: vec2f) -> vec4f {
  let d = rot(vec2f(1.0, 0.0), radians(ang));
  let w = wav(dot(p, d) / max(wlen, 1.0) + phase / 360.0 - speed * time);
  return edg(p, p + vec2f(-d.y, d.x) * amp * w, brd);
}
@end

@effect ripple "Ondulación radial" distort
@param amp float "Amplitud" 16 0 200
@param wlen float "Longitud de onda" 90 4 1000
@param center point "Centro" 0 0
@param phase angle "Fase" 0
@param speed float "Velocidad" 0.5 -10 10
@param fall float "Atenuación" 25 0 100
@param brd enum "Bordes" 0 Transparente|Extender|Mosaico|Espejo
@pad amp*1
@timed
@common
fn edg(p: vec2f, q: vec2f, m: f32) -> vec4f {
  let inn = m > 0.5;
  let r = select(U.src, vec4f(-hs, size), inn); let v = select(q, p, inn);
  let d = min(v - r.xy, r.xy + r.zw - v) / px + 0.5;
  let k = clamp(min(d.x, d.y), 0.0, 1.0);
  if (k <= 0.0) { return vec4f(0.0); }
  if (inn) { return smp_edge(q, m) * k; }
  return smp(clamp(q, r.xy + 0.25 * px, r.xy + r.zw - 0.25 * px)) * k;
}
@pass
fn fx(p: vec2f) -> vec4f {
  let v = p - center; let r = length(v); let l = max(wlen, 1.0);
  let w = sin(TAU * (r / l - speed * time) - radians(phase));
  let k = exp(-fall * 0.04 * r / max(min(hs.x, hs.y), 1.0)) * smoothstep(0.0, l * 0.5, r);
  return edg(p, p + v / max(r, 1e-3) * amp * w * k, brd);
}
@end

@effect shock "Onda expansiva" distort
@param prog float "Progreso" 50 0 100
@param amp float "Fuerza" 50 -300 300
@param wid float "Anchura" 120 5 1000
@param center point "Centro" 0 0
@param glow float "Brillo del frente" 25 0 100
@param brd enum "Bordes" 1 Transparente|Extender|Mosaico|Espejo
@pad amp*1
@common
fn edg(p: vec2f, q: vec2f, m: f32) -> vec4f {
  let inn = m > 0.5;
  let r = select(U.src, vec4f(-hs, size), inn); let v = select(q, p, inn);
  let d = min(v - r.xy, r.xy + r.zw - v) / px + 0.5;
  let k = clamp(min(d.x, d.y), 0.0, 1.0);
  if (k <= 0.0) { return vec4f(0.0); }
  if (inn) { return smp_edge(q, m) * k; }
  return smp(clamp(q, r.xy + 0.25 * px, r.xy + r.zw - 0.25 * px)) * k;
}
@pass
fn fx(p: vec2f) -> vec4f {
  let v = p - center; let r = length(v);
  let w = max(wid, 1.0);
  let far = length(hs + abs(center)) + w;
  // El frente recorre la capa entera y se debilita al alejarse.
  let x = (r - (prog * 0.01 * (far + w) - w)) / w;
  let k = exp(-x * x * 5.0) * (1.0 - 0.5 * clamp(r / far, 0.0, 1.0));
  let c = edg(p, p - v / max(r, 1e-3) * amp * k * (1.0 - exp(-r / w * 3.0)), brd);
  let hot = exp(-x * x * 40.0) * glow * 0.01;
  return vec4f(c.rgb + (vec3f(c.a) - c.rgb) * hot, c.a);
}
@end

@effect twirl "Remolino" distort
@param ang angle "Giro" 140
@param radius float "Radio (%)" 100 1 300
@param center point "Centro" 0 0
@param brd enum "Bordes" 0 Transparente|Extender|Mosaico|Espejo
@common
fn edg(p: vec2f, q: vec2f, m: f32) -> vec4f {
  let inn = m > 0.5;
  let r = select(U.src, vec4f(-hs, size), inn); let v = select(q, p, inn);
  let d = min(v - r.xy, r.xy + r.zw - v) / px + 0.5;
  let k = clamp(min(d.x, d.y), 0.0, 1.0);
  if (k <= 0.0) { return vec4f(0.0); }
  if (inn) { return smp_edge(q, m) * k; }
  return smp(clamp(q, r.xy + 0.25 * px, r.xy + r.zw - 0.25 * px)) * k;
}
@pass
fn fx(p: vec2f) -> vec4f {
  let v = p - center;
  let t = clamp(1.0 - length(v) / max(radius * 0.01 * min(hs.x, hs.y), 1.0), 0.0, 1.0);
  return edg(p, center + rot(v, -radians(ang) * t * t * (3.0 - 2.0 * t)), brd);
}
@end

@effect bulge "Abombar o pellizcar" distort
@param amt float "Intensidad" 60 -100 100
@param radius float "Radio (%)" 95 1 300
@param center point "Centro" 0 0
@param brd enum "Bordes" 0 Transparente|Extender|Mosaico|Espejo
@common
fn edg(p: vec2f, q: vec2f, m: f32) -> vec4f {
  let inn = m > 0.5;
  let r = select(U.src, vec4f(-hs, size), inn); let v = select(q, p, inn);
  let d = min(v - r.xy, r.xy + r.zw - v) / px + 0.5;
  let k = clamp(min(d.x, d.y), 0.0, 1.0);
  if (k <= 0.0) { return vec4f(0.0); }
  if (inn) { return smp_edge(q, m) * k; }
  return smp(clamp(q, r.xy + 0.25 * px, r.xy + r.zw - 0.25 * px)) * k;
}
@pass
fn fx(p: vec2f) -> vec4f {
  let v = p - center;
  let x = min(length(v) / max(radius * 0.01 * min(hs.x, hs.y), 1.0), 1.0);
  // (1-x²)² anula la deformación y su pendiente en el límite del radio.
  let w = (1.0 - x * x) * (1.0 - x * x);
  let k = select(1.2, 0.85, amt > 0.0) * amt * 0.01;
  return edg(p, center + v * (1.0 - k * w), brd);
}
@end

@effect fisheye "Ojo de pez" distort
@param amt float "Curvatura" 55 -100 100
@param zoom float "Zoom (%)" 110 10 400
@param center point "Centro" 0 0
@param brd enum "Bordes" 0 Transparente|Extender|Mosaico|Espejo
@common
fn edg(p: vec2f, q: vec2f, m: f32) -> vec4f {
  let inn = m > 0.5;
  let r = select(U.src, vec4f(-hs, size), inn); let v = select(q, p, inn);
  let d = min(v - r.xy, r.xy + r.zw - v) / px + 0.5;
  let k = clamp(min(d.x, d.y), 0.0, 1.0);
  if (k <= 0.0) { return vec4f(0.0); }
  if (inn) { return smp_edge(q, m) * k; }
  return smp(clamp(q, r.xy + 0.25 * px, r.xy + r.zw - 0.25 * px)) * k;
}
@pass
fn fx(p: vec2f) -> vec4f {
  let v = (p - center) / max(zoom * 0.01, 0.01);
  let r2 = dot(v, v) / max(dot(hs, hs), 1.0);
  let k = amt * 0.01 * select(0.32, 1.0, amt > 0.0);
  return edg(p, center + v * max(1.0 + k * r2, 0.05), brd);
}
@end

@effect lens_glass "Lente de cristal" distort
@param radius float "Radio (%)" 60 1 200
@param mag float "Aumento" 55 -100 100
@param center point "Centro" 0 0
@param disp float "Dispersión" 30 0 100
@param rim float "Brillo del borde" 50 0 100
@common
fn edg(p: vec2f, q: vec2f, m: f32) -> vec4f {
  let inn = m > 0.5;
  let r = select(U.src, vec4f(-hs, size), inn); let v = select(q, p, inn);
  let d = min(v - r.xy, r.xy + r.zw - v) / px + 0.5;
  let k = clamp(min(d.x, d.y), 0.0, 1.0);
  if (k <= 0.0) { return vec4f(0.0); }
  if (inn) { return smp_edge(q, m) * k; }
  return smp(clamp(q, r.xy + 0.25 * px, r.xy + r.zw - 0.25 * px)) * k;
}
@pass
fn fx(p: vec2f) -> vec4f {
  let base = smp(p);
  let r0 = max(radius * 0.01 * min(hs.x, hs.y), 1.0);
  let v = p - center; let r = length(v);
  let cov = clamp((r0 - r) / px + 0.5, 0.0, 1.0);
  if (cov <= 0.0) { return base; }
  let x = min(r / r0, 1.0);
  let z = sqrt(max(1.0 - x * x, 0.0));
  let k = 1.0 - mag * 0.0085 * z;
  let s = disp * 0.0012 * x * x;
  let a = smp(center + v * (k - s)); let b = smp(center + v * k); let c = smp(center + v * (k + s));
  var g = vec4f(a.r, b.g, c.b, max(a.a, max(b.a, c.a)));
  // Normal de la esfera: reflejo superior y oscurecimiento en el canto.
  let n = vec3f(v / r0, -z);
  let hi = pow(max(dot(n, normalize(vec3f(-0.5, -0.7, -0.55))), 0.0), 24.0) * 0.8 + pow(x, 14.0) * 0.45;
  let dark = 1.0 - 0.35 * pow(x, 5.0) * rim * 0.01;
  g = vec4f(g.rgb * dark, g.a);
  g = g + vec4f(vec3f(g.a) - g.rgb, 0.0) * clamp(hi * rim * 0.01, 0.0, 1.0);
  return mix(base, g, cov);
}
@end

@effect glass_reeded "Cristal estriado" distort
@param wid float "Ancho de estría" 44 3 400
@param amt float "Refracción" 52 -300 300
@param ang angle "Ángulo" 0
@param shade float "Relieve" 30 0 100
@param brd enum "Bordes" 1 Transparente|Extender|Mosaico|Espejo
@pad amt*0.5
@common
fn edg(p: vec2f, q: vec2f, m: f32) -> vec4f {
  let inn = m > 0.5;
  let r = select(U.src, vec4f(-hs, size), inn); let v = select(q, p, inn);
  let d = min(v - r.xy, r.xy + r.zw - v) / px + 0.5;
  let k = clamp(min(d.x, d.y), 0.0, 1.0);
  if (k <= 0.0) { return vec4f(0.0); }
  if (inn) { return smp_edge(q, m) * k; }
  return smp(clamp(q, r.xy + 0.25 * px, r.xy + r.zw - 0.25 * px)) * k;
}
@pass
fn fx(p: vec2f) -> vec4f {
  let n = rot(vec2f(1.0, 0.0), radians(ang));
  let w = max(wid, 1.0);
  let u = fract(dot(p, n) / w) - 0.5;
  let c = edg(p, p + n * u * amt, brd);
  let l = -u * 2.0; let s = shade * 0.01;
  let dark = 1.0 - s * 0.5 * (1.0 - l) * 0.5 - s * 0.4 * smoothstep(0.38, 0.5, abs(u));
  let hi = s * 0.45 * smoothstep(0.35, 0.0, abs(u + 0.28));
  return vec4f(mix(c.rgb * dark, vec3f(c.a), hi), c.a);
}
@end

@effect turbulence "Desplazamiento turbulento" distort
@param amt float "Intensidad" 45 0 400
@param scl float "Tamaño" 140 5 1500
@param det float "Complejidad" 2.5 1 5
@param evo float "Evolución" 0 -100 100
@param speed float "Velocidad" 0.3 -10 10
@param shift point "Desplazar ruido" 0 0
@param dirs enum "Dirección" 0 Ambas|Horizontal|Vertical
@param brd enum "Bordes" 0 Transparente|Extender|Mosaico|Espejo
@pad amt*1
@timed
@common
fn edg(p: vec2f, q: vec2f, m: f32) -> vec4f {
  let inn = m > 0.5;
  let r = select(U.src, vec4f(-hs, size), inn); let v = select(q, p, inn);
  let d = min(v - r.xy, r.xy + r.zw - v) / px + 0.5;
  let k = clamp(min(d.x, d.y), 0.0, 1.0);
  if (k <= 0.0) { return vec4f(0.0); }
  if (inn) { return smp_edge(q, m) * k; }
  return smp(clamp(q, r.xy + 0.25 * px, r.xy + r.zw - 0.25 * px)) * k;
}
fn turb(p: vec2f, z: f32) -> f32 {
  var v = 0.0; var a = 1.0; var w = 0.0; var q = p;
  for (var i = 0; i < 5; i = i + 1) {
    let k = a * clamp(det - f32(i), 0.0, 1.0);
    if (k <= 0.0) { break; }
    v = v + k * (noise3(q, z * (1.0 + 0.4 * f32(i))) - 0.5); w = w + k;
    q = rot(q, 0.8) * 2.0 + vec2f(3.7, 8.1);
    a = a * 0.5;
  }
  return clamp(v / max(w, 1e-3) * 2.6, -1.0, 1.0);
}
@pass
fn fx(p: vec2f) -> vec4f {
  let q = (p - shift) / max(scl, 1.0) + fract(seed * 0.618034) * 71.0;
  let z = evo + time * speed;
  var d = vec2f(0.0);
  if (dirs < 1.5) { d.x = turb(q, z); }
  if (dirs < 0.5 || dirs > 1.5) { d.y = turb(q + vec2f(41.3, 17.9), z + 5.5); }
  return edg(p, p + d * amt, brd);
}
@end

@effect heat "Calor" distort
@param amt float "Intensidad" 14 0 120
@param scl float "Tamaño" 46 4 400
@param speed float "Velocidad" 1 0 10
@param grad float "Concentrar abajo" 40 0 100
@param brd enum "Bordes" 0 Transparente|Extender|Mosaico|Espejo
@pad amt*1
@timed
@common
fn edg(p: vec2f, q: vec2f, m: f32) -> vec4f {
  let inn = m > 0.5;
  let r = select(U.src, vec4f(-hs, size), inn); let v = select(q, p, inn);
  let d = min(v - r.xy, r.xy + r.zw - v) / px + 0.5;
  let k = clamp(min(d.x, d.y), 0.0, 1.0);
  if (k <= 0.0) { return vec4f(0.0); }
  if (inn) { return smp_edge(q, m) * k; }
  return smp(clamp(q, r.xy + 0.25 * px, r.xy + r.zw - 0.25 * px)) * k;
}
@pass
fn fx(p: vec2f) -> vec4f {
  let s = max(scl, 1.0);
  // Columnas de aire que ascienden, más estrechas que altas.
  let q = vec2f(p.x / s, p.y / (s * 2.2) + time * speed * 0.9);
  let z = time * speed * 0.6;
  let a = noise3(q, z) * 0.65 + noise3(q * 2.3 + 7.7, z * 1.7) * 0.35 - 0.5;
  let b = noise3(q * 1.3 + 31.1, z + 3.0) - 0.5;
  let y = clamp((p.y + hs.y) / max(size.y, 1.0), 0.0, 1.0);
  let k = amt * mix(1.0, y * y, grad * 0.01) * 2.0;
  return edg(p, p + vec2f(a, b * 0.45) * k, brd);
}
@end

@effect water "Agua" distort
@param amt float "Refracción" 14 0 150
@param scl float "Tamaño de ola" 150 10 1500
@param speed float "Velocidad" 0.5 -5 5
@param shine float "Reflejos" 35 0 100
@param tint color "Tinte" #3aa8d820
@param brd enum "Bordes" 1 Transparente|Extender|Mosaico|Espejo
@pad amt*1
@timed
@common
fn edg(p: vec2f, q: vec2f, m: f32) -> vec4f {
  let inn = m > 0.5;
  let r = select(U.src, vec4f(-hs, size), inn); let v = select(q, p, inn);
  let d = min(v - r.xy, r.xy + r.zw - v) / px + 0.5;
  let k = clamp(min(d.x, d.y), 0.0, 1.0);
  if (k <= 0.0) { return vec4f(0.0); }
  if (inn) { return smp_edge(q, m) * k; }
  return smp(clamp(q, r.xy + 0.25 * px, r.xy + r.zw - 0.25 * px)) * k;
}
@pass
fn fx(p: vec2f) -> vec4f {
  // Suma de ondas planas; `g` es la pendiente analítica de la superficie.
  var g = vec2f(0.0); var w = 0.55;
  let q = p + (vec2f(noise(p / max(scl, 1.0) + 3.1), noise(p / max(scl, 1.0) + 19.7)) - 0.5) * scl * 0.6;
  for (var i = 0; i < 6; i = i + 1) {
    let f = f32(i);
    let d = rot(vec2f(1.0, 0.0), f * 2.39996 + 0.5);
    let k = TAU / max(scl, 1.0) * (1.0 + 0.42 * f);
    g = g + d * cos(dot(q, d) * k + time * speed * TAU * (0.7 + 0.19 * f) + f * 1.9) * w;
    w = w * 0.78;
  }
  let c = edg(p, p + g * amt * 0.5, brd);
  let n = normalize(vec3f(g * 0.55, 1.0));
  let hi = pow(max(dot(n, normalize(vec3f(-0.45, -0.6, 1.0))), 0.0), 60.0) * shine * 0.012;
  let col = mix(c.rgb, tint.rgb * c.a, tint.a);
  return vec4f(mix(col, vec3f(c.a), clamp(hi, 0.0, 1.0)), c.a);
}
@end

@effect mirror "Espejo" distort
@param ang angle "Ángulo" 0
@param center point "Centro" 0 0
@param side bool "Invertir lado" 0
@pad center*2
@common
fn edg(p: vec2f, q: vec2f, m: f32) -> vec4f {
  let inn = m > 0.5;
  let r = select(U.src, vec4f(-hs, size), inn); let v = select(q, p, inn);
  let d = min(v - r.xy, r.xy + r.zw - v) / px + 0.5;
  let k = clamp(min(d.x, d.y), 0.0, 1.0);
  if (k <= 0.0) { return vec4f(0.0); }
  if (inn) { return smp_edge(q, m) * k; }
  return smp(clamp(q, r.xy + 0.25 * px, r.xy + r.zw - 0.25 * px)) * k;
}
@pass
fn fx(p: vec2f) -> vec4f {
  let n = rot(vec2f(1.0, 0.0), radians(ang)) * select(1.0, -1.0, side > 0.5);
  let d = dot(p - center, n);
  return edg(p, p - 2.0 * n * max(d, 0.0), 0.0);
}
@end

@effect kaleido "Caleidoscopio" distort
@param seg float "Segmentos" 6 1 32
@param turn angle "Giro" 0
@param sturn angle "Giro de la imagen" 20
@param zoom float "Zoom (%)" 100 10 500
@param center point "Centro" 0 0
@param shift point "Desplazar imagen" 0 0
@param brd enum "Bordes" 3 Transparente|Extender|Mosaico|Espejo
@common
fn edg(p: vec2f, q: vec2f, m: f32) -> vec4f {
  let inn = m > 0.5;
  let r = select(U.src, vec4f(-hs, size), inn); let v = select(q, p, inn);
  let d = min(v - r.xy, r.xy + r.zw - v) / px + 0.5;
  let k = clamp(min(d.x, d.y), 0.0, 1.0);
  if (k <= 0.0) { return vec4f(0.0); }
  if (inn) { return smp_edge(q, m) * k; }
  return smp(clamp(q, r.xy + 0.25 * px, r.xy + r.zw - 0.25 * px)) * k;
}
@pass
fn fx(p: vec2f) -> vec4f {
  let v = p - center;
  let st = TAU / max(floor(seg + 0.5), 1.0);
  let a = atan2(v.y, v.x + select(0.0, 1e-5, abs(v.x) < 1e-5)) - radians(turn);
  // Cada sector se pliega sobre su bisectriz.
  let f = abs(a - st * floor(a / st + 0.5));
  let q = vec2f(cos(f), sin(f)) * length(v) / max(zoom * 0.01, 0.01);
  return edg(p, center + shift + rot(q, radians(sturn)), brd);
}
@end

@effect polar "Coordenadas polares" distort
@param amt float "Transformación" 100 0 100
@param kind enum "Conversión" 0 Rectangular a polar|Polar a rectangular
@param turn angle "Giro" 0
@param inv bool "Invertir radio" 0
@common
fn edg(p: vec2f, q: vec2f, m: f32) -> vec4f {
  let inn = m > 0.5;
  let r = select(U.src, vec4f(-hs, size), inn); let v = select(q, p, inn);
  let d = min(v - r.xy, r.xy + r.zw - v) / px + 0.5;
  let k = clamp(min(d.x, d.y), 0.0, 1.0);
  if (k <= 0.0) { return vec4f(0.0); }
  if (inn) { return smp_edge(q, m) * k; }
  return smp(clamp(q, r.xy + 0.25 * px, r.xy + r.zw - 0.25 * px)) * k;
}
@pass
fn fx(p: vec2f) -> vec4f {
  let r0 = max(min(hs.x, hs.y), 1.0);
  var q = p;
  if (kind < 0.5) {
    let a = atan2(p.x, -p.y + select(0.0, 1e-5, abs(p.y) < 1e-5)) / TAU - turn / 360.0;
    var r = length(p) / r0;
    if (inv > 0.5) { r = 1.0 - r; }
    q = vec2f((a - floor(a + 0.5)) * size.x, r * size.y - hs.y);
  } else {
    let a = (p.x / max(size.x, 1.0) + turn / 360.0) * TAU;
    var r = clamp((p.y + hs.y) / max(size.y, 1.0), 0.0, 1.0);
    if (inv > 0.5) { r = 1.0 - r; }
    q = vec2f(sin(a), -cos(a)) * r * r0;
  }
  return edg(p, mix(p, q, amt * 0.01), 0.0);
}
@end

@effect stretch "Estirar píxeles" distort
@param len float "Longitud" 160 0 1500
@param ang angle "Ángulo" 0
@param center point "Centro" 0 0
@param side enum "Lado" 0 Ambos|Delante|Detrás
@pad len*1
@common
fn edg(p: vec2f, q: vec2f, m: f32) -> vec4f {
  let inn = m > 0.5;
  let r = select(U.src, vec4f(-hs, size), inn); let v = select(q, p, inn);
  let d = min(v - r.xy, r.xy + r.zw - v) / px + 0.5;
  let k = clamp(min(d.x, d.y), 0.0, 1.0);
  if (k <= 0.0) { return vec4f(0.0); }
  if (inn) { return smp_edge(q, m) * k; }
  return smp(clamp(q, r.xy + 0.25 * px, r.xy + r.zw - 0.25 * px)) * k;
}
@pass
fn fx(p: vec2f) -> vec4f {
  let n = rot(vec2f(1.0, 0.0), radians(ang));
  let d = dot(p - center, n);
  // Tramo [a, b] en el que se repite la línea que pasa por el centro.
  var a = -len * 0.5;
  if (side > 1.5) { a = -len; } else if (side > 0.5) { a = 0.0; }
  let b = a + len;
  let s = d - clamp(d, a, b);
  return edg(p, p + n * (s - d), 0.0);
}
@end

@effect corners "Esquinas libres" distort
@param c1 point "Mover sup. izquierda" 70 40
@param c2 point "Mover sup. derecha" -30 -20
@param c3 point "Mover inf. derecha" -60 -50
@param c4 point "Mover inf. izquierda" 20 20
@pad c1*1 + c2*1 + c3*1 + c4*1
@common
fn edg(p: vec2f, q: vec2f, m: f32) -> vec4f {
  let inn = m > 0.5;
  let r = select(U.src, vec4f(-hs, size), inn); let v = select(q, p, inn);
  let d = min(v - r.xy, r.xy + r.zw - v) / px + 0.5;
  let k = clamp(min(d.x, d.y), 0.0, 1.0);
  if (k <= 0.0) { return vec4f(0.0); }
  if (inn) { return smp_edge(q, m) * k; }
  return smp(clamp(q, r.xy + 0.25 * px, r.xy + r.zw - 0.25 * px)) * k;
}
fn crs(a: vec2f, b: vec2f) -> f32 { return a.x * b.y - a.y * b.x; }
@pass
fn fx(p: vec2f) -> vec4f {
  let a = -hs + c1; let b = vec2f(hs.x, -hs.y) + c2; let c = hs + c3; let d = vec2f(-hs.x, hs.y) + c4;
  // Homografía cuadrado unidad → cuadrilátero, resuelta a la inversa para p.
  let s = a - b + c - d; let e = b - c; let f = d - c;
  let den = crs(e, f);
  if (abs(den) < 1e-3) { return vec4f(0.0); }
  let g = crs(s, f) / den; let h = crs(e, s) / den;
  let m = (b - a) + g * (b - p); let n = (d - a) + h * (d - p); let o = p - a;
  let dt = crs(m, n);
  if (abs(dt) < 1e-3) { return vec4f(0.0); }
  let uv = vec2f(crs(o, n), crs(m, o)) / dt;
  if (g * uv.x + h * uv.y + 1.0 <= 0.0) { return vec4f(0.0); }
  return edg(p, uv * size - hs, 0.0);
}
@end

@effect envelope "Envolvente" distort
@param top float "Curva superior" 60 -500 500
@param bot float "Curva inferior" -60 -500 500
@param lef float "Curva izquierda" 0 -500 500
@param rig float "Curva derecha" 0 -500 500
@pad top*1 + bot*1 + lef*1 + rig*1
@common
fn edg(p: vec2f, q: vec2f, m: f32) -> vec4f {
  let inn = m > 0.5;
  let r = select(U.src, vec4f(-hs, size), inn); let v = select(q, p, inn);
  let d = min(v - r.xy, r.xy + r.zw - v) / px + 0.5;
  let k = clamp(min(d.x, d.y), 0.0, 1.0);
  if (k <= 0.0) { return vec4f(0.0); }
  if (inn) { return smp_edge(q, m) * k; }
  return smp(clamp(q, r.xy + 0.25 * px, r.xy + r.zw - 0.25 * px)) * k;
}
@pass
fn fx(p: vec2f) -> vec4f {
  // Cada lado se comba en parábola; positivo = hacia fuera.
  let u = p / max(hs, vec2f(1.0));
  let k = max(vec2f(1.0) - u * u, vec2f(0.0));
  let y0 = -hs.y - top * k.x; let y1 = hs.y + bot * k.x;
  let x0 = -hs.x - lef * k.y; let x1 = hs.x + rig * k.y;
  if (y1 - y0 < 1.0 || x1 - x0 < 1.0) { return vec4f(0.0); }
  let q = vec2f((p.x - x0) / (x1 - x0), (p.y - y0) / (y1 - y0)) * size - hs;
  return edg(p, q, 0.0);
}
@end

@effect bend "Curvar" distort
@param amt float "Curvatura" 30 -100 100
@param ang angle "Ángulo" 0
@pad amt*8
@common
fn edg(p: vec2f, q: vec2f, m: f32) -> vec4f {
  let inn = m > 0.5;
  let r = select(U.src, vec4f(-hs, size), inn); let v = select(q, p, inn);
  let d = min(v - r.xy, r.xy + r.zw - v) / px + 0.5;
  let k = clamp(min(d.x, d.y), 0.0, 1.0);
  if (k <= 0.0) { return vec4f(0.0); }
  if (inn) { return smp_edge(q, m) * k; }
  return smp(clamp(q, r.xy + 0.25 * px, r.xy + r.zw - 0.25 * px)) * k;
}
@pass
fn fx(p: vec2f) -> vec4f {
  if (abs(amt) < 0.1) { return smp(p); }
  let d = rot(vec2f(1.0, 0.0), radians(ang));
  let len = max(abs(d.x) * size.x + abs(d.y) * size.y, 1.0);
  // El eje se enrolla sobre un arco; al 100 % cierra la circunferencia.
  let r = len / (abs(amt) * 0.01 * TAU); let s = sign(amt);
  let l = rot(p, -radians(ang));
  let v = l - vec2f(0.0, r * s);
  let y = -v.y * s;
  let a = atan2(v.x, y + select(0.0, 1e-4, abs(y) < 1e-4));
  return edg(p, rot(vec2f(a * r, s * (r - length(v))), radians(ang)), 0.0);
}
@end

@effect blocks "Deformar bloques" distort
@param cell float "Tamaño de bloque" 90 6 600
@param amt float "Desplazamiento" 36 0 400
@param turn angle "Giro máximo" 12
@param prob float "Bloques afectados (%)" 70 0 100
@param evo float "Evolución" 0 -100 100
@param speed float "Velocidad" 0.5 -10 10
@param brd enum "Bordes" 1 Transparente|Extender|Mosaico|Espejo
@timed
@common
fn edg(p: vec2f, q: vec2f, m: f32) -> vec4f {
  let inn = m > 0.5;
  let r = select(U.src, vec4f(-hs, size), inn); let v = select(q, p, inn);
  let d = min(v - r.xy, r.xy + r.zw - v) / px + 0.5;
  let k = clamp(min(d.x, d.y), 0.0, 1.0);
  if (k <= 0.0) { return vec4f(0.0); }
  if (inn) { return smp_edge(q, m) * k; }
  return smp(clamp(q, r.xy + 0.25 * px, r.xy + r.zw - 0.25 * px)) * k;
}
@pass
fn fx(p: vec2f) -> vec4f {
  let c = max(cell, 1.0);
  let id = floor((p + hs) / c); let m = (id + 0.5) * c - hs;
  let z = evo + time * speed; let k = floor(z); let f = smoothstep(0.0, 1.0, fract(z));
  let o = id + fract(seed * 0.618034) * 83.0;
  let a = vec3f(hash22(o + k * 7.13), hash21(o + k * 3.77 + 50.0));
  let b = vec3f(hash22(o + (k + 1.0) * 7.13), hash21(o + (k + 1.0) * 3.77 + 50.0));
  let r = (mix(a, b, f) - 0.5) * 2.0 * step(hash21(o + 11.3), prob * 0.01);
  return edg(p, m + rot(p - m, radians(turn) * r.z) + r.xy * amt, brd);
}
@end

@effect slices "Cizalla por franjas" distort
@param wid float "Ancho de franja" 44 2 600
@param amt float "Desplazamiento" 70 -1000 1000
@param ang angle "Ángulo" 0
@param rnd float "Aleatoriedad" 50 0 100
@param brd enum "Bordes" 0 Transparente|Extender|Mosaico|Espejo
@pad amt*1
@common
fn edg(p: vec2f, q: vec2f, m: f32) -> vec4f {
  let inn = m > 0.5;
  let r = select(U.src, vec4f(-hs, size), inn); let v = select(q, p, inn);
  let d = min(v - r.xy, r.xy + r.zw - v) / px + 0.5;
  let k = clamp(min(d.x, d.y), 0.0, 1.0);
  if (k <= 0.0) { return vec4f(0.0); }
  if (inn) { return smp_edge(q, m) * k; }
  return smp(clamp(q, r.xy + 0.25 * px, r.xy + r.zw - 0.25 * px)) * k;
}
@pass
fn fx(p: vec2f) -> vec4f {
  let d = rot(vec2f(1.0, 0.0), radians(ang));
  let i = floor(dot(p, vec2f(-d.y, d.x)) / max(wid, 1.0));
  let alt = select(-1.0, 1.0, fract(i * 0.5) > 0.25);
  let h = hash21(vec2f(i, fract(seed * 0.618034) * 59.0)) * 2.0 - 1.0;
  return edg(p, p - d * amt * mix(alt, h, rnd * 0.01), brd);
}
@end

@effect offset_wrap "Desplazar en bucle" distort
@param shift point "Desplazamiento" 160 90
@param zoom float "Escala (%)" 100 5 500
@param kind enum "Repetición" 0 Mosaico|Espejo
@common
fn edg(p: vec2f, q: vec2f, m: f32) -> vec4f {
  let inn = m > 0.5;
  let r = select(U.src, vec4f(-hs, size), inn); let v = select(q, p, inn);
  let d = min(v - r.xy, r.xy + r.zw - v) / px + 0.5;
  let k = clamp(min(d.x, d.y), 0.0, 1.0);
  if (k <= 0.0) { return vec4f(0.0); }
  if (inn) { return smp_edge(q, m) * k; }
  return smp(clamp(q, r.xy + 0.25 * px, r.xy + r.zw - 0.25 * px)) * k;
}
@pass
fn fx(p: vec2f) -> vec4f {
  return edg(p, (p - shift) / max(zoom * 0.01, 0.01), 2.0 + kind);
}
@end

@effect scatter "Dispersar píxeles" distort
@param amt float "Dispersión" 20 0 300
@param grain float "Tamaño de grano" 2 1 60
@param dirs enum "Dirección" 0 Ambas|Horizontal|Vertical
@param live bool "Animar" 0
@pad amt*1
@timed
@pass
fn fx(p: vec2f) -> vec4f {
  let g = max(grain, 1.0);
  let k = select(0.0, floor(time * 24.0), live > 0.5);
  let i = floor(p / g) + fract(seed * 0.618034) * 47.0 + fract(k * 0.7548) * 211.0;
  let a = hash21(i) * TAU; let r = sqrt(hash21(i + vec2f(63.7, 12.9))) * amt;
  var d = vec2f(cos(a), sin(a)) * r;
  if (dirs > 1.5) { d.x = 0.0; } else if (dirs > 0.5) { d.y = 0.0; }
  return smp(p + d);
}
@end
