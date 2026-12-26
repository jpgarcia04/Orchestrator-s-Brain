//! **Qué documentos sensibles pueden salir con sus números tachados**
//! ([ADR-0048](../../../docs/adr/0048-numeros-tachados-y-copia-sin-lo-reservado.md),
//! puntos 1 a 3).
//!
//! Hay dos caminos y ninguno cambia el nivel del documento, que en la ventana
//! sigue con su candado:
//!
//! - **Por números.** Es sensible y *todas* sus razones son números que se
//!   pueden tachar ([`NUMEROS`]).
//! - **Liberado.** El usuario dijo «dejar que la IA lo lea»
//!   ([`obrain_core::RELEASED_TO_AI`]), sea cual sea la razón. Nunca la bóveda.
//!
//! ## Nada de esto se guarda
//!
//! Las razones se calculan aquí **cada vez, sobre lo que la base dice ahora**.
//! El log sólo apunta la señal que ganó —un «nómina» con un IBAN puede estar
//! apuntado como `contenido:iban`—, y una lista guardada de «lo que puede
//! salir» se quedaría vieja justo cuando importa: al marcar una carpeta. Lo que
//! no se puede comprobar no sale.

use crate::rules::{self, fold};
use crate::{content, parent_dir, tachado, text_is_current};
use obrain_core::rusqlite::{OptionalExtension, named_params, params};
use obrain_core::{
    Elegibles, EntityId, Error, FolderMarks, Method, NewAssertion, PART_OF, RELEASED_TO_AI, Result,
    Sensitivity, Store, TimePoint, Value,
};
use obrain_extract::FileRow;

/// Las razones que se quitan tachando. Fuera quedan, a propósito, la zona MRZ
/// (es el pasaporte, no algo que lo menciona) y la Seguridad Social (sus
/// documentos son nóminas, vida laboral e informes médicos).
pub const NUMEROS: &[&str] = &[
    "contenido:iban",
    "contenido:dni-o-nie",
    "contenido:curp",
    "contenido:rfc",
    "contenido:clabe",
    "contenido:tarjeta-de-pago",
];

/// Por qué puede salir un documento sensible.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Porque {
    /// Sólo estaba protegido por números, y van tachados.
    Numeros,
    /// Lo liberó el usuario; sus números también van tachados.
    Liberado,
}

/// Un documento sensible que puede salir, **ya tachado**. No lleva el texto
/// original ni la ruta original: quien lo recibe no puede equivocarse de campo.
#[derive(Debug, Clone)]
pub struct Suelto {
    pub entity: EntityId,
    pub porque: Porque,
    /// El texto entero, con todos sus números tachados.
    pub texto: String,
}

/// Todo lo sensible que puede salir ahora.
pub fn sueltos(store: &Store, at: TimePoint) -> Result<Vec<Suelto>> {
    let marcas = store.folder_marks(at)?;
    let sql = format!(
        "SELECT x.id FROM entities x WHERE {} ORDER BY x.id",
        Elegibles::Protegido.sql("x.id")
    );
    let ids: Vec<EntityId> = {
        let mut stmt = store.conn().prepare(&sql)?;
        let filas = stmt.query_map(
            named_params! {":valid": at.valid, ":known": at.known},
            |r| r.get::<_, String>(0),
        )?;
        filas
            .map(|r| r.map(EntityId))
            .collect::<obrain_core::rusqlite::Result<_>>()?
    };
    let mut out = Vec::new();
    for e in ids {
        out.extend(evaluar(store, &e, at, &marcas)?);
    }
    Ok(out)
}

/// Este documento, si es sensible y puede salir ahora.
pub fn suelto(store: &Store, e: &EntityId, at: TimePoint) -> Result<Option<Suelto>> {
    if !es_candidato(store, e, at)? {
        return Ok(None);
    }
    evaluar(store, e, at, &store.folder_marks(at)?)
}

/// ¿Se le puede ofrecer al usuario liberarlo? Es sensible, no hay nada de
/// bóveda en él y sus números se pueden tachar todos.
pub fn liberable(store: &Store, e: &EntityId, at: TimePoint) -> Result<bool> {
    if !es_candidato(store, e, at)? {
        return Ok(false);
    }
    let Some(d) = leer(store, e, at)? else {
        return Ok(false);
    };
    Ok(!toca_boveda(store, &d, at)? && tachado::tachar(&d.texto).is_some())
}

/// **«Dejar que la IA lo lea»**, o quitarlo. Una aserción del usuario con su
/// alta y su baja, como una marca de carpeta (I4, I5).
pub fn liberar(store: &Store, e: &EntityId, si: bool, at: i64) -> Result<()> {
    let tp = TimePoint::at(at);
    if si && !liberable(store, e, tp)? {
        return Err(Error::InvalidMark(RELEASED_TO_AI.to_string()));
    }
    store.atomic_write(|s| {
        // Se retira la anterior aunque diga lo mismo: lo que cuenta es cuándo
        // se dijo, y una marca posterior pudo dejarla sin efecto.
        for a in s.query(Some(e), Some(RELEASED_TO_AI), tp)? {
            s.retract(&a.id, at)?;
        }
        if si {
            s.assert(
                NewAssertion::new(
                    e.clone(),
                    RELEASED_TO_AI,
                    Value::Text("tachado".into()),
                    Method::User,
                    at,
                )
                .source("user:liberar"),
            )?;
        }
        Ok(())
    })
}

fn es_candidato(store: &Store, e: &EntityId, at: TimePoint) -> Result<bool> {
    let sql = format!(
        "SELECT 1 FROM entities x WHERE x.id = :id AND {}",
        Elegibles::Protegido.sql("x.id")
    );
    Ok(store
        .conn()
        .query_row(
            &sql,
            named_params! {":id": e.as_str(), ":valid": at.valid, ":known": at.known},
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

/// Un documento leído de la base, para juzgarlo.
struct Leido {
    entity: EntityId,
    path: String,
    texto: String,
    text_hash: String,
}

/// `None` si no hay texto que juzgar o no es el de la versión observada.
fn leer(store: &Store, e: &EntityId, at: TimePoint) -> Result<Option<Leido>> {
    let texto_de = |p: &str| -> Result<Option<String>> {
        Ok(store
            .resolve(e, p, at)?
            .and_then(|a| a.object.as_text().map(str::to_string)))
    };
    let Some(path) = texto_de("path_observed_at")? else {
        return Ok(None);
    };
    let fila = FileRow {
        entity: e.clone(),
        path: path.clone(),
        size: 0,
        availability: String::new(),
        file_hash: texto_de("has_hash")?,
    };
    if !text_is_current(store, &fila)? {
        return Ok(None);
    }
    let (Some(texto), Some(text_hash)) = (
        obrain_extract::index::document_text(store.conn(), e)?,
        obrain_extract::index::indexed_text_hash(store.conn(), e)?,
    ) else {
        return Ok(None);
    };
    Ok((!texto.trim().is_empty()).then_some(Leido {
        entity: e.clone(),
        path,
        texto,
        text_hash,
    }))
}

fn evaluar(
    store: &Store,
    e: &EntityId,
    at: TimePoint,
    marcas: &FolderMarks,
) -> Result<Option<Suelto>> {
    let Some(d) = leer(store, e, at)? else {
        return Ok(None);
    };
    if toca_boveda(store, &d, at)? {
        return Ok(None);
    }
    let porque = if liberado(store, e, &d.path, at, marcas)? {
        Porque::Liberado
    } else if solo_numeros(&d.texto)
        && !lo_protege_su_sitio(store, e, &d.path, at, marcas)?
        && !dentro_hay_reservado(store, e, at, marcas)?
        && !copia_de_reservado(store, &d, at, marcas)?
    {
        Porque::Numeros
    } else {
        return Ok(None);
    };
    Ok(tachado::tachar(&d.texto).map(|texto| Suelto {
        entity: d.entity,
        porque,
        texto,
    }))
}

/// Algo de bóveda en él, en lo que lleva dentro o en otro con su mismo texto.
/// Es lo único que ni el usuario suelta desde aquí.
fn toca_boveda(store: &Store, d: &Leido, at: TimePoint) -> Result<bool> {
    let nombre = d.path.rsplit(['\\', '/']).next().unwrap_or(&d.path);
    if content::has_vault_signal(&d.texto)
        || rules::classify_name(nombre).is_some_and(|s| s.level == Sensitivity::Vault)
    {
        return Ok(true);
    }
    for a in store.pointing_at(&d.entity, Some(PART_OF), at)? {
        if store.sensitivity(&a.subject)? == Sensitivity::Vault {
            return Ok(true);
        }
    }
    for otra in copias(store, d)? {
        if store.sensitivity(&otra)? == Sensitivity::Vault {
            return Ok(true);
        }
    }
    Ok(false)
}

/// ¿Lo liberó el usuario, y es lo **último** que dijo de él? Marcarlo después,
/// a él o a una carpeta suya, lo vuelve a reservar.
fn liberado(
    store: &Store,
    e: &EntityId,
    path: &str,
    at: TimePoint,
    marcas: &FolderMarks,
) -> Result<bool> {
    let Some(a) = store
        .resolve(e, RELEASED_TO_AI, at)?
        .filter(|a| a.method == Method::User)
    else {
        return Ok(false);
    };
    let despues = |t: i64| t >= a.asserted_at;
    Ok(!marcas.covering(path).any(|m| despues(m.asserted_at))
        && !store
            .query(Some(e), Some("sensitivity_level"), at)?
            .iter()
            .any(|s| s.method == Method::User && despues(s.asserted_at)))
}

/// Las razones del texto: hay alguna, todas son números y nada frena.
fn solo_numeros(texto: &str) -> bool {
    let razones = content::sensitive_rules(texto);
    !razones.is_empty() && razones.iter().all(|r| NUMEROS.contains(r)) && !tachado::frena(texto)
}

/// Una razón que no está en el texto: el nombre, la carpeta o el usuario.
fn lo_protege_su_sitio(
    store: &Store,
    e: &EntityId,
    path: &str,
    at: TimePoint,
    marcas: &FolderMarks,
) -> Result<bool> {
    let nombre = path.rsplit(['\\', '/']).next().unwrap_or(path);
    // «Contrato» y «póliza» ceden, como al clasificar (ADR-0040): el texto se
    // leyó, y lo que trae son números que se tachan.
    let cuenta = |s: &rules::Signal| !rules::yields_to_content(s);
    if rules::classify_name(nombre).filter(cuenta).is_some()
        || parent_dir(path)
            .and_then(rules::classify_parent)
            .filter(cuenta)
            .is_some()
    {
        return Ok(true);
    }
    // El clasificador sólo mira la carpeta inmediata. Para soltar algo se mira
    // toda la ruta: `Médico/2026/escaneo_014.pdf` lo dice dos niveles arriba.
    let ruta = fold(path)
        .replace(['\\', '/'], "\n")
        .replace(['_', '-'], " ");
    if tachado::frena(&ruta)
        || ruta
            .lines()
            .any(|l| l.split_whitespace().any(|p| p == "salud"))
    {
        return Ok(true);
    }
    Ok(marcas.covering(path).next().is_some()
        || store
            .query(Some(e), Some("sensitivity_level"), at)?
            .iter()
            .any(|a| a.method == Method::User && a.object.as_text() != Some("normal")))
}

/// ¿Lleva dentro algo reservado? (ADR-0030: su texto está en éste.) Lo de
/// dentro que también es sólo números, o que el usuario liberó, no cuenta.
fn dentro_hay_reservado(
    store: &Store,
    e: &EntityId,
    at: TimePoint,
    marcas: &FolderMarks,
) -> Result<bool> {
    for a in store.pointing_at(e, Some(PART_OF), at)? {
        if store.sensitivity(&a.subject)? == Sensitivity::Normal {
            continue;
        }
        let Some(p) = leer(store, &a.subject, at)? else {
            return Ok(true);
        };
        let sale = liberado(store, &p.entity, &p.path, at, marcas)?
            || (solo_numeros(&p.texto)
                && !lo_protege_su_sitio(store, &p.entity, &p.path, at, marcas)?);
        if !sale {
            return Ok(true);
        }
    }
    Ok(false)
}

/// ¿Hay otro documento con el mismo texto que esté reservado? (ADR-0039,
/// condición 1.) El texto es el mismo, así que sólo puede reservarlo su sitio.
/// Lo de la papelera cuenta con la última ruta que tuvo.
fn copia_de_reservado(
    store: &Store,
    d: &Leido,
    at: TimePoint,
    marcas: &FolderMarks,
) -> Result<bool> {
    for otra in copias(store, d)? {
        if store.sensitivity(&otra)? == Sensitivity::Normal {
            continue;
        }
        let ultima: Option<String> = store
            .conn()
            .query_row(
                "SELECT object_text FROM assertions
                  WHERE subject = ?1 AND predicate = 'path_observed_at'
                    AND object_text IS NOT NULL
                  ORDER BY asserted_at DESC, id DESC LIMIT 1",
                [otra.as_str()],
                |r| r.get(0),
            )
            .optional()?;
        let Some(path) = ultima else {
            return Ok(true);
        };
        if !liberado(store, &otra, &path, at, marcas)?
            && lo_protege_su_sitio(store, &otra, &path, at, marcas)?
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Los demás documentos con el mismo texto extraído.
fn copias(store: &Store, d: &Leido) -> Result<Vec<EntityId>> {
    let mut stmt = store.conn().prepare(
        "SELECT entity FROM extractions
          WHERE text_hash = ?1 AND entity <> ?2 AND +status = 'ok' AND chars > 0",
    )?;
    let filas = stmt.query_map(params![d.text_hash, d.entity.as_str()], |r| {
        r.get::<_, String>(0)
    })?;
    Ok(filas
        .map(|r| r.map(EntityId))
        .collect::<obrain_core::rusqlite::Result<_>>()?)
}
