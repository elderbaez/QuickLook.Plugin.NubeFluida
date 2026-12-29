//! Dibuja los puntos con el procesador: proyección, profundidad, color y sombreado de bordes.

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};

use crate::nube::{Caja, Nube, Punto};

/// La cámara. `r` son las filas derecha, arriba y adelante; un punto p del archivo queda en
/// r·(p − pivote) + t.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Vista {
    pub r: [f64; 9],
    pub pivote: [f64; 3],
    pub t: [f64; 3],
    /// Focal en píxeles (perspectiva) o píxeles por unidad (ortogonal).
    pub escala: f64,
    pub ortogonal: u32,
    pub ancho: u32,
    pub alto: u32,
    /// Lado de cada punto en píxeles; 0 = según la densidad.
    pub tam: u32,
    /// 0 color propio, 1 altura, 2 intensidad, 3 clasificación.
    pub modo: u32,
    pub claro: u32,
    /// Puntos que se dibujan como mucho (menos mientras se mueve).
    pub maximo: u32,
}

const VACIO: u64 = u64::MAX;
const CERCA: f32 = 0.05;

fn rampa(t: f32) -> [u8; 3] {
    // De azul a rojo pasando por verde y amarillo, para las alturas.
    const C: [[f32; 3]; 6] = [[48., 70., 190.], [30., 150., 220.], [50., 185., 110.], [190., 205., 60.], [240., 150., 40.], [215., 50., 40.]];
    let x = t.clamp(0.0, 1.0) * 5.0;
    let i = (x as usize).min(4);
    let k = x - i as f32;
    [0, 1, 2].map(|c| (C[i][c] + (C[i + 1][c] - C[i][c]) * k) as u8)
}

fn color_clase(c: u8) -> [u8; 3] {
    match c {
        2 => [170, 125, 80],   // terreno
        3 => [140, 200, 90],   // vegetación baja
        4 => [80, 170, 70],    // media
        5 => [35, 125, 50],    // alta
        6 => [230, 90, 70],    // edificios
        7 | 18 => [255, 0, 255], // ruido
        9 => [60, 140, 235],   // agua
        10 => [150, 90, 150],  // ferrocarril
        11 => [110, 110, 120], // calzada
        13 | 14 => [255, 215, 60], // cables
        15 => [245, 160, 40],  // torres
        17 => [200, 200, 90],  // puentes
        _ => [175, 175, 175],
    }
}

pub fn pintar(nube: &Nube, v: &Vista, destino: &mut [u8], profundidad: &mut [f32]) {
    let (w, h) = (v.ancho as usize, v.alto as usize);
    let resumen = *nube.resumen.lock().unwrap();
    let trozos = nube.trozos();
    let guardados: usize = trozos.iter().map(|t| t.len()).sum();
    let salto = if v.maximo == 0 { 1 } else { guardados.div_ceil(v.maximo as usize).max(1) };

    // cámara = R·q + c, con q relativo al origen de la nube
    let d = [0, 1, 2].map(|i| nube.origen[i] - v.pivote[i]);
    let c: [f32; 3] = [0, 1, 2].map(|f| (v.r[f * 3] * d[0] + v.r[f * 3 + 1] * d[1] + v.r[f * 3 + 2] * d[2] + v.t[f]) as f32);
    let m: [f32; 9] = v.r.map(|x| x as f32);
    let orto = v.ortogonal != 0;
    let escala = v.escala as f32;
    let (mx, my) = (w as f32 / 2.0, h as f32 / 2.0);

    // La profundidad se guarda como distancia desde un plano por delante de toda la nube.
    let base = if orto { frente(&resumen.total, &m, &c) - 1.0 } else { 0.0 };

    // Separación entre los puntos que de verdad se dibujan.
    let separacion = (resumen.separacion * (salto as f64).sqrt()) as f32;
    let fijo = v.tam.min(16) as f32;

    let zmin = resumen.z[0];
    let zk = 1.0 / (resumen.z[1] - resumen.z[0]).max(1e-6);
    let imin = resumen.intensidad[0] as f32;
    let ik = 1.0 / (resumen.intensidad[1] as f32 - imin).max(1.0);
    let claro = v.claro != 0;
    let color = |p: &Punto| -> [u8; 3] {
        match v.modo {
            1 => rampa((p.z - zmin) * zk),
            2 => {
                let t = ((p.intensidad as f32 - imin) * ik).clamp(0.0, 1.0);
                let g = if claro { 20.0 + t * 190.0 } else { 60.0 + t * 195.0 } as u8;
                [g, g, g]
            }
            3 => color_clase(p.clase),
            _ => p.rgb,
        }
    };

    let lienzo: Vec<AtomicU64> = (0..w * h).map(|_| AtomicU64::new(VACIO)).collect();
    const TRAMO: usize = 32_768;
    let tramos: Vec<&[Punto]> = trozos.iter().flat_map(|t| t.chunks(TRAMO)).collect();
    let siguiente = AtomicUsize::new(0);
    let nucleos = std::thread::available_parallelism().map_or(4, |n| n.get()).min(12);
    std::thread::scope(|s| {
        for _ in 0..nucleos {
            s.spawn(|| loop {
                let Some(tramo) = tramos.get(siguiente.fetch_add(1, Relaxed)) else { break };
                for p in tramo.iter().step_by(salto) {
                    let z = m[6] * p.x + m[7] * p.y + m[8] * p.z + c[2];
                    let k = if orto {
                        escala
                    } else {
                        if z < CERCA {
                            continue;
                        }
                        escala / z
                    };
                    let u = mx + (m[0] * p.x + m[1] * p.y + m[2] * p.z + c[0]) * k;
                    let t = my - (m[3] * p.x + m[4] * p.y + m[5] * p.z + c[1]) * k;
                    let lado = if fijo > 0.0 { fijo } else { (separacion * k * 1.9).clamp(1.0, 7.0).round() };
                    let (x0, y0) = ((u - lado / 2.0 + 0.5).floor(), (t - lado / 2.0 + 0.5).floor());
                    if !(x0 > -lado && y0 > -lado && x0 < w as f32 && y0 < h as f32) {
                        continue;
                    }
                    let hondo = (z - base).max(0.0);
                    let clave = (hondo.to_bits() as u64) << 32;
                    let (x0, y0, lado) = (x0 as i32, y0 as i32, lado as i32);
                    let mut valor = VACIO;
                    for yy in y0.max(0)..(y0 + lado).min(h as i32) {
                        let fila = yy as usize * w;
                        for xx in x0.max(0)..(x0 + lado).min(w as i32) {
                            let celda = &lienzo[fila + xx as usize];
                            // Casi todos los puntos quedan tapados: se mira antes de escribir.
                            if clave < celda.load(Relaxed) {
                                if valor == VACIO {
                                    let rgb = color(p);
                                    valor = clave | u32::from_be_bytes([0, rgb[0], rgb[1], rgb[2]]) as u64;
                                }
                                celda.fetch_min(valor, Relaxed);
                            }
                        }
                    }
                }
            });
        }
    });

    componer(&lienzo, v, base, destino, profundidad, nucleos);
}

/// La coordenada de cámara más cercana de las esquinas de la caja.
fn frente(caja: &Caja, m: &[f32; 9], c: &[f32; 3]) -> f32 {
    if !caja.vale() {
        return 0.0;
    }
    (0..8)
        .map(|i| {
            let e = |k: usize| if i >> k & 1 == 0 { caja.min[k] } else { caja.max[k] } as f32;
            m[6] * e(0) + m[7] * e(1) + m[8] * e(2) + c[2]
        })
        .fold(f32::INFINITY, f32::min)
}

/// Pasa el lienzo a BGRA con sombreado de bordes (lo que queda por detrás de un vecino se oscurece).
fn componer(lienzo: &[AtomicU64], v: &Vista, base: f32, destino: &mut [u8], profundidad: &mut [f32], nucleos: usize) {
    let (w, h) = (v.ancho as usize, v.alto as usize);
    let fondo: [u8; 3] = if v.claro != 0 { [255, 255, 255] } else { [33, 40, 48] };
    let orto = v.ortogonal != 0;
    let escala = v.escala as f32;
    let leer = |x: usize, y: usize| lienzo[y * w + x].load(Relaxed);
    let filas = h.div_ceil(nucleos).max(1);
    std::thread::scope(|s| {
        for (banda, (color, hondo)) in destino.chunks_mut(filas * w * 4).zip(profundidad.chunks_mut(filas * w)).enumerate() {
            s.spawn(move || {
                for (j, (px, z)) in color.chunks_exact_mut(4).zip(hondo.iter_mut()).enumerate() {
                    let (x, y) = (j % w, banda * filas + j / w);
                    let mut valor = leer(x, y);
                    // Un hueco suelto rodeado de puntos se rellena con el más cercano.
                    if valor == VACIO && x > 0 && y > 0 && x + 1 < w && y + 1 < h {
                        let vecinos = [leer(x - 1, y), leer(x + 1, y), leer(x, y - 1), leer(x, y + 1), leer(x - 1, y - 1), leer(x + 1, y - 1), leer(x - 1, y + 1), leer(x + 1, y + 1)];
                        if vecinos.iter().filter(|&&n| n != VACIO).count() >= 5 {
                            valor = vecinos.into_iter().min().unwrap_or(VACIO);
                        }
                    }
                    if valor == VACIO {
                        px.copy_from_slice(&[fondo[2], fondo[1], fondo[0], 255]);
                        *z = f32::INFINITY;
                        continue;
                    }
                    let d = f32::from_bits((valor >> 32) as u32);
                    let [_, r, g, b] = (valor as u32).to_be_bytes();
                    let mut suma = 0.0f32;
                    for (dx, dy) in [(-2i32, 0i32), (2, 0), (0, -2), (0, 2)] {
                        let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                        if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                            continue;
                        }
                        let n = leer(nx as usize, ny as usize);
                        if n != VACIO {
                            let dn = f32::from_bits((n >> 32) as u32);
                            // Diferencia de profundidad medida en píxeles.
                            let k = if orto { escala } else { escala / d.max(CERCA) };
                            suma += ((d - dn) * k).clamp(0.0, 12.0);
                        }
                    }
                    let luz = (1.0 / (1.0 + suma * 0.045)).max(0.45);
                    px.copy_from_slice(&[(b as f32 * luz) as u8, (g as f32 * luz) as u8, (r as f32 * luz) as u8, 255]);
                    *z = d + base;
                }
            });
        }
    });
}
