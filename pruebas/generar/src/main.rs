//! Genera nubes de prueba: un terreno con edificios y árboles (LAS y LAZ) y una sala con dos
//! escaneos (E57). Coordenadas grandes, como en UTM.
use las::{point::Format, Builder, Color, Point, Transform, Vector, Writer};

struct Azar(u64);
impl Azar {
    fn f(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}

const ESTE: f64 = 500_000.0;
const NORTE: f64 = 7_200_000.0;

fn muestra(x: f64, y: f64, a: &mut Azar) -> (f64, [u8; 3], u8, u16) {
    let suelo = 100.0 + 6.0 * (x / 37.0).sin() * (y / 29.0).cos() + x * 0.03;
    for (bx, by, w, h, alto) in [(30.0, 30.0, 25.0, 18.0, 12.0), (90.0, 60.0, 40.0, 22.0, 20.0), (150.0, 100.0, 18.0, 30.0, 9.0), (60.0, 110.0, 30.0, 16.0, 7.0)] {
        if x >= bx && x < bx + w && y >= by && y < by + h {
            let cumbrera = 2.0 * (1.0 - ((y - by) / h - 0.5).abs() * 2.0);
            return (100.0 + 6.0 + alto + cumbrera, [190, 80 + (a.f() * 20.0) as u8, 60], 6, 30_000 + (a.f() * 4000.0) as u16);
        }
    }
    for k in 0..40 {
        let (cx, cy) = (((k * 47) % 200) as f64 + 3.0, ((k * 83) % 150) as f64 + 2.0);
        let d2 = (x - cx).powi(2) + (y - cy).powi(2);
        if d2 < 9.0 && a.f() < 0.8 {
            return (suelo + 2.0 + (9.0 - d2).sqrt() * (0.6 + a.f() * 0.8), [40, 110 + (a.f() * 60.0) as u8, 40], 5, 45_000 + (a.f() * 8000.0) as u16);
        }
    }
    let camino = (y - 80.0 - 10.0 * (x / 50.0).sin()).abs() < 4.0;
    let ruido = (a.f() * 30.0) as u8;
    if camino {
        (suelo + a.f() * 0.03, [110 + ruido, 110 + ruido, 115 + ruido], 11, 8_000 + (a.f() * 2000.0) as u16)
    } else {
        (suelo + a.f() * 0.08, [110 + ruido, 130 + ruido, 70], 2, 18_000 + (a.f() * 6000.0) as u16)
    }
}

fn terreno(ruta: &str, total: u64, formato: u8, escala_color: u16) -> Result<(), Box<dyn std::error::Error>> {
    let mut b = Builder::from((1, if formato >= 6 { 4 } else { 2 }));
    b.point_format = Format::new(formato)?;
    let t = |offset| Transform { scale: 0.001, offset };
    b.transforms = Vector { x: t(ESTE), y: t(NORTE), z: t(0.0) };
    let (b_color, b_gps) = (b.point_format.has_color, b.point_format.has_gps_time);
    let mut w = Writer::from_path(ruta, b.into_header()?)?;
    let columnas = ((total as f64 * 200.0 / 150.0).sqrt()) as u64;
    let filas = total.div_ceil(columnas);
    let mut a = Azar(12345);
    let mut n = 0;
    'fin: for f in 0..filas {
        for c in 0..columnas {
            if n == total {
                break 'fin;
            }
            let x = (c as f64 + a.f()) * 200.0 / columnas as f64;
            let y = (f as f64 + a.f()) * 150.0 / filas as f64;
            let (z, rgb, clase, intensidad) = muestra(x, y, &mut a);
            let mut p = Point { x: ESTE + x, y: NORTE + y, z, intensity: intensidad, ..Default::default() };
            p.classification = las::point::Classification::new(clase)?;
            p.return_number = 1;
            p.number_of_returns = 1;
            if p.color.is_none() && b_color {
                p.color = Some(Color { red: rgb[0] as u16 * escala_color, green: rgb[1] as u16 * escala_color, blue: rgb[2] as u16 * escala_color });
            }
            if b_gps {
                p.gps_time = Some(n as f64 * 1e-5);
            }
            w.write_point(p)?;
            n += 1;
        }
    }
    w.close()?;
    println!("{ruta}: {n} puntos");
    Ok(())
}

fn sala(ruta: &str, por_escaneo: usize) -> e57::Result<()> {
    use e57::*;
    let mut w = E57Writer::from_file(ruta, "prueba")?;
    let doble = |n| Record { name: n, data_type: RecordDataType::F64 };
    let byte = |n| Record { name: n, data_type: RecordDataType::U8 };
    let prototipo = vec![
        doble(RecordName::CartesianX),
        doble(RecordName::CartesianY),
        doble(RecordName::CartesianZ),
        byte(RecordName::ColorRed),
        byte(RecordName::ColorGreen),
        byte(RecordName::ColorBlue),
        Record { name: RecordName::Intensity, data_type: RecordDataType::U16 },
    ];
    let mut a = Azar(999);
    for (k, escaner) in [[2.0, 2.0, 1.5], [6.0, 4.0, 1.5]].into_iter().enumerate() {
        let mut pc = w.add_pointcloud(&format!("escaneo{k}"), prototipo.clone())?;
        pc.set_transform(Some(Transform {
            rotation: Quaternion { w: 1.0, x: 0.0, y: 0.0, z: 0.0 },
            translation: Translation { x: ESTE + escaner[0], y: NORTE + escaner[1], z: 50.0 + escaner[2] },
        }));
        for _ in 0..por_escaneo {
            // Una sala de 8 × 6 × 3 con una mesa.
            let cara = (a.f() * 7.0) as usize;
            let (u, v) = (a.f(), a.f());
            let (p, rgb): ([f64; 3], [u8; 3]) = match cara {
                0 => ([u * 8.0, v * 6.0, 0.0], [150, 110, 80]),
                1 => ([u * 8.0, 0.0, v * 3.0], [210, 205, 190]),
                2 => ([u * 8.0, 6.0, v * 3.0], [190, 200, 210]),
                3 => ([0.0, u * 6.0, v * 3.0], [200, 190, 180]),
                4 => ([8.0, u * 6.0, v * 3.0], if u > 0.3 && u < 0.6 && v < 0.7 { [90, 60, 40] } else { [180, 185, 175] }),
                5 => ([3.0 + u * 2.0, 2.3 + v * 1.4, 0.75], [60, 90, 160]),
                _ => ([u * 8.0, v * 6.0, 0.0], [150, 110, 80]),
            };
            let local = [p[0] - escaner[0], p[1] - escaner[1], p[2] - escaner[2]];
            let d = (local[0] * local[0] + local[1] * local[1] + local[2] * local[2]).sqrt();
            let intensidad = (60000.0 / (1.0 + d * 0.3)) as i64;
            pc.add_point(vec![
                RecordValue::Double(local[0]),
                RecordValue::Double(local[1]),
                RecordValue::Double(local[2]),
                RecordValue::Integer(rgb[0] as i64),
                RecordValue::Integer(rgb[1] as i64),
                RecordValue::Integer(rgb[2] as i64),
                RecordValue::Integer(intensidad),
            ])?;
        }
        pc.finalize()?;
    }
    w.finalize()?;
    println!("{ruta}: {} puntos", por_escaneo * 2);
    Ok(())
}

/// Recomprime un LAS 1.4 en trozos de tamaños distintos, como hace COPC.
fn variable(origen: &str, destino: &str) -> Result<(), Box<dyn std::error::Error>> {
    use std::io::{Seek, SeekFrom, Write};
    let d = std::fs::read(origen)?;
    let cabecera = u16::from_le_bytes([d[94], d[95]]) as usize;
    let puntos = u32::from_le_bytes(d[96..100].try_into()?) as usize;
    let largo = u16::from_le_bytes([d[105], d[106]]) as usize;
    let items = laz::LazItemRecordBuilder::default_for_point_format_id(d[104], 0)?;
    let vlr = laz::LazVlrBuilder::new(items).with_variable_chunk_size().build();
    let mut cuerpo = Vec::new();
    vlr.write_to(&mut cuerpo)?;
    let mut h = d[..cabecera].to_vec();
    h[96..100].copy_from_slice(&((cabecera + 54 + cuerpo.len()) as u32).to_le_bytes());
    h[100..104].copy_from_slice(&1u32.to_le_bytes());
    h[104] |= 0x80;
    let mut f = std::fs::File::create(destino)?;
    f.write_all(&h)?;
    let mut v = [0u8; 54];
    v[2..16].copy_from_slice(b"laszip encoded");
    v[18..20].copy_from_slice(&22204u16.to_le_bytes());
    v[20..22].copy_from_slice(&(cuerpo.len() as u16).to_le_bytes());
    f.write_all(&v)?;
    f.write_all(&cuerpo)?;
    f.seek(SeekFrom::End(0))?;
    let mut c = laz::LasZipCompressor::new(f, vlr)?;
    let mut a = Azar(7);
    let mut quedan = 0;
    let mut n = 0;
    for r in d[puntos..].chunks_exact(largo) {
        if quedan == 0 {
            if n > 0 {
                c.finish_current_chunk()?;
            }
            quedan = 1_000 + (a.f() * 90_000.0) as usize;
        }
        c.compress_one(r)?;
        quedan -= 1;
        n += 1;
    }
    c.done()?;
    println!("{destino}: {n} puntos");
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let destino = std::env::args().nth(1).expect("carpeta de destino");
    std::fs::create_dir_all(&destino)?;
    if std::env::args().nth(2).as_deref() == Some("extra") {
        terreno(&format!("{destino}/sincolor.las"), 500_000, 1, 0)?;
        terreno(&format!("{destino}/color8.las"), 500_000, 2, 1)?;
        terreno(&format!("{destino}/base.las"), 3_000_000, 6, 0)?;
        variable(&format!("{destino}/base.las"), &format!("{destino}/variable.laz"))?;
        std::fs::remove_file(format!("{destino}/base.las"))?;
        return Ok(());
    }
    terreno(&format!("{destino}/terreno.las"), 20_000_000, 3, 257)?;
    terreno(&format!("{destino}/terreno.laz"), 20_000_000, 3, 257)?;
    terreno(&format!("{destino}/terreno14.laz"), 3_000_000, 7, 257)?;
    sala(&format!("{destino}/sala.e57"), 4_000_000)?;
    std::fs::write(format!("{destino}/roto.laz"), b"LASF esto no es una nube")?;
    Ok(())
}
