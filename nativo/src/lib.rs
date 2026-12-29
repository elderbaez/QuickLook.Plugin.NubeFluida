//! Motor de la vista previa de nubes de puntos: interfaz en C para el complemento de QuickLook.

mod e57nube;
mod las;
mod nube;
mod pintar;

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::Arc;

use nube::Nube;
use pintar::Vista;

#[repr(C)]
pub struct Info {
    total: u64,
    guardados: u64,
    progreso: f64,
    estado: u32,
    datos: u32,
    version: u32,
    /// Dimensiones de la nube.
    min: [f64; 3],
    max: [f64; 3],
    /// Caja para encuadrar (sin puntos sueltos lejanos), en coordenadas del archivo.
    enc_min: [f64; 3],
    enc_max: [f64; 3],
}

fn escribir(texto: &str, destino: *mut u16, cabe: usize) -> u32 {
    let u: Vec<u16> = texto.encode_utf16().take(cabe).collect();
    unsafe { std::ptr::copy_nonoverlapping(u.as_ptr(), destino, u.len()) };
    u.len() as u32
}

/// Abre el archivo y empieza a leerlo en otros hilos. NULL y un mensaje si no se puede.
#[no_mangle]
pub extern "C" fn nube_abrir(ruta: *const u16, nr: usize, error: *mut u16, cabe: usize, ne: *mut u32) -> *mut Arc<Nube> {
    let r = catch_unwind(AssertUnwindSafe(|| {
        let ruta = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(ruta, nr) });
        if ruta.to_ascii_lowercase().ends_with(".e57") {
            e57nube::abrir(&ruta)
        } else {
            las::abrir(&ruta)
        }
    }))
    .unwrap_or_else(|_| Err("El archivo está dañado.".into()));
    match r {
        Ok(n) => Box::into_raw(Box::new(n)),
        Err(e) => {
            unsafe { *ne = escribir(&e, error, cabe) };
            std::ptr::null_mut()
        }
    }
}

#[no_mangle]
pub extern "C" fn nube_cerrar(n: *mut Arc<Nube>) {
    if !n.is_null() {
        let n = unsafe { Box::from_raw(n) };
        n.cancelar.store(true, Relaxed); // los hilos de lectura terminan y sueltan la memoria
    }
}

#[no_mangle]
pub extern "C" fn nube_info(n: *const Arc<Nube>, info: *mut Info, error: *mut u16, cabe: usize) -> u32 {
    let n = unsafe { &*n };
    let resumen = *n.resumen.lock().unwrap();
    let estado = n.estado.load(Relaxed);
    let version = n.version.load(Relaxed);
    let en_archivo = |c: [f64; 3]| [0, 1, 2].map(|i| c[i] + n.origen[i]);
    let dimensiones = n.cabecera.unwrap_or(nube::Caja { min: en_archivo(resumen.total.min), max: en_archivo(resumen.total.max) });
    unsafe {
        *info = Info {
            total: n.total,
            guardados: n.guardados(),
            progreso: (n.hecho.load(Relaxed) as f64 / n.por_hacer.load(Relaxed) as f64).min(1.0),
            estado,
            datos: n.datos.load(Relaxed),
            version,
            min: dimensiones.min,
            max: dimensiones.max,
            enc_min: en_archivo(resumen.encuadre.min),
            enc_max: en_archivo(resumen.encuadre.max),
        };
    }
    escribir(&n.error.lock().unwrap(), error, cabe)
}

/// Pinta en `destino` (BGRA, ancho × alto × 4) y deja en `profundidad` la distancia de cada píxel.
#[no_mangle]
pub extern "C" fn nube_pintar(n: *const Arc<Nube>, vista: *const Vista, destino: *mut u8, profundidad: *mut f32) -> u32 {
    catch_unwind(AssertUnwindSafe(|| {
        let (n, v) = unsafe { (&*n, &*vista) };
        let puntos = v.ancho as usize * v.alto as usize;
        if puntos == 0 || puntos > 64 << 20 {
            return 0;
        }
        let destino = unsafe { std::slice::from_raw_parts_mut(destino, puntos * 4) };
        let profundidad = unsafe { std::slice::from_raw_parts_mut(profundidad, puntos) };
        pintar::pintar(n, v, destino, profundidad);
        1
    }))
    .unwrap_or(0)
}
