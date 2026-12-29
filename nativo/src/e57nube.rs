//! E57. No permite saltar puntos: se lee de corrido, un hilo por escaneo, y se va mostrando.

use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::Arc;
use std::time::{Duration, Instant};

use e57::{CartesianCoordinate, E57Reader, PointCloud};

use crate::nube::*;

const TANDA: usize = 65_536;

pub fn abrir(ruta: &str) -> Result<Arc<Nube>, String> {
    let mal = |e: e57::Error| format!("No se pudo leer el E57: {e}");
    let mut r = E57Reader::from_file(ruta).map_err(mal)?;
    let nubes = r.pointclouds();
    let total: u64 = nubes.iter().map(|n| n.records).sum();
    if total == 0 {
        return Err("El archivo no tiene puntos.".into());
    }
    // El origen, en el primer punto válido: las coordenadas pueden ser enormes (UTM).
    let mut origen = [0.0; 3];
    for pc in nubes.iter().filter(|n| n.records > 0) {
        let mut puntos = r.pointcloud_simple(pc).map_err(mal)?;
        let primero = puntos.by_ref().take(10_000).find_map(|p| match p.ok()?.cartesian {
            CartesianCoordinate::Valid { x, y, z } => Some([x, y, z]),
            _ => None,
        });
        if let Some(p) = primero {
            origen = p.map(f64::round);
            break;
        }
    }
    let nube = Arc::new(Nube::nueva(origen, total, None));
    let (n, ruta) = (nube.clone(), ruta.to_string());
    std::thread::spawn(move || {
        let siguiente = AtomicUsize::new(0);
        let cuantos = hilos().min(nubes.len());
        let vivos = AtomicUsize::new(cuantos);
        let salto = total.div_ceil(PRESUPUESTO).max(1);
        let error = std::thread::scope(|s| {
            let obreros: Vec<_> = (0..cuantos)
                .map(|_| {
                    s.spawn(|| {
                        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            let mut lector = E57Reader::from_file(&ruta).map_err(mal)?;
                            while !n.cancelada() {
                                let Some(pc) = nubes.get(siguiente.fetch_add(1, Relaxed)) else { break };
                                leer(&mut lector, pc, salto, &n).map_err(mal)?;
                            }
                            Ok::<(), String>(())
                        }))
                        .unwrap_or_else(|_| Err("El archivo está dañado.".into()));
                        vivos.fetch_sub(1, Relaxed);
                        r
                    })
                })
                .collect();
            let mut ultimo = Instant::now();
            let mut espera = Duration::from_millis(60);
            while vivos.load(Relaxed) > 0 {
                std::thread::sleep(Duration::from_millis(10));
                if ultimo.elapsed() >= espera && n.guardados() > 0 {
                    n.resumir();
                    ultimo = Instant::now();
                    espera = Duration::from_millis(700);
                }
            }
            obreros.into_iter().filter_map(|o| o.join().ok().and_then(Result::err)).next()
        });
        n.resumir();
        match error {
            Some(e) => n.fallar(e),
            None => {
                n.estado.store(COMPLETA, Relaxed);
                n.version.fetch_add(1, Relaxed);
            }
        }
    });
    Ok(nube)
}

fn leer(lector: &mut E57Reader<std::io::BufReader<std::fs::File>>, pc: &PointCloud, salto: u64, nube: &Nube) -> Result<(), e57::Error> {
    if pc.records == 0 {
        return Ok(());
    }
    let (con_color, con_intensidad) = (pc.has_color(), pc.has_intensity());
    let datos = if con_color { HAY_COLOR } else { 0 } | if con_intensidad { HAY_INTENSIDAD } else { 0 };
    nube.datos.fetch_or(datos, Relaxed);
    let puntos = lector.pointcloud_simple(pc)?;
    let mut tanda = Vec::new();
    let mut leidos = 0u64;
    let mut avisado = 0u64;
    let mut ultima = Instant::now();
    for p in puntos {
        let p = p?;
        if leidos % salto == 0 {
            if let CartesianCoordinate::Valid { x, y, z } = p.cartesian {
                let o = nube.origen;
                let mut q = Punto { x: (x - o[0]) as f32, y: (y - o[1]) as f32, z: (z - o[2]) as f32, ..Default::default() };
                if let (true, Some(c)) = (con_color, &p.color) {
                    q.rgb = [c.red, c.green, c.blue].map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
                }
                if let (true, Some(i)) = (con_intensidad, p.intensity) {
                    q.intensidad = (i.clamp(0.0, 1.0) * 65535.0) as u16;
                }
                tanda.push(q);
            }
        }
        leidos += 1;
        if leidos % 4096 == 0 {
            nube.hecho.fetch_add(leidos - avisado, Relaxed);
            avisado = leidos;
            if nube.cancelada() {
                return Ok(());
            }
            // Que se vea pronto aunque el archivo sea lento.
            if tanda.len() >= TANDA || (ultima.elapsed() > Duration::from_millis(250) && !tanda.is_empty()) {
                nube.anadir(std::mem::take(&mut tanda));
                ultima = Instant::now();
            }
        }
    }
    nube.hecho.fetch_add(leidos - avisado, Relaxed);
    nube.anadir(tanda);
    Ok(())
}
