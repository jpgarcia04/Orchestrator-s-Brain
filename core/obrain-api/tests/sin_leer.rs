//! «Sin leer» ([ADR-0044]) de punta a punta: `indexar` una carpeta con un
//! documento que se lee, uno con un formato que no se sabe leer, uno dañado y
//! una foto en la que el OCR no ve nada. Los tres últimos tienen que salir, con
//! su motivo, y dejar de salir cuando ya no están.
//!
//! [ADR-0044]: ../../../docs/adr/0044-lo-que-no-pude-leer.md

use obrain_api::{Brain, Motivo, indexar, sin_leer};
use obrain_core::{Store, TimePoint};
use obrain_ocr::Ocr;
use std::path::{Path, PathBuf};

/// Un reconocedor que no encuentra nada: la foto de un paisaje, o un escaneo
/// borroso.
struct Nada;

impl Ocr for Nada {
    fn engine(&self) -> String {
        "juguete/vacio".into()
    }
    fn image(&self, _bytes: &[u8]) -> Result<String, String> {
        Ok(String::new())
    }
}

/// La carpeta temporal se borra al salir, pase o falle el test.
struct Carpeta(PathBuf);

impl Drop for Carpeta {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn indexar(store: &mut Store, boveda: &Path) -> obrain_api::IndexReport {
    indexar::index_with(store, &[boveda.to_path_buf()], None, Some(&Nada)).unwrap()
}

fn motivos(store: &Store) -> Vec<(String, Motivo)> {
    sin_leer::list(store, TimePoint::at(obrain_scan::now_ms()))
        .unwrap()
        .into_iter()
        .map(|d| (d.label, d.motivo))
        .collect()
}

#[test]
fn lo_que_no_entro_en_la_busqueda_sale_con_su_motivo_y_se_va_cuando_ya_no_esta() {
    let d = Carpeta(std::env::temp_dir().join(format!("obrain-sin-leer-{}", std::process::id())));
    let _ = std::fs::remove_dir_all(&d.0);
    let boveda = d.0.join("Bóveda");
    std::fs::create_dir_all(boveda.join("Trámites")).unwrap();
    std::fs::write(
        boveda.join("Trámites/cita.txt"),
        "Cita en extranjería el 14 de enero de Ana Ruiz.",
    )
    .unwrap();
    std::fs::write(
        boveda.join("Trámites/carta.doc"),
        b"\xD0\xCF\x11\xE0 viejo Word",
    )
    .unwrap();
    // Un .docx que no es un ZIP: el extractor no puede con él.
    std::fs::write(boveda.join("Trámites/solicitud.docx"), b"esto no es un zip").unwrap();
    image::RgbImage::from_pixel(32, 20, image::Rgb([90, 140, 200]))
        .save(boveda.join("Trámites/IMG_0042.png"))
        .unwrap();

    let mut store = Store::open_in_memory().unwrap();
    let r = indexar(&mut store, &boveda);
    assert_eq!(
        r.unread, 3,
        "el informe cuenta lo que quedó sin leer: {r:?}"
    );

    let v = motivos(&store);
    assert_eq!(
        v,
        vec![
            ("solicitud.docx".to_string(), Motivo::Fallo),
            ("IMG_0042.png".to_string(), Motivo::FotoSinTexto),
            ("carta.doc".to_string(), Motivo::Formato),
        ],
        "de lo más urgente a lo menos, y sin el que sí se leyó"
    );
    let primero = sin_leer::list(&store, TimePoint::at(obrain_scan::now_ms()))
        .unwrap()
        .remove(0);
    assert_eq!(primero.folder.as_deref(), Some("Trámites"));
    assert!(primero.explicacion.contains("contraseña"));
    // Una extracción fallida no se publica: no sale en el explorador ni en la
    // búsqueda, y su ficha sigue cerrada. Aquí es el único sitio donde se ve.
    assert!(!primero.previewable);
    assert!(
        store
            .content_pending(&obrain_core::EntityId(primero.id.clone()))
            .unwrap()
    );

    // Lo que borras pasa a la papelera y deja de estar «sin leer».
    std::fs::remove_file(boveda.join("Trámites/solicitud.docx")).unwrap();
    let r = indexar(&mut store, &boveda);
    assert_eq!((r.trashed, r.unread), (1, 2), "{r:?}");

    // Y lo que arreglas (el mismo nombre, ahora con texto) se lee y se va.
    std::fs::remove_file(boveda.join("Trámites/carta.doc")).unwrap();
    std::fs::write(
        boveda.join("Trámites/carta.txt"),
        "Carta de la universidad.",
    )
    .unwrap();
    let r = indexar(&mut store, &boveda);
    assert_eq!(r.unread, 1, "{r:?}");
    // Lo mismo por la superficie que usa la app.
    let b = Brain::from_store(store);
    let v: Vec<_> = b
        .unread()
        .unwrap()
        .into_iter()
        .map(|d| (d.label, d.motivo))
        .collect();
    assert_eq!(v, vec![("IMG_0042.png".to_string(), Motivo::FotoSinTexto)]);
}
