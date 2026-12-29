//! LAS y LAZ. LAS se lee saltando registros; LAZ, bloque a bloque: primero el principio de cada
//! bloque (vista previa) y después cada bloque entero.

use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::Arc;
use std::time::{Duration, Instant};

use laz::record::{LayeredPointRecordDecompressor, RecordDecompressor, SequentialPointRecordDecompressor};
use laz::laszip::ChunkTable;
use laz::{LazItem, LazVlr};

use crate::nube::*;

#[derive(Clone)]
struct Cabecera {
    datos: u64,
    formato: u8,
    largo: usize,
    total: u64,
    escala: [f64; 3],
    desplazamiento: [f64; 3],
    caja: Caja,
    laz: Option<Vec<u8>>,
}

fn u16_en(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([b[i], b[i + 1]])
}
fn u32_en(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes(b[i..i + 4].try_into().unwrap())
}
fn i32_en(b: &[u8], i: usize) -> i32 {
    i32::from_le_bytes(b[i..i + 4].try_into().unwrap())
}
fn u64_en(b: &[u8], i: usize) -> u64 {
    u64::from_le_bytes(b[i..i + 8].try_into().unwrap())
}
fn f64_en(b: &[u8], i: usize) -> f64 {
    f64::from_le_bytes(b[i..i + 8].try_into().unwrap())
}

fn leer_cabecera(ruta: &str) -> Result<Cabecera, String> {
    let mal = |e: std::io::Error| format!("No se pudo leer: {e}");
    let mut f = File::open(ruta).map_err(mal)?;
    let largo_archivo = f.metadata().map_err(mal)?.len();
    let mut h = [0u8; 375];
    let n = f.read(&mut h).map_err(mal)?;
    if n < 227 || &h[0..4] != b"LASF" {
        return Err("No es un archivo LAS o LAZ.".into());
    }
    let version_menor = h[25];
    let tam_cabecera = u16_en(&h, 94) as u64;
    let datos = u32_en(&h, 96) as u64;
    let vlrs = u32_en(&h, 100);
    let formato = h[104] & 0x3f;
    let comprimido = h[104] & 0xc0 != 0;
    let largo = u16_en(&h, 105) as usize;
    let mut total = u32_en(&h, 107) as u64;
    if version_menor >= 4 && n >= 255 {
        total = u64_en(&h, 247).max(total);
    }
    let minimos = [20, 28, 26, 34, 57, 63, 30, 36, 38, 59, 67];
    if formato as usize >= minimos.len() || largo < minimos[formato as usize] {
        return Err(format!("Formato de punto {formato} no admitido."));
    }
    let escala = [f64_en(&h, 131), f64_en(&h, 139), f64_en(&h, 147)];
    let desplazamiento = [f64_en(&h, 155), f64_en(&h, 163), f64_en(&h, 171)];
    let caja = Caja { max: [f64_en(&h, 179), f64_en(&h, 195), f64_en(&h, 211)], min: [f64_en(&h, 187), f64_en(&h, 203), f64_en(&h, 219)] };

    let mut laz = None;
    let mut sitio = tam_cabecera;
    for _ in 0..vlrs.min(1000) {
        let mut v = [0u8; 54];
        f.seek(SeekFrom::Start(sitio)).map_err(mal)?;
        if f.read_exact(&mut v).is_err() {
            break;
        }
        let cuanto = u16_en(&v, 20) as u64;
        if v[2..18].starts_with(b"laszip encoded") && u16_en(&v, 18) == 22204 {
            let mut d = vec![0u8; cuanto as usize];
            f.read_exact(&mut d).map_err(mal)?;
            laz = Some(d);
        }
        sitio += 54 + cuanto;
    }
    if comprimido && laz.is_none() {
        return Err("Está comprimido pero le falta la descripción LASzip.".into());
    }
    if !comprimido {
        laz = None;
        total = total.min(largo_archivo.saturating_sub(datos) / largo as u64);
    }
    if total == 0 {
        return Err("El archivo no tiene puntos.".into());
    }
    Ok(Cabecera { datos, formato, largo, total, escala, desplazamiento, caja, laz })
}

/// De un registro LAS a un punto.
struct Lector {
    c: Cabecera,
    origen: [f64; 3],
    color_en: Option<usize>,
    /// Hay archivos que guardan colores de 8 bits en los campos de 16.
    color_de_8: AtomicBool,
}

impl Lector {
    fn punto(&self, r: &[u8]) -> Punto {
        let v = |i: usize| (i32_en(r, i * 4) as f64 * self.c.escala[i] + self.c.desplazamiento[i] - self.origen[i]) as f32;
        let mut p = Punto { x: v(0), y: v(1), z: v(2), intensidad: u16_en(r, 12), ..Default::default() };
        p.clase = if self.c.formato >= 6 { r[16] } else { r[15] & 0x1f };
        if let Some(i) = self.color_en {
            let baja = if self.color_de_8.load(Relaxed) { 0 } else { 8 };
            p.rgb = [0, 2, 4].map(|k| (u16_en(r, i + k) >> baja) as u8);
        }
        p
    }

    /// Mira los primeros registros para saber si el color es de 8 o de 16 bits.
    fn tantear_color(&self, registros: &[u8]) {
        if let Some(i) = self.color_en {
            let max = registros.chunks_exact(self.c.largo).flat_map(|r| [0, 2, 4].map(|k| u16_en(r, i + k))).max().unwrap_or(0);
            self.color_de_8.store(max < 256, Relaxed);
        }
    }

    fn anotar(&self, nube: &Nube, puntos: &[Punto]) {
        let mut datos = 0;
        if puntos.iter().any(|p| p.rgb != [0; 3]) {
            datos |= HAY_COLOR;
        }
        if puntos.iter().any(|p| p.intensidad != 0) {
            datos |= HAY_INTENSIDAD;
        }
        if puntos.iter().any(|p| p.clase > 1) {
            datos |= HAY_CLASE;
        }
        nube.datos.fetch_or(datos, Relaxed);
    }
}

pub fn abrir(ruta: &str) -> Result<Arc<Nube>, String> {
    let c = leer_cabecera(ruta)?;
    let caja = c.caja.vale().then_some(c.caja);
    let origen = match caja {
        Some(b) => [0, 1, 2].map(|i| ((b.min[i] + b.max[i]) / 2.0).round()),
        None => c.desplazamiento,
    };
    let color_en = match c.formato {
        2 => Some(20),
        3 | 5 => Some(28),
        7 | 8 | 10 => Some(30),
        _ => None,
    };
    let nube = Arc::new(Nube::nueva(origen, c.total, caja));
    let lector = Arc::new(Lector { c, origen, color_en, color_de_8: AtomicBool::new(false) });
    let (n, ruta) = (nube.clone(), ruta.to_string());
    std::thread::spawn(move || {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            if lector.c.laz.is_some() {
                leer_laz(&ruta, &lector, &n)
            } else {
                leer_las(&ruta, &lector, &n)
            }
        }))
        .unwrap_or_else(|_| Err("El archivo está dañado.".into()));
        match r {
            Ok(()) => {
                n.resumir();
                n.estado.store(COMPLETA, Relaxed);
                n.version.fetch_add(1, Relaxed);
            }
            Err(e) => {
                n.resumir();
                n.fallar(e);
            }
        }
    });
    Ok(nube)
}

/// Ejecuta `tarea` para cada índice de `orden` con varios hilos, resumiendo de vez en cuando.
/// Cada hilo abre el archivo por su cuenta.
fn repartir(ruta: &str, nube: &Nube, orden: &[usize], tarea: impl Fn(&mut BufReader<File>, usize) -> Result<(), String> + Sync) -> Result<(), String> {
    let siguiente = AtomicUsize::new(0);
    std::thread::scope(|s| {
        let obreros: Vec<_> = (0..hilos())
            .map(|_| {
                s.spawn(|| {
                    let mut f = BufReader::with_capacity(1 << 16, File::open(ruta).map_err(|e| e.to_string())?);
                    while !nube.cancelada() {
                        let i = siguiente.fetch_add(1, Relaxed);
                        let Some(&trozo) = orden.get(i) else { break };
                        tarea(&mut f, trozo)?;
                    }
                    Ok::<(), String>(())
                })
            })
            .collect();
        let mut ultimo = Instant::now();
        let mut espera = Duration::from_millis(60);
        while !obreros.iter().all(|o| o.is_finished()) {
            std::thread::sleep(Duration::from_millis(10));
            if ultimo.elapsed() >= espera {
                nube.resumir();
                ultimo = Instant::now();
                espera = Duration::from_millis(700);
            }
        }
        obreros.into_iter().try_for_each(|o| o.join().unwrap_or_else(|_| Err("El archivo está dañado.".into())))
    })
}

fn mal(e: std::io::Error) -> String {
    format!("El archivo está incompleto o dañado ({e}).")
}

fn leer_las(ruta: &str, lector: &Lector, nube: &Nube) -> Result<(), String> {
    let c = &lector.c;
    let largo = c.largo as u64;
    let salto = c.total.div_ceil(PRESUPUESTO).max(1);
    let trozos = (c.total / 200_000).clamp(1, 512) as usize;
    let por_trozo = c.total.div_ceil(trozos as u64);
    let rango = |t: usize| (t as u64 * por_trozo, ((t as u64 + 1) * por_trozo).min(c.total));

    // Color de 8 o de 16 bits.
    {
        let mut f = File::open(ruta).map_err(mal)?;
        f.seek(SeekFrom::Start(c.datos)).map_err(mal)?;
        let mut b = vec![0u8; c.total.min(20_000) as usize * c.largo];
        f.read_exact(&mut b).map_err(mal)?;
        lector.tantear_color(&b);
    }

    let orden = salteado(trozos);
    // En archivos grandes, primero unas pocas rachas de cada trozo para ver la forma enseguida.
    if c.total * largo > 300_000_000 {
        repartir(ruta, nube, &orden, |f, t| {
            let (desde, hasta) = rango(t);
            let mut puntos = Vec::with_capacity(8 * 256);
            let mut b = vec![0u8; 256 * c.largo];
            for k in 0..8u64 {
                let i = desde + (hasta - desde) * k / 8;
                let n = 256.min(hasta - i) as usize;
                if n == 0 {
                    continue;
                }
                f.seek(SeekFrom::Start(c.datos + i * largo)).map_err(mal)?;
                f.read_exact(&mut b[..n * c.largo]).map_err(mal)?;
                puntos.extend(b[..n * c.largo].chunks_exact(c.largo).map(|r| lector.punto(r)));
            }
            lector.anotar(nube, &puntos);
            nube.poner(t, puntos);
            Ok(())
        })?;
    }

    repartir(ruta, nube, &orden, |f, t| {
        let (desde, hasta) = rango(t);
        let mut puntos = Vec::with_capacity(((hasta - desde) / salto + 1) as usize);
        let bloque = (4 << 20) / c.largo;
        let mut b = vec![0u8; bloque * c.largo];
        f.seek(SeekFrom::Start(c.datos + desde * largo)).map_err(mal)?;
        let mut i = desde;
        while i < hasta && !nube.cancelada() {
            let n = (hasta - i).min(bloque as u64) as usize;
            f.read_exact(&mut b[..n * c.largo]).map_err(mal)?;
            // El primer registro del bloque que toca guardar.
            let mut k = (i.next_multiple_of(salto) - i) as usize;
            while k < n {
                puntos.push(lector.punto(&b[k * c.largo..(k + 1) * c.largo]));
                k += salto as usize;
            }
            i += n as u64;
            nube.hecho.fetch_add(n as u64, Relaxed);
        }
        lector.anotar(nube, &puntos);
        nube.poner(t, puntos);
        Ok(())
    })
}

struct Bloque {
    desde: u64,
    bytes: u64,
    primero: u64,
    puntos: u64,
}

fn descompresor<'a>(items: &Vec<LazItem>, f: &'a mut BufReader<File>) -> Result<Box<dyn RecordDecompressor<&'a mut BufReader<File>> + 'a>, String> {
    let version = items.first().map_or(0, |i| i.version());
    let mut d: Box<dyn RecordDecompressor<&'a mut BufReader<File>> + 'a> = match version {
        1 | 2 => Box::new(SequentialPointRecordDecompressor::new(f)),
        3 | 4 => Box::new(LayeredPointRecordDecompressor::new(f)),
        v => return Err(format!("Versión {v} de LASzip no admitida.")),
    };
    d.set_fields_from(items).map_err(|e| e.to_string())?;
    Ok(d)
}

/// Descomprime los primeros `cuantos` registros de un bloque y entrega cada uno.
fn descomprimir(
    f: &mut BufReader<File>,
    vlr: &LazVlr,
    b: &Bloque,
    largo: usize,
    cuantos: u64,
    nube: &Nube,
    mut usar: impl FnMut(u64, &[u8]),
) -> Result<(), String> {
    f.seek(SeekFrom::Start(b.desde)).map_err(mal)?;
    let mut d = descompresor(vlr.items(), f)?;
    let mut registro = vec![0u8; largo.max(d.record_size())];
    let tam = d.record_size();
    for i in 0..cuantos.min(b.puntos) {
        if i % 4096 == 0 && nube.cancelada() {
            break;
        }
        d.decompress_next(&mut registro[..tam]).map_err(mal)?;
        usar(i, &registro);
    }
    Ok(())
}

fn leer_laz(ruta: &str, lector: &Lector, nube: &Nube) -> Result<(), String> {
    let c = &lector.c;
    let vlr = LazVlr::from_buffer(c.laz.as_deref().unwrap()).map_err(|e| e.to_string())?;
    let mut f = File::open(ruta).map_err(mal)?;
    f.seek(SeekFrom::Start(c.datos)).map_err(mal)?;
    let mut primero_bytes = [0u8; 8];
    f.read_exact(&mut primero_bytes).map_err(mal)?;

    // LASzip antiguo: un solo bloque, sin tabla.
    let por_bloques = vlr.chunk_size() > 0 && c.laz.as_deref().is_some_and(|d| d[0] != 1);
    let bloques: Vec<Bloque> = if por_bloques {
        f.seek(SeekFrom::Start(c.datos)).map_err(mal)?;
        let tabla = ChunkTable::read_from(&mut f, &vlr).map_err(|e| format!("No se pudo leer el índice del LAZ: {e}"))?;
        let mut desde = c.datos + 8;
        let mut primero = 0;
        tabla
            .into_iter()
            .map(|e| {
                let puntos = e.point_count.min(c.total.saturating_sub(primero));
                let b = Bloque { desde, bytes: e.byte_count, primero, puntos };
                desde += e.byte_count;
                primero += puntos;
                b
            })
            .filter(|b| b.puntos > 0 && b.bytes > 0)
            .collect()
    } else {
        vec![Bloque { desde: c.datos, bytes: 0, primero: 0, puntos: c.total }]
    };
    if bloques.is_empty() {
        return Err("El LAZ no tiene bloques de puntos.".into());
    }
    let salto = c.total.div_ceil(PRESUPUESTO).max(1);

    {
        let mut muestra = Vec::new();
        let mut g = BufReader::new(File::open(ruta).map_err(mal)?);
        descomprimir(&mut g, &vlr, &bloques[0], c.largo, 5_000, nube, |_, r| muestra.extend_from_slice(&r[..c.largo]))?;
        lector.tantear_color(&muestra);
    }

    let orden = salteado(bloques.len());
    if c.total > 2_000_000 && bloques.len() > 1 {
        let k = (1_200_000 / bloques.len() as u64).clamp(100, 5_000);
        repartir(ruta, nube, &orden, |f, t| {
            let mut puntos = Vec::with_capacity(k as usize);
            descomprimir(f, &vlr, &bloques[t], c.largo, k, nube, |_, r| puntos.push(lector.punto(r)))?;
            lector.anotar(nube, &puntos);
            nube.poner(t, puntos);
            Ok(())
        })?;
    }

    repartir(ruta, nube, &orden, |f, t| {
        let b = &bloques[t];
        let mut puntos = Vec::with_capacity((b.puntos / salto + 1) as usize);
        let mut toca = b.primero.next_multiple_of(salto) - b.primero;
        descomprimir(f, &vlr, b, c.largo, b.puntos, nube, |i, r| {
            if i == toca {
                puntos.push(lector.punto(r));
                toca += salto;
            }
        })?;
        nube.hecho.fetch_add(b.puntos, Relaxed);
        lector.anotar(nube, &puntos);
        nube.poner(t, puntos);
        Ok(())
    })
}
