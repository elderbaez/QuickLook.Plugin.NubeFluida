//! La nube en memoria: una muestra de los puntos, que se va completando mientras se lee el archivo.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, RwLock};

pub const HAY_COLOR: u32 = 1;
pub const HAY_INTENSIDAD: u32 = 2;
pub const HAY_CLASE: u32 = 4;

pub const CARGANDO: u32 = 0;
pub const COMPLETA: u32 = 1;
pub const FALLIDA: u32 = 2;

/// Puntos que se guardan como mucho (20 bytes cada uno).
pub const PRESUPUESTO: u64 = 5_000_000;

#[derive(Clone, Copy, Default)]
pub struct Punto {
    /// Relativo al origen de la nube, para que quepa en 32 bits sin perder milímetros.
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub rgb: [u8; 3],
    pub clase: u8,
    pub intensidad: u16,
}

#[derive(Clone, Copy)]
pub struct Caja {
    pub min: [f64; 3],
    pub max: [f64; 3],
}

impl Caja {
    pub const VACIA: Caja = Caja { min: [f64::INFINITY; 3], max: [f64::NEG_INFINITY; 3] };

    pub fn meter(&mut self, p: [f64; 3]) {
        for i in 0..3 {
            self.min[i] = self.min[i].min(p[i]);
            self.max[i] = self.max[i].max(p[i]);
        }
    }

    pub fn unir(&mut self, o: &Caja) {
        self.meter(o.min);
        self.meter(o.max);
    }

    pub fn vale(&self) -> bool {
        (0..3).all(|i| self.min[i].is_finite() && self.max[i].is_finite() && self.min[i] <= self.max[i])
    }
}

/// Lo que se calcula a partir de la muestra (todo relativo al origen).
#[derive(Clone, Copy)]
pub struct Resumen {
    /// Sin los puntos sueltos muy lejanos: para encuadrar.
    pub encuadre: Caja,
    /// Todo lo leído: para ordenar en profundidad y dar las dimensiones.
    pub total: Caja,
    pub z: [f32; 2],
    pub intensidad: [u16; 2],
    /// Distancia típica entre puntos vecinos de la muestra guardada.
    pub separacion: f64,
}

pub struct Nube {
    /// Cada hueco es la muestra de un trozo del archivo; al leerlo mejor se sustituye.
    trozos: RwLock<Vec<Arc<Vec<Punto>>>>,
    pub origen: [f64; 3],
    pub total: u64,
    /// Dimensiones según la cabecera (LAS y LAZ); en E57 salen de los puntos.
    pub cabecera: Option<Caja>,
    pub hecho: AtomicU64,
    pub por_hacer: AtomicU64,
    pub version: AtomicU32,
    pub estado: AtomicU32,
    pub datos: AtomicU32,
    pub cancelar: AtomicBool,
    pub resumen: Mutex<Resumen>,
    pub error: Mutex<String>,
}

impl Nube {
    pub fn nueva(origen: [f64; 3], total: u64, cabecera: Option<Caja>) -> Nube {
        Nube {
            trozos: RwLock::new(Vec::new()),
            origen,
            total,
            cabecera,
            hecho: AtomicU64::new(0),
            por_hacer: AtomicU64::new(total.max(1)),
            version: AtomicU32::new(0),
            estado: AtomicU32::new(CARGANDO),
            datos: AtomicU32::new(0),
            cancelar: AtomicBool::new(false),
            resumen: Mutex::new(Resumen {
                encuadre: Caja::VACIA,
                total: Caja::VACIA,
                z: [0.0, 1.0],
                intensidad: [0, u16::MAX],
                separacion: 0.0,
            }),
            error: Mutex::new(String::new()),
        }
    }

    pub fn cancelada(&self) -> bool {
        self.cancelar.load(Relaxed)
    }

    /// Pone la muestra de un trozo en su hueco.
    pub fn poner(&self, hueco: usize, puntos: Vec<Punto>) {
        let mut t = self.trozos.write().unwrap();
        if t.len() <= hueco {
            t.resize_with(hueco + 1, Default::default);
        }
        t[hueco] = Arc::new(puntos);
        drop(t);
        self.version.fetch_add(1, Relaxed);
    }

    pub fn anadir(&self, puntos: Vec<Punto>) {
        self.trozos.write().unwrap().push(Arc::new(puntos));
        self.version.fetch_add(1, Relaxed);
    }

    pub fn trozos(&self) -> Vec<Arc<Vec<Punto>>> {
        self.trozos.read().unwrap().clone()
    }

    pub fn guardados(&self) -> u64 {
        self.trozos.read().unwrap().iter().map(|t| t.len() as u64).sum()
    }

    pub fn fallar(&self, mensaje: String) {
        *self.error.lock().unwrap() = mensaje;
        self.estado.store(FALLIDA, Relaxed);
        self.version.fetch_add(1, Relaxed);
    }

    /// Recalcula encuadre, rangos de color y separación con hasta 200.000 puntos repartidos.
    pub fn resumir(&self) {
        let trozos = self.trozos();
        let guardados: usize = trozos.iter().map(|t| t.len()).sum();
        if guardados == 0 {
            return;
        }
        let salto = (guardados / 200_000).max(1);
        let mut total = Caja::VACIA;
        let mut ejes: [Vec<f32>; 3] = Default::default();
        let mut intensidades: Vec<u16> = Vec::new();
        let mut i = 0;
        for t in &trozos {
            while i < t.len() {
                let p = &t[i];
                ejes[0].push(p.x);
                ejes[1].push(p.y);
                ejes[2].push(p.z);
                intensidades.push(p.intensidad);
                i += salto;
            }
            i -= t.len();
        }
        // Los extremos exactos, con todos los puntos.
        for t in &trozos {
            for p in t.iter() {
                total.meter([p.x as f64, p.y as f64, p.z as f64]);
            }
        }
        if ejes[0].is_empty() {
            return;
        }
        let mut encuadre = Caja::VACIA;
        for (k, eje) in ejes.iter_mut().enumerate() {
            eje.sort_unstable_by(f32::total_cmp);
            let n = eje.len();
            encuadre.min[k] = eje[n / 200] as f64;
            encuadre.max[k] = eje[n - 1 - n / 200] as f64;
        }
        let n = ejes[2].len();
        let z = [ejes[2][n / 50], ejes[2][n - 1 - n / 50]];
        intensidades.sort_unstable();
        let intensidad = [intensidades[n / 50], intensidades[n - 1 - n / 50]];

        // Superficie cubierta: casillas ocupadas de una rejilla que corta la nube en 256.
        let lado = (0..3).map(|k| encuadre.max[k] - encuadre.min[k]).fold(0.0, f64::max).max(1e-6) / 256.0;
        let mut casillas = std::collections::HashSet::new();
        for t in &trozos {
            for p in t.iter().step_by(salto.min(8)) {
                casillas.insert([(p.x as f64 / lado).floor() as i32, (p.y as f64 / lado).floor() as i32, (p.z as f64 / lado).floor() as i32]);
            }
        }
        let separacion = (casillas.len() as f64 * lado * lado / guardados as f64).sqrt().min(lado);
        *self.resumen.lock().unwrap() = Resumen { encuadre, total, z, intensidad, separacion };
        self.version.fetch_add(1, Relaxed);
    }
}

/// Reparte los índices 0..n en un orden que cubre todo el rango desde el principio.
pub fn salteado(n: usize) -> Vec<usize> {
    let mut paso = ((n as f64 * 0.618_034) as usize).max(1);
    let mcd = |mut a: usize, mut b: usize| {
        while b != 0 {
            (a, b) = (b, a % b);
        }
        a
    };
    while mcd(paso, n.max(1)) != 1 {
        paso += 1;
    }
    (0..n).map(|i| i * paso % n).collect()
}

/// Hilos de lectura: se deja uno libre para la interfaz.
pub fn hilos() -> usize {
    std::thread::available_parallelism().map_or(4, |n| n.get()).saturating_sub(1).clamp(1, 7)
}
