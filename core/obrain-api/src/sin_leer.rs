//! **Lo que no pude leer** ([ADR-0044]): los documentos de tu bóveda que no
//! entraron en la búsqueda, y por qué.
//!
//! La extracción ya deja escrito cómo acabó cada archivo (`extraction_status`,
//! `availability`, el tamaño), y la vista previa lo dice de uno en uno. Pero
//! con cientos de documentos nadie abre cada ficha: un PDF con contraseña, un
//! escaneo en el que el OCR no vio nada o un archivo de OneDrive que sólo está
//! en la nube no salen al buscar, y nada avisaba. Esto los junta en una lista.
//!
//! Aquí no se abre ningún archivo ni se escribe nada: se lee el log. El orden
//! de las preguntas es el de la extracción (`obrain_extract::extract_all_with`),
//! para que el motivo que se enseña sea el que de verdad la paró, con una
//! excepción a propósito: si un documento ya tiene texto leído (`ok`), cuenta
//! como leído aunque después se haya ido a la nube, porque su texto sigue en el
//! índice y se encuentra.
//!
//! Lo que es texto de máquina (`minified`, `wordlist`) se deja fuera del
//! índice a propósito y no es un fallo: no sale aquí.
//!
//! [ADR-0044]: ../../../docs/adr/0044-lo-que-no-pude-leer.md

use obrain_core::{Store, TimePoint, Value};
use obrain_extract::{Format, MAX_FILE_BYTES};
use obrain_scan::Availability;
use std::collections::{HashMap, HashSet};

/// Por qué un documento no entró en la búsqueda.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Motivo {
    /// El extractor no pudo con él: dañado, con contraseña o cambió mientras
    /// se leía.
    Fallo,
    /// Un PDF o un documento que se abrió y no dio texto: casi siempre un
    /// escaneo en el que el OCR no encontró nada legible.
    EscaneoSinTexto,
    /// Los bytes están en la nube (OneDrive «sólo en línea») o fuera de línea:
    /// leerlo dispararía una descarga, así que no se toca.
    EnLaNube,
    /// La etiqueta de disponibilidad no se reconoce: ante la duda, no se abre.
    EstadoDesconocido,
    /// Más grande que [`MAX_FILE_BYTES`].
    DemasiadoGrande,
    /// Se leyó y no era texto, aunque lo pareciera por el nombre.
    NoEsTexto,
    /// Un formato que se sabe leer, local y de tamaño normal, pero aún sin leer: se leerá en la
    /// próxima pasada.
    Pendiente,
    /// Una foto en la que el OCR no encontró texto. Va aparte de los escaneos
    /// porque en una bóveda también hay fotos que no son documentos.
    FotoSinTexto,
    /// Un formato que todavía no se sabe leer (`.doc`, `.odt`, `.pages`…), o
    /// una foto en un equipo sin reconocedor de texto.
    Formato,
}

impl Motivo {
    pub fn as_str(self) -> &'static str {
        match self {
            Motivo::Fallo => "fallo",
            Motivo::EscaneoSinTexto => "escaneo_sin_texto",
            Motivo::EnLaNube => "en_la_nube",
            Motivo::EstadoDesconocido => "estado_desconocido",
            Motivo::DemasiadoGrande => "demasiado_grande",
            Motivo::NoEsTexto => "no_es_texto",
            Motivo::Pendiente => "pendiente",
            Motivo::FotoSinTexto => "foto_sin_texto",
            Motivo::Formato => "formato",
        }
    }

    /// Lo que se le dice a la persona: qué pasó y, si lo hay, qué puede hacer.
    pub fn explicacion(self) -> &'static str {
        match self {
            Motivo::Fallo => {
                "No pude abrirlo: puede estar dañado, protegido con contraseña o haber cambiado \
                 mientras lo leía. Se vuelve a intentar en cada actualización."
            }
            Motivo::EscaneoSinTexto => {
                "Lo abrí y no tenía texto: casi siempre es un escaneo, y el reconocedor de texto \
                 (OCR) de Windows no encontró nada legible. Un escaneo más nítido, o uno de una app \
                 que ya guarde el texto, se lee solo."
            }
            Motivo::EnLaNube => {
                "Está sólo en la nube (OneDrive «sólo en línea») o sin conexión: leerlo lo \
                 descargaría, así que no lo toco. Si quieres que lo lea, márcalo como «Mantener \
                 siempre en este dispositivo» y actualiza."
            }
            Motivo::EstadoDesconocido => {
                "No reconozco en qué estado lo tiene Windows, y ante la duda no lo abro."
            }
            Motivo::DemasiadoGrande => {
                "Pesa más de 32 MB y no lo leo, para que un archivo enorme no tape a los demás en \
                 la búsqueda."
            }
            Motivo::NoEsTexto => "Lo abrí y no era texto, aunque su nombre lo pareciera.",
            Motivo::Pendiente => "Todavía no lo he leído: se leerá en la próxima actualización.",
            Motivo::FotoSinTexto => {
                "Es una foto y el reconocedor de texto (OCR) no encontró nada que leer. Si es un \
                 documento, una foto más nítida y de frente, o escanearlo en PDF, suele bastar."
            }
            Motivo::Formato => {
                "Todavía no sé leer este formato. Si puedes, guárdalo como PDF o como .docx y lo \
                 leeré."
            }
        }
    }
}

/// Un documento que no entró en la búsqueda, listo para enseñarse.
#[derive(Debug, Clone, serde::Serialize)]
pub struct SinLeer {
    pub id: String,
    pub label: String,
    pub path: String,
    /// El nombre de la carpeta donde está.
    pub folder: Option<String>,
    pub sensitivity: &'static str,
    pub motivo: Motivo,
    pub explicacion: &'static str,
    /// ¿Se puede abrir su ficha? `false` para una extracción fallida, que no
    /// se publica (ver [`list`]).
    pub previewable: bool,
}

/// El motivo de un archivo, o `None` si se leyó (o se dejó fuera a propósito).
///
/// `status` es su `extraction_status` vigente, si lo tiene.
pub fn motivo(path: &str, size: u64, availability: &str, status: Option<&str>) -> Option<Motivo> {
    // Ya tiene texto en el índice: se encuentra, esté donde esté ahora.
    if status == Some("ok") {
        return None;
    }
    let Some(formato) = obrain_extract::format::detect(path) else {
        return Some(Motivo::Formato);
    };
    match Availability::parse(availability) {
        Some(a) if a.may_read_content() => {}
        Some(_) => return Some(Motivo::EnLaNube),
        None => return Some(Motivo::EstadoDesconocido),
    }
    if size > MAX_FILE_BYTES {
        return Some(Motivo::DemasiadoGrande);
    }
    match status {
        Some("failed") => Some(Motivo::Fallo),
        Some("empty") if formato == Format::Image => Some(Motivo::FotoSinTexto),
        Some("empty") => Some(Motivo::EscaneoSinTexto),
        Some("binary") => Some(Motivo::NoEsTexto),
        // Texto de máquina, fuera a propósito: no es un fallo.
        Some("minified") | Some("wordlist") => None,
        // Una foto sin reconocedor en este equipo es, a efectos prácticos, un
        // formato que no se sabe leer: lo mismo que decide la extracción.
        Some("unsupported") | None if formato == Format::Image => Some(Motivo::Formato),
        Some("unsupported") => Some(Motivo::Formato),
        _ => Some(Motivo::Pendiente),
    }
}

/// Todos los documentos de tu bóveda que no entraron en la búsqueda,
/// agrupados por motivo (los que más importan arriba) y por ruta.
///
/// Lo que está en la papelera no sale (ya no tiene ruta vigente), ni lo que
/// aún espera resolver su identidad o clasificarse en la pasada en curso: eso
/// no se enseña en ninguna parte hasta que se publica.
///
/// La excepción es lo que **falló**: una extracción fallida no se publica
/// nunca (no se pudo clasificar su contenido, así que se queda protegida), y
/// por eso no sale ni en el explorador ni en la búsqueda. Era invisible del
/// todo. Aquí sale con su nombre y su ruta, que son visibles por diseño, y
/// `previewable = false`: su ficha sigue cerrada.
pub fn list(store: &Store, at: TimePoint) -> obrain_core::Result<Vec<SinLeer>> {
    let sin_identidad: HashSet<_> = store
        .query(None, Some("identity_pending_path"), at)?
        .into_iter()
        .map(|a| a.subject)
        .collect();
    let sin_publicar = store.content_pending_set()?;
    let mut estados: HashMap<_, String> = HashMap::new();
    for a in store.query(None, Some("extraction_status"), at)? {
        if let Value::Text(t) = a.object {
            estados.entry(a.subject).or_insert(t);
        }
    }
    let mut out = Vec::new();
    for f in obrain_extract::load_files(store, at)? {
        if sin_identidad.contains(&f.entity) {
            continue;
        }
        let estado = estados.get(&f.entity).map(String::as_str);
        let publicado = !sin_publicar.contains(&f.entity);
        if !publicado && estado != Some("failed") {
            continue;
        }
        let Some(m) = motivo(&f.path, f.size, &f.availability, estado) else {
            continue;
        };
        let folder = match store.resolve(&f.entity, "contained_by", at)? {
            Some(a) => a
                .object
                .as_entity()
                .map(|c| obrain_link::label(store, c, at)),
            None => None,
        };
        out.push(SinLeer {
            id: f.entity.0.clone(),
            label: obrain_link::label(store, &f.entity, at),
            folder,
            sensitivity: store
                .sensitivity(&f.entity)
                .map(|s| s.as_str())
                .unwrap_or("vault"),
            motivo: m,
            explicacion: m.explicacion(),
            previewable: publicado,
            path: f.path,
        });
    }
    out.sort_by(|a, b| a.motivo.cmp(&b.motivo).then_with(|| a.path.cmp(&b.path)));
    Ok(out)
}

/// Cuántos hay, para el informe de indexar.
pub fn count(store: &Store, at: TimePoint) -> obrain_core::Result<usize> {
    Ok(list(store, at)?.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    const MB: u64 = 1024 * 1024;

    #[test]
    fn lo_leido_no_sale_aunque_se_haya_ido_a_la_nube() {
        assert_eq!(motivo("a.pdf", MB, "local", Some("ok")), None);
        assert_eq!(motivo("a.pdf", MB, "cloud_placeholder", Some("ok")), None);
    }

    #[test]
    fn cada_estado_tiene_su_motivo() {
        assert_eq!(
            motivo("a.pdf", MB, "local", Some("failed")),
            Some(Motivo::Fallo)
        );
        assert_eq!(
            motivo("a.pdf", MB, "local", Some("empty")),
            Some(Motivo::EscaneoSinTexto)
        );
        assert_eq!(
            motivo("foto.jpg", MB, "local", Some("empty")),
            Some(Motivo::FotoSinTexto)
        );
        assert_eq!(
            motivo("notas.txt", MB, "local", Some("binary")),
            Some(Motivo::NoEsTexto)
        );
        assert_eq!(
            motivo("a.pdf", MB, "cloud_dehydrated", None),
            Some(Motivo::EnLaNube)
        );
        assert_eq!(motivo("a.pdf", MB, "offline", None), Some(Motivo::EnLaNube));
        assert_eq!(
            motivo("a.pdf", MB, "¿?", None),
            Some(Motivo::EstadoDesconocido)
        );
        assert_eq!(
            motivo("a.pdf", 33 * MB, "local", None),
            Some(Motivo::DemasiadoGrande)
        );
        assert_eq!(motivo("a.pdf", MB, "local", None), Some(Motivo::Pendiente));
    }

    #[test]
    fn un_formato_que_no_se_lee_sale_aunque_este_en_la_nube() {
        // Leerlo no serviría de nada: lo que hay que decirle es el formato.
        assert_eq!(
            motivo("carta.doc", MB, "local", None),
            Some(Motivo::Formato)
        );
        assert_eq!(
            motivo("carta.odt", MB, "cloud_placeholder", None),
            Some(Motivo::Formato)
        );
    }

    #[test]
    fn una_foto_sin_reconocedor_es_un_formato() {
        assert_eq!(motivo("tie.jpg", MB, "local", None), Some(Motivo::Formato));
        assert_eq!(
            motivo("tie.jpg", MB, "local", Some("unsupported")),
            Some(Motivo::Formato)
        );
    }

    #[test]
    fn el_texto_de_maquina_no_es_un_fallo() {
        assert_eq!(motivo("app.js", MB, "local", Some("minified")), None);
        assert_eq!(motivo("claves.txt", MB, "local", Some("wordlist")), None);
    }

    #[test]
    fn los_motivos_se_ordenan_de_mas_a_menos_urgente() {
        assert!(Motivo::Fallo < Motivo::EscaneoSinTexto);
        assert!(Motivo::EnLaNube < Motivo::FotoSinTexto);
        assert!(Motivo::FotoSinTexto < Motivo::Formato);
    }
}
