//! **La vitrina**: lo sensible que puede salir, ya tachado, en una base en
//! memoria que vive lo que dura una llamada a la puerta (ADR-0048, punto 4).
//!
//! La puerta no puede buscar eso en la base de Brain: el índice de ahí tiene los
//! números, y preguntar por un IBAN diría en qué documento está. Así que en cada
//! llamada se calcula quién puede salir ([`obrain_guard::soltable`]), se tacha,
//! se parte y se indexa aquí, y se busca aquí con las mismas funciones de
//! siempre.
//!
//! No se guarda a propósito. Una lista escrita de lo que puede salir se queda
//! vieja en cuanto se marca una carpeta o cambian las reglas; ésta no puede. Lo
//! único que se reutiliza son los vectores, y sólo si su fragmento tachado es
//! exactamente el de hoy ([`obrain_embed::tachados`]).

use obrain_core::rusqlite::params;
use obrain_core::{EntityId, Method, NewAssertion, Store, TimePoint, Value};
use obrain_embed::ModelId;
use obrain_embed::embedder::Embedder;
use obrain_embed::index::Pending;
use obrain_embed::tachados::{self, Tachado};
use obrain_extract::chunk::{CHUNKER, CHUNKER_VERSION, chunk};
use obrain_guard::soltable::{self, Suelto};
use obrain_guard::tachado::tachar_nombre;

pub(crate) struct Vitrina {
    /// Sólo lo que puede salir: aquí no hay nada que filtrar.
    pub store: Store,
    /// Cada documento con su ruta, tachada.
    pub rutas: Vec<(EntityId, String)>,
}

impl Vitrina {
    pub fn armar(store: &Store, modelo: Option<ModelId>, at: TimePoint) -> crate::Result<Self> {
        let sueltos = soltable::sueltos(store, at)?;
        let vectores = match modelo {
            Some(m) => Some((m, tachados::guardados(store.conn(), m)?)),
            None => None,
        };
        let v = Store::open_in_memory()?;
        obrain_extract::index::migrate(v.conn())?;
        obrain_embed::index::migrate(v.conn())?;
        let mut rutas = Vec::with_capacity(sueltos.len());
        v.atomic_write(|v| -> crate::Result<()> {
            for s in &sueltos {
                let Some(path) = store
                    .resolve(&s.entity, "path_observed_at", at)?
                    .and_then(|a| a.object.as_text().map(tachar_nombre))
                else {
                    continue;
                };
                poner(v, s, &path, vectores.as_ref(), at)?;
                rutas.push((s.entity.clone(), path));
            }
            Ok(())
        })?;
        Ok(Vitrina { store: v, rutas })
    }

    pub fn tiene(&self, e: &EntityId) -> bool {
        self.rutas.iter().any(|(x, _)| x == e)
    }
}

fn poner(
    v: &Store,
    s: &Suelto,
    path: &str,
    vectores: Option<&(ModelId, tachados::Guardados)>,
    at: TimePoint,
) -> crate::Result<()> {
    let sql = |r: obrain_core::rusqlite::Result<usize>| r.map_err(obrain_core::Error::from);
    let e = s.entity.as_str();
    sql(v
        .conn()
        .execute("INSERT INTO entities (id, created_at) VALUES (?1, 0)", [e]))?;
    sql(v.conn().execute(
        "INSERT INTO content_publication (entity, state, origin) VALUES (?1, 'ready', 'index')",
        [e],
    ))?;
    v.assert(NewAssertion::new(
        s.entity.clone(),
        "path_observed_at",
        Value::Text(path.to_string()),
        Method::Deterministic,
        at.known.min(at.valid),
    ))?;
    for c in chunk(&s.texto) {
        sql(v.conn().execute(
            "INSERT INTO chunks
                 (entity, chunker, chunker_ver, ordinal, byte_start, byte_end, text)
             VALUES (?1,?2,?3,?4,?5,?6,?7)",
            params![
                e,
                CHUNKER,
                CHUNKER_VERSION,
                c.ordinal as i64,
                c.byte_start as i64,
                c.byte_end as i64,
                c.text
            ],
        ))?;
        let Some((modelo, guardados)) = vectores else {
            continue;
        };
        let id = v.conn().last_insert_rowid();
        if let Some(vec) = guardados.de(&s.entity, &c.text)? {
            let p = Pending {
                chunk: id,
                entity: s.entity.clone(),
                chunker: CHUNKER.to_string(),
                chunker_ver: CHUNKER_VERSION,
                text: String::new(),
            };
            obrain_embed::index::insert(v.conn(), &p, *modelo, &vec)?;
        }
    }
    Ok(())
}

/// Vectoriza lo que hoy puede salir tachado y olvida lo que ya no. Lo hace la
/// ventana al indexar y al liberar un documento; la puerta sólo los lee.
pub(crate) fn vectorizar(
    store: &Store,
    embedder: &dyn Embedder,
    at: TimePoint,
) -> crate::Result<usize> {
    let documentos: Vec<Tachado> = soltable::sueltos(store, at)?
        .into_iter()
        .map(|s| Tachado {
            fragmentos: chunk(&s.texto).into_iter().map(|c| c.text).collect(),
            entity: s.entity,
        })
        .collect();
    Ok(tachados::poner_al_dia(store, embedder, &documentos)?)
}
