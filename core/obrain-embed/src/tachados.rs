//! **Los vectores del texto tachado** (ADR-0048, punto 4).
//!
//! Lo sensible que puede salir con sus números tachados se busca sobre el texto
//! tachado, también por significado. Sus vectores no pueden ser los de
//! [`crate::index`], que se hicieron con los números dentro.
//!
//! Van en su tabla y **no deciden nada**: quién puede salir se calcula en cada
//! llamada (`obrain_guard::soltable`), se vuelve a tachar y a partir, y de aquí
//! sólo se toma el vector cuyo fragmento tiene exactamente esa huella. Uno viejo
//! —de otra versión del archivo, de otras reglas de tachado, de algo que ya se
//! volvió a reservar— no casa con nada y no se usa. Si falta, ese documento se
//! encuentra sólo por palabras hasta la siguiente pasada.

use crate::Result;
use crate::embedder::{Embedder, ModelId, Role};
use crate::index::{a_blob, decode};
use obrain_core::rusqlite::{Connection, params};
use obrain_core::{EntityId, Store};
use obrain_guard::gate::{self, Capability, Runs};
use std::collections::{HashMap, HashSet};

/// La tabla. La crea [`crate::index::migrate`], junto a la otra.
pub(crate) const DDL: &str = r#"
CREATE TABLE IF NOT EXISTS vectores_tachados (
    entity    TEXT    NOT NULL REFERENCES entities(id),
    -- huella del fragmento YA TACHADO: sin ella, un vector viejo pasaría por
    -- el de hoy. El texto no se guarda.
    huella    TEXT    NOT NULL,
    model_id  TEXT    NOT NULL,
    model_ver INTEGER NOT NULL,
    dim       INTEGER NOT NULL,
    vec       BLOB    NOT NULL,
    PRIMARY KEY (entity, huella, model_id, model_ver)
);
"#;

/// Los fragmentos tachados de un documento.
pub struct Tachado {
    pub entity: EntityId,
    pub fragmentos: Vec<String>,
}

fn huella(fragmento: &str) -> String {
    obrain_extract::text::text_hash(fragmento)
}

/// Deja la tabla con los vectores de `documentos` y ninguno más. Devuelve
/// cuántos escribió.
pub fn poner_al_dia(
    store: &Store,
    embedder: &dyn Embedder,
    documentos: &[Tachado],
) -> Result<usize> {
    let model = embedder.model();
    let conn = store.conn();
    let quiere: HashSet<(String, String)> = documentos
        .iter()
        .flat_map(|d| d.fragmentos.iter().map(|f| (d.entity.0.clone(), huella(f))))
        .collect();
    let mut hay: HashSet<(String, String)> = HashSet::new();
    let filas: Vec<(String, String, String, i64)> = conn
        .prepare("SELECT entity, huella, model_id, model_ver FROM vectores_tachados")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
        .collect::<obrain_core::rusqlite::Result<_>>()?;
    for (e, h, m, v) in filas {
        let clave = (e, h);
        if !quiere.contains(&clave) {
            conn.execute(
                "DELETE FROM vectores_tachados WHERE entity = ?1 AND huella = ?2",
                params![clave.0, clave.1],
            )?;
        } else if m == model.id && v == model.version {
            hay.insert(clave);
        }
    }

    let mut faltan: Vec<(&EntityId, &str, String)> = Vec::new();
    for d in documentos {
        // La misma comprobación pegada a la invocación que en `embed_all`.
        if !gate::check(store, &d.entity, Capability::Embedder, Runs::Local)?.allowed() {
            continue;
        }
        for f in &d.fragmentos {
            let h = huella(f);
            if hay.insert((d.entity.0.clone(), h.clone())) {
                faltan.push((&d.entity, f, h));
            }
        }
    }
    let mut escritos = 0;
    for grupo in faltan.chunks(embedder.batch_size()) {
        let textos: Vec<&str> = grupo.iter().map(|(_, f, _)| *f).collect();
        for ((e, _, h), v) in grupo.iter().zip(embedder.embed(&textos, Role::Passage)?) {
            conn.execute(
                "INSERT OR REPLACE INTO vectores_tachados
                     (entity, huella, model_id, model_ver, dim, vec)
                 VALUES (?1,?2,?3,?4,?5,?6)",
                params![
                    e.as_str(),
                    h,
                    model.id,
                    model.version,
                    model.dim as i64,
                    a_blob(&v, model)?
                ],
            )?;
            escritos += 1;
        }
    }
    Ok(escritos)
}

/// Los vectores de un modelo, por documento y huella.
pub struct Guardados(HashMap<(String, String), Vec<u8>>, ModelId);

impl Guardados {
    /// El de este fragmento tachado, si se hizo con este mismo texto.
    pub fn de(&self, e: &EntityId, fragmento: &str) -> Result<Option<Vec<f32>>> {
        self.0
            .get(&(e.0.clone(), huella(fragmento)))
            .map(|b| decode(b, self.1.dim))
            .transpose()
    }
}

/// Lo que hay guardado. Una base que esta versión todavía no abrió con la
/// ventana no tiene la tabla: es lo mismo que no tener vectores.
pub fn guardados(conn: &Connection, model: ModelId) -> Result<Guardados> {
    let existe: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master
                        WHERE type = 'table' AND name = 'vectores_tachados')",
        [],
        |r| r.get(0),
    )?;
    let mut m = HashMap::new();
    if existe {
        let mut stmt = conn.prepare(
            "SELECT entity, huella, vec FROM vectores_tachados
              WHERE model_id = ?1 AND model_ver = ?2 AND dim = ?3",
        )?;
        let filas = stmt.query_map(params![model.id, model.version, model.dim as i64], |r| {
            Ok(((r.get(0)?, r.get(1)?), r.get(2)?))
        })?;
        for f in filas {
            let (k, v) = f?;
            m.insert(k, v);
        }
    }
    Ok(Guardados(m, model))
}
