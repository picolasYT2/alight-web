# 3D por capa: cada píxel lanza un rayo desde una cámara situada en z < 0 y se
# corta con la figura. Se promedian cuatro subpíxeles para suavizar los cantos.

@effect flip3d "Voltear 3D" three
@param ry angle "Giro horizontal" 35
@param rx angle "Giro vertical" 12
@param rz angle "Giro en el plano" 0
@param persp float "Perspectiva" 50 0 100
@param zoom float "Escala (%)" 90 5 300
@param pivot point "Eje de giro" 0 0
@param shade float "Sombreado" 40 0 100
@param kind enum "Reverso" 0 Reflejado|Legible|Color liso|Oculto
@param back color "Color del reverso" #2b3044ff
@pad size*0.35 + persp*1 + pivot*1
@common
// Lleva un vector del espacio de la cámara al de la figura.
fn irot(v: vec3f) -> vec3f {
  let a = rot(v.yz, -radians(rx)); let b = rot(vec2f(v.x, a.y), -radians(ry));
  return vec3f(rot(vec2f(b.x, a.x), -radians(rz)), b.y);
}
fn hit(p: vec2f) -> vec4f {
  let f = max(size.x, size.y) * mix(8.0, 0.95, persp * 0.01);
  let o = irot(vec3f(0.0, 0.0, -f)); let d = irot(vec3f(p - pivot, f));
  if (abs(d.z) < 1e-4) { return vec4f(0.0); }
  let t = -o.z / d.z;
  if (t <= 0.0) { return vec4f(0.0); }
  var q = (o.xy + d.xy * t) / max(zoom * 0.01, 0.01) + pivot;
  let rear = d.z < 0.0;
  if (rear && kind > 2.5) { return vec4f(0.0); }
  if (rear && kind > 0.5) { q.x = 2.0 * pivot.x - q.x; }
  var s = smp(q);
  if (rear && kind > 1.5) { s = pre(back.rgb, back.a) * s.a; }
  // Luz frontal algo elevada: la cara pierde brillo al ponerse de perfil.
  let l = abs(d.z) / length(d);
  return vec4f(s.rgb * mix(1.0, 0.25 + 0.75 * l, shade * 0.01), s.a);
}
@pass
fn fx(p: vec2f) -> vec4f {
  let a = vec2f(0.125, 0.375) * px; let b = vec2f(-a.y, a.x);
  return (hit(p + a) + hit(p - a) + hit(p + b) + hit(p - b)) * 0.25;
}
@end

@effect cube3d "Cubo giratorio" three
@param ry angle "Giro horizontal" 35
@param rx angle "Giro vertical" 24
@param rz angle "Giro en el plano" 0
@param zoom float "Tamaño (%)" 58 5 200
@param depth float "Profundidad (%)" 100 1 300
@param persp float "Perspectiva" 50 0 100
@param shade float "Sombreado" 60 0 100
@param inner bool "Ver interior" 1
@pad size*0.4 + persp*1
@common
// Lleva un vector del espacio de la cámara al de la figura.
fn irot(v: vec3f) -> vec3f {
  let a = rot(v.yz, -radians(rx)); let b = rot(vec2f(v.x, a.y), -radians(ry));
  return vec3f(rot(vec2f(b.x, a.x), -radians(rz)), b.y);
}
fn face(q: vec3f, h: vec3f, sg: f32) -> vec4f {
  let u = q / h; let a = abs(u);
  var uv = vec2f(u.x * -sign(u.z), u.y); var n = vec3f(0.0, 0.0, sign(u.z));
  if (a.x >= a.y && a.x >= a.z) { uv = vec2f(u.z * sign(u.x), u.y); n = vec3f(sign(u.x), 0.0, 0.0); }
  else if (a.y >= a.z) { uv = vec2f(u.x, u.z * sign(u.y)); n = vec3f(0.0, sign(u.y), 0.0); }
  let s = smp(uv * (hs - 0.25));
  let l = max(dot(n * sg, irot(normalize(vec3f(-0.45, -0.65, -0.9)))), 0.0);
  return vec4f(s.rgb * mix(1.0, min(0.3 + 0.78 * l, 1.0), shade * 0.01), s.a);
}
fn hit(p: vec2f) -> vec4f {
  let h = max(vec3f(hs, hs.x * depth * 0.01) * zoom * 0.01, vec3f(0.5));
  let f = length(h) * mix(9.0, 1.7, persp * 0.01);
  let o = irot(vec3f(0.0, 0.0, -f)); var d = irot(vec3f(p, f));
  d = select(d, vec3f(1e-4), abs(d) < vec3f(1e-4));
  let a = (-h - o) / d; let b = (h - o) / d;
  let lo = min(a, b); let hi = max(a, b);
  let n = max(lo.x, max(lo.y, lo.z)); let m = min(hi.x, min(hi.y, hi.z));
  if (n > m || m <= 0.0) { return vec4f(0.0); }
  let c = face(o + d * n, h, 1.0);
  if (inner < 0.5 || c.a > 0.995) { return c; }
  let e = face(o + d * m, h, -1.0);
  return over(c, vec4f(e.rgb * (1.0 - 0.35 * shade * 0.01), e.a));
}
@pass
fn fx(p: vec2f) -> vec4f {
  let a = vec2f(0.125, 0.375) * px; let b = vec2f(-a.y, a.x);
  return (hit(p + a) + hit(p - a) + hit(p + b) + hit(p - b)) * 0.25;
}
@end

@effect cylinder3d "Cilindro" three
@param ry angle "Giro" 20
@param rx angle "Inclinación" -18
@param rz angle "Giro en el plano" 0
@param rad float "Radio (%)" 66 5 300
@param reps float "Repeticiones" 2 1 12
@param persp float "Perspectiva" 50 0 100
@param shade float "Sombreado" 55 0 100
@param inner bool "Ver interior" 1
@pad size*0.2 + rad*1
@common
// Lleva un vector del espacio de la cámara al de la figura.
fn irot(v: vec3f) -> vec3f {
  let a = rot(v.yz, -radians(rx)); let b = rot(vec2f(v.x, a.y), -radians(ry));
  return vec3f(rot(vec2f(b.x, a.x), -radians(rz)), b.y);
}
fn wall(q: vec3f, r: f32, h: f32, sg: f32) -> vec4f {
  if (abs(q.y) > h) { return vec4f(0.0); }
  let u = atan2(q.x, -q.z + select(0.0, 1e-4, abs(q.z) < 1e-4)) / TAU * max(floor(reps + 0.5), 1.0);
  let s = smp(vec2f((u - floor(u + 0.5)) * size.x, q.y / h * hs.y));
  let n = vec3f(q.x / r, 0.0, q.z / r) * sg;
  // La luz no gira con el cilindro.
  let g = irot(normalize(vec3f(-0.5, -0.4, -0.9)));
  let l = max(dot(n, g), 0.0);
  let hi = pow(l, 22.0) * 0.22 * step(0.0, sg);
  let c = s.rgb * mix(1.0, min(0.22 + 0.85 * l, 1.0), shade * 0.01);
  return vec4f(mix(c, vec3f(s.a), hi * shade * 0.01), s.a);
}
fn hit(p: vec2f) -> vec4f {
  let r = max(rad * 0.01 * hs.x, 1.0);
  // Alto proporcional al arco que ocupa cada repetición.
  let h = max(hs.y * TAU * r / (max(floor(reps + 0.5), 1.0) * max(size.x, 1.0)), 0.5);
  let f = length(vec2f(r, h)) * mix(9.0, 1.7, persp * 0.01);
  let o = irot(vec3f(0.0, 0.0, -f)); let d = irot(vec3f(p, f));
  let a = dot(d.xz, d.xz); if (a < 1e-4) { return vec4f(0.0); }
  let b = dot(o.xz, d.xz); let k = b * b - a * (dot(o.xz, o.xz) - r * r);
  if (k <= 0.0) { return vec4f(0.0); }
  let e = sqrt(k);
  let c = wall(o + d * ((-b - e) / a), r, h, 1.0);
  if (inner < 0.5 || c.a > 0.995) { return c; }
  let g = wall(o + d * ((-b + e) / a), r, h, -1.0);
  return over(c, vec4f(g.rgb * (1.0 - 0.35 * shade * 0.01), g.a));
}
@pass
fn fx(p: vec2f) -> vec4f {
  let a = vec2f(0.125, 0.375) * px; let b = vec2f(-a.y, a.x);
  return (hit(p + a) + hit(p - a) + hit(p + b) + hit(p - b)) * 0.25;
}
@end

@effect sphere3d "Esfera" three
@param ry angle "Giro" 25
@param rx angle "Inclinación" -18
@param rz angle "Giro en el plano" 0
@param rad float "Radio (%)" 88 5 300
@param reps float "Repeticiones" 2 1 12
@param persp float "Perspectiva" 40 0 100
@param shade float "Sombreado" 65 0 100
@param shine float "Brillo" 45 0 100
@param inner bool "Ver interior" 1
@pad size*0.2 + rad*0.5
@common
// Lleva un vector del espacio de la cámara al de la figura.
fn irot(v: vec3f) -> vec3f {
  let a = rot(v.yz, -radians(rx)); let b = rot(vec2f(v.x, a.y), -radians(ry));
  return vec3f(rot(vec2f(b.x, a.x), -radians(rz)), b.y);
}
fn skin(n: vec3f) -> vec4f {
  let u = atan2(n.x, -n.z + select(0.0, 1e-5, abs(n.z) < 1e-5)) / TAU * max(floor(reps + 0.5), 1.0);
  let v = asin(clamp(n.y, -1.0, 1.0)) / PI;
  return smp(vec2f(u - floor(u + 0.5), v) * (size - 0.5));
}
fn hit(p: vec2f) -> vec4f {
  let r = max(rad * 0.01 * min(hs.x, hs.y), 1.0);
  let f = r * mix(9.0, 1.7, persp * 0.01);
  let o = irot(vec3f(0.0, 0.0, -f)); let d = irot(vec3f(p, f));
  let a = dot(d, d); let b = dot(o, d); let k = b * b - a * (dot(o, o) - r * r);
  if (k <= 0.0) { return vec4f(0.0); }
  let e = sqrt(k); let n = (o + d * ((-b - e) / a)) / r;
  let g = irot(normalize(vec3f(-0.5, -0.65, -0.75)));
  let l = max(dot(n, g), 0.0); let w = -normalize(d);
  let hi = pow(max(dot(n, normalize(g + w)), 0.0), 48.0) * shine * 0.01;
  let rim = pow(1.0 - max(dot(n, w), 0.0), 3.0) * shine * 0.003;
  var c = skin(n);
  c = vec4f(c.rgb * mix(1.0, 0.18 + 0.95 * l, shade * 0.01), c.a);
  c = vec4f(mix(min(c.rgb, vec3f(c.a)), vec3f(c.a), clamp(hi + rim, 0.0, 1.0)), c.a);
  if (inner < 0.5 || c.a > 0.995) { return c; }
  let m = (o + d * ((-b + e) / a)) / r; let s = skin(m);
  return over(c, vec4f(s.rgb * mix(1.0, 0.45, shade * 0.01), s.a));
}
@pass
fn fx(p: vec2f) -> vec4f {
  let a = vec2f(0.125, 0.375) * px; let b = vec2f(-a.y, a.x);
  return (hit(p + a) + hit(p - a) + hit(p + b) + hit(p - b)) * 0.25;
}
@end

@effect accordion3d "Plegado en acordeón" three
@param amt angle "Ángulo de pliegue" 42
@param count float "Paneles" 6 1 40
@param ang angle "Dirección" 0
@param persp float "Perspectiva" 50 0 100
@param shade float "Sombreado" 60 0 100
@pad size*0.2
@common
fn hit(p: vec2f) -> vec4f {
  let a = clamp(abs(amt), 0.0, 89.5) * PI / 180.0;
  let q = rot(p, -radians(ang)); let t = rot(vec2f(1.0, 0.0), radians(ang));
  let e = max(abs(t.x) * size.x + abs(t.y) * size.y, 1.0);
  let n = max(floor(count + 0.5), 1.0); let w = e / n; let c = w * cos(a);
  let x = (q.x + n * c * 0.5) / c; let i = floor(x);
  if (i < 0.0 || i >= n) { return vec4f(0.0); }
  let odd = fract(i * 0.5) > 0.25; let f = fract(x);
  // Los paneles alternan: uno se aleja y el siguiente vuelve al frente.
  let z = select(f, 1.0 - f, odd) * w * sin(a);
  let k = 1.0 + (z - w * sin(a) * 0.5) / (e * mix(6.0, 0.8, persp * 0.01));
  let s = smp(rot(vec2f((i + f) * w - e * 0.5, q.y * k), radians(ang)));
  let l = select(0.12, 0.6, odd) * sin(a) + 0.25 * sin(a) * z / w;
  return vec4f(s.rgb * (1.0 - l * shade * 0.01), s.a);
}
@pass
fn fx(p: vec2f) -> vec4f {
  let a = vec2f(0.125, 0.375) * px; let b = vec2f(-a.y, a.x);
  return (hit(p + a) + hit(p - a) + hit(p + b) + hit(p - b)) * 0.25;
}
@end

@effect curl3d "Doblar página" three
@param prog float "Progreso" 34 0 100
@param ang angle "Dirección" 35
@param rad float "Radio del rollo (px)" 46 2 400
@param kind enum "Reverso" 0 Papel translúcido|Imagen|Color liso
@param back color "Color del reverso" #f2efe8ff
@param shade float "Sombreado" 60 0 100
@pad size*0.15 + rad*1
@common
// Reverso de la hoja en la distancia desplegada u; v es la posición en pantalla.
fn rear(p: vec2f, n: vec2f, d: f32, u: f32, lit: f32) -> vec4f {
  let s = smp(p + n * (u - d));
  var c = s.rgb;
  if (kind > 1.5) { c = back.rgb * s.a; } else if (kind < 0.5) { c = mix(s.rgb, back.rgb * s.a, 0.8 * back.a); }
  return vec4f(min(c * lit, vec3f(s.a)), s.a);
}
fn hit(p: vec2f) -> vec4f {
  let n = rot(vec2f(1.0, 0.0), radians(ang));
  let e = abs(n.x) * hs.x + abs(n.y) * hs.y; let r = max(rad, 1.0);
  let t = clamp(prog * 0.01, 0.0, 1.0); let k = shade * 0.01;
  // `d`: distancia a la línea donde la hoja empieza a despegarse.
  let d = dot(p, n) - mix(e, -e - r, t);
  if (d > r) { return vec4f(0.0); }
  var top = vec4f(0.0); var low = vec4f(0.0);
  if (d > 0.0) {
    let a = asin(min(d / r, 1.0));
    top = rear(p, n, d, (PI - a) * r, 1.0 - k * 0.55 * pow(d / r, 2.0));
    low = smp(p + n * (a * r - d));
    low = vec4f(low.rgb * (1.0 - k * 0.6 * d / r), low.a);
  } else {
    let u = PI * r - d;
    top = rear(p, n, d, u, 1.0 - k * 0.12 * smoothstep(-r, 0.0, d));
    low = smp(p);
    // Sombra que arroja la hoja levantada sobre la parte plana.
    let m = (vec2f(0.0, -0.25) - n * 0.3) * r; var sh = 0.0;
    for (var i = 0; i < 8; i = i + 1) {
      let o = rot(vec2f(sqrt((f32(i) + 0.5) / 8.0), 0.0), f32(i) * 2.39996) * r * 0.55;
      let q = p - m + o; let g = dot(q - p, n) + d;
      sh = sh + smp(q + n * (PI * r - 2.0 * g)).a * 0.125;
    }
    low = vec4f(low.rgb * (1.0 - sh * k * 0.55), low.a);
  }
  return over(top, low) * (1.0 - smoothstep(0.88, 1.0, t));
}
@pass
fn fx(p: vec2f) -> vec4f {
  let a = vec2f(0.125, 0.375) * px; let b = vec2f(-a.y, a.x);
  return (hit(p + a) + hit(p - a) + hit(p + b) + hit(p - b)) * 0.25;
}
@end

@effect extrude3d "Extrusión" three
@param depth float "Profundidad (px)" 48 0 400
@param ang angle "Dirección" 50
@param taper float "Fuga (%)" 0 -80 80
@param kind enum "Lateral" 0 Color liso|Imagen
@param side color "Color lateral" #3d4bd6ff
@param shade float "Sombreado" 60 0 100
@pad depth*1
@pass
fn fx(p: vec2f) -> vec4f {
  var acc = smp(p);
  if (acc.a > 0.996) { return acc; }
  let d = rot(vec2f(1.0, 0.0), radians(ang)) * depth;
  let j = (hash21(p / px) - 0.5) * 0.6;
  for (var i = 1; i <= 56; i = i + 1) {
    let t = clamp((f32(i) + j) / 56.0, 0.0, 1.0);
    let s = smp((p - d * t) / max(1.0 - taper * 0.01 * t, 0.05));
    if (s.a < 0.003) { continue; }
    var c = s.rgb; var a = s.a;
    if (kind < 0.5) { c = side.rgb * s.a * side.a; a = s.a * side.a; }
    acc = over(acc, vec4f(c * (1.0 - shade * 0.01 * (0.12 + 0.68 * t)), a));
    if (acc.a > 0.996) { break; }
  }
  return acc;
}
@end

@effect flag3d "Bandera al viento" three
@param amp float "Amplitud" 26 0 200
@param wlen float "Longitud de onda" 380 20 3000
@param speed float "Velocidad" 0.6 -10 10
@param ang angle "Ángulo del pliegue" 14
@param pin float "Sujetar lado izquierdo (%)" 85 0 100
@param shade float "Sombreado" 55 0 100
@pad amp*1
@timed
@common
fn hit(p: vec2f) -> vec4f {
  let d = rot(vec2f(1.0, 0.0), radians(ang)); let l = max(wlen, 1.0);
  let g = amp * mix(1.0, clamp((p.x + hs.x) / max(size.x, 1.0), 0.0, 1.0), pin * 0.01);
  let a = TAU * (dot(p, d) / l - speed * time);
  let b = TAU * (dot(p, rot(d, 0.5)) / l * 1.7 - speed * time * 1.37) + 1.3;
  // Altura y pendiente de dos ondas; la vista es ligeramente cenital.
  let z = sin(a) * 0.7 + sin(b) * 0.3; let m = cos(a) * 0.7 + cos(b) * 0.3;
  let s = smp(p + vec2f(m * 0.35, z * 0.85) * g);
  let k = m * shade * 0.01 * clamp(g * 8.0 / l, 0.0, 1.0);
  let c = select(mix(s.rgb, vec3f(s.a), k * 0.35), s.rgb * (1.0 + k * 0.75), k < 0.0);
  return vec4f(c, s.a);
}
@pass
fn fx(p: vec2f) -> vec4f {
  let a = vec2f(0.125, 0.375) * px; let b = vec2f(-a.y, a.x);
  return (hit(p + a) + hit(p - a) + hit(p + b) + hit(p - b)) * 0.25;
}
@end
