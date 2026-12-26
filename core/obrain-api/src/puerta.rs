//! **Las tres herramientas de la puerta de Aetheris**, en el núcleo
//! (ADR-0038, «Qué hay que construir»; ADR-0039, paso 3).
//!
//! La puerta todavía no existe como programa: esto es lo que ese programa
//! llamará, y lo que decide qué puede salir. Cada función trabaja sobre un
//! [`Store`] abierto para leer ([`crate::lectura::abrir_para_leer`] y
//! [`obrain_core::Lectura::leer`]) y nunca mira el PIN ni la ventana: por la
//! puerta no mira JP (ADR-0038, ajuste 3). Lo que no es normal, publicado en
//! su versión actual, con ruta vigente, identidad confirmada y sin texto igual
//! al de algo protegido no entra en ninguna lista, ni cuenta: es
//! [`Elegibles::SoloNormal`], aplicado dentro de cada consulta antes de cortar.
//!
//! - [`localizar`] devuelve [`Ubicacion`]es: **un tipo sin ningún campo donde
//!   quepa texto de un documento** (B4, como el `Signal` de ADR-0006). Es lo
//!   único que Aetheris enseñaría a un modelo remoto. La ruta va relativa a su
//!   biblioteca (ajuste 4). Encuentra por el texto, como [`leer`], y también
//!   por el nombre, la carpeta y las colecciones (rama `nombre`, ADR-0043).
//! - [`leer`] devuelve pasajes de lo normal, cada uno con su documento, el
//!   método que lo encontró y dos fechas (B7, ajuste 8).
//! - [`documento`] devuelve la ficha de un documento normal, o
//!   [`NoSale::FueraDeLaPuerta`], **lo mismo** para uno sensible, de bóveda, sin
//!   clasificar, en la papelera o inventado (ajuste 2). La ficha no trae
//!   identificadores de aserción ni nada corregible, ni las relaciones
//!   inferidas (`version_of`, `occurred_during`): la versión `1` del contrato
//!   las deja fuera (ADR-0039, condición 2), y meterlas ahora que se
//!   reconcilian sube esa versión. Tampoco el nombre de un relacionado que
//!   no pueda salir.
//!
//! - En la cuarta posición del ajuste entra además lo sensible que se puede dar
//!   **con sus números tachados** (ADR-0048): se busca en la [`Vitrina`], hecha
//!   sobre el texto ya tachado, nunca en el índice de Brain. Los nombres, las
//!   rutas y las colecciones salen tachados en todas las posiciones, también los
//!   de lo normal: un NIE en el nombre de un archivo no lo hace sensible. Todo
//!   lo que se tachó va con `tachado`.
//!
//! Cada respuesta lleva [`AVISO`] (o [`AVISO_TACHADO`] en la cuarta posición), el
//! mismo para cualquier consulta: un aviso que dependiera de la pregunta ya diría
//! algo de lo protegido (ajuste 1).
//!
//! Antes de mirar nada, cada herramienta lee el [ajuste](Posicion) en la misma
//! lectura y, si no la deja, contesta [`NoSale::Apagada`] (ADR-0039, paso 4).
//! Está en el núcleo y no en el programa de la puerta para que no haya una
//! forma de llamar a una herramienta saltándoselo.

use crate::colecciones;
use crate::vitrina::Vitrina;
use obrain_core::rusqlite::{OptionalExtension, named_params};
use obrain_core::{Elegibles, EntityId, Store, TimePoint};
use obrain_embed::embedder::{Embedder, ModelId, Role};
use obrain_embed::fuse::{Ranking, rrf};
use obrain_guard::soltable;
use obrain_guard::tachado::{self, tachar_nombre};
use std::cell::RefCell;

/// El aviso fijo de cada respuesta (ADR-0038, ajuste 1). No cambia con la
/// consulta ni con lo que haya en la base.
pub const AVISO: &str = "La puerta de Brain sólo consulta lo normal ya clasificado. No consulta \
lo sensible, lo de bóveda ni lo que está sin clasificar: puede haber más en Brain.";

/// El aviso fijo de la cuarta posición (ADR-0048).
pub const AVISO_TACHADO: &str = "La puerta de Brain consulta lo normal ya clasificado y, con sus \
números tachados, lo que sólo está protegido por ellos y lo que el usuario liberó. No consulta lo \
demás sensible, lo de bóveda ni lo que está sin clasificar: puede haber más en Brain.";

/// Cuántos resultados como mucho pide una llamada, aunque pida más.
pub const LIMITE_MAXIMO: usize = 50;

/// Pasajes por documento en [`leer`].
const PASAJES_POR_DOCUMENTO: usize = 2;

/// Un documento localizado. **Ningún campo lleva texto del documento**: sólo
/// lo que dice dónde está y por qué salió. Una prueba recorre su
/// serialización.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Ubicacion {
    pub id: String,
    /// El nombre del archivo.
    pub nombre: String,
    /// El nombre de la carpeta de la biblioteca, no su ruta.
    pub biblioteca: String,
    /// La ruta dentro de la biblioteca, con `/`.
    pub ruta: String,
    /// La carpeta dentro de la biblioteca, con `/`; vacía en la raíz.
    pub carpeta: String,
    /// La fecha de modificación que Brain observó en el disco, en ms.
    pub modificado_ms: Option<i64>,
    pub bytes: Option<u64>,
    /// Los nombres de las colecciones donde lo metió JP.
    pub colecciones: Vec<String>,
    /// La rama por la que salió (`bm25`, `knn` o `nombre`) y su puesto en
    /// ella.
    pub ramas: Vec<(String, usize)>,
    /// Si algo de este documento va tachado: su texto, porque es sensible, o
    /// su nombre.
    pub tachado: bool,
}

/// La respuesta de [`localizar`].
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Localizado {
    pub resultados: Vec<Ubicacion>,
    /// Si la búsqueda por significado corrió; sin modelo, sólo léxica.
    pub semantica: bool,
    pub aviso: &'static str,
}

/// Un pasaje literal de un documento normal.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Pasaje {
    pub documento: String,
    pub nombre: String,
    pub texto: String,
    /// Qué lo encontró: `bm25` (las palabras) o `knn` (el significado).
    pub metodo: &'static str,
    /// Cuándo leyó Brain esta versión del archivo, en ms.
    pub leido_ms: Option<i64>,
    /// La fecha de modificación que Brain observó en el disco, en ms.
    pub modificado_ms: Option<i64>,
    /// Si el documento es sensible y su texto lleva los números tachados.
    pub tachado: bool,
}

/// La respuesta de [`leer`].
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Leido {
    pub pasajes: Vec<Pasaje>,
    pub semantica: bool,
    pub aviso: &'static str,
}

/// La ficha de un documento normal.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Ficha {
    pub id: String,
    pub nombre: String,
    pub biblioteca: String,
    pub ruta: String,
    /// La ruta completa, para abrir el archivo. Sólo aquí, nunca en
    /// [`Ubicacion`] (ajuste 4).
    pub ruta_completa: String,
    pub modificado_ms: Option<i64>,
    pub bytes: Option<u64>,
    pub colecciones: Vec<String>,
    /// La fecha de caducidad que Brain cree que tiene, con su procedencia.
    pub vence: Option<Afirmacion>,
    pub relaciones: Vec<Relacion>,
    /// Como en [`Ubicacion`].
    pub tachado: bool,
    pub aviso: &'static str,
}

/// Una afirmación con su procedencia, sin identificador ni evidencia.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Afirmacion {
    pub valor: String,
    pub metodo: String,
    pub fuente: String,
    pub confianza: f64,
}

/// Una relación determinista con algo que también puede salir.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Relacion {
    /// `carpeta`, `copia_de` o `dentro_de`.
    pub tipo: &'static str,
    /// El documento relacionado; vacío para una carpeta.
    pub id: String,
    pub nombre: String,
    /// Su ruta dentro de la biblioteca.
    pub ruta: String,
}

/// Por qué una herramienta no da lo pedido sin que sea un fallo. La puerta lo
/// sirve como `no_disponible` con su [`motivo`](NoSale::motivo).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoSale {
    /// El ajuste no deja usar esta herramienta: la puerta está apagada o, para
    /// [`leer`] y [`documento`], en «sólo localizar» (ADR-0038, ajuste 5).
    Apagada,
    /// La única respuesta de [`documento`] para todo lo que no es un documento
    /// normal y publicado: no dice cuál de los casos es (ajuste 2).
    FueraDeLaPuerta,
}

impl NoSale {
    pub fn motivo(self) -> &'static str {
        match self {
            NoSale::Apagada => "apagada",
            NoSale::FueraDeLaPuerta => "fuera_de_la_puerta",
        }
    }
}

impl std::fmt::Display for NoSale {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.motivo())
    }
}

impl std::error::Error for NoSale {}

/// **El ajuste de la puerta**, con sus cuatro posiciones (ADR-0038, B2 y ajuste
/// 5; ADR-0048, punto 5). De fábrica, apagada.
///
/// Se guarda en la tabla `seguridad`, dentro de la base cifrada, junto al PIN:
/// es un control, no conocimiento, y por eso no va al log de aserciones (ver
/// [`crate::seguridad::migrate`]). La puerta lo lee con su apertura de sólo
/// lectura, dentro de la misma lectura que contesta, así que no hay forma de
/// que una respuesta mezcle un ajuste y datos de momentos distintos. Sólo la
/// ventana lo escribe ([`crate::Brain::set_gate_position`]); la puerta no
/// tiene con qué.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum Posicion {
    /// Ninguna herramienta contesta.
    Apagada,
    /// Sólo [`localizar`]: nombres y rutas, ningún texto.
    SoloLocalizar,
    /// Las tres: también pasajes y fichas de lo normal.
    LocalizarYLeer,
    /// Las tres, y además lo sensible que sale con sus números tachados.
    LocalizarYLeerTachado,
}

impl Posicion {
    /// La clave en la tabla `seguridad`.
    pub const CLAVE: &'static str = "puerta_de_aetheris";

    pub fn as_str(self) -> &'static str {
        match self {
            Posicion::Apagada => "apagada",
            Posicion::SoloLocalizar => "solo_localizar",
            Posicion::LocalizarYLeer => "localizar_y_leer",
            Posicion::LocalizarYLeerTachado => "localizar_y_leer_tachado",
        }
    }

    /// La posición que dice este texto, o `None` si no es ninguna.
    pub fn desde(texto: &str) -> Option<Self> {
        [
            Posicion::Apagada,
            Posicion::SoloLocalizar,
            Posicion::LocalizarYLeer,
            Posicion::LocalizarYLeerTachado,
        ]
        .into_iter()
        .find(|p| p.as_str() == texto)
    }

    /// ¿Deja salir lo sensible con sus números tachados?
    fn con_tachado(self) -> bool {
        self == Posicion::LocalizarYLeerTachado
    }

    fn aviso(self) -> &'static str {
        if self.con_tachado() {
            AVISO_TACHADO
        } else {
            AVISO
        }
    }

    /// `Ok` si esta posición deja contestar a `herramienta`.
    fn deja(self, herramienta: Herramienta) -> Result<(), NoSale> {
        let minima = match herramienta {
            Herramienta::Localizar => Posicion::SoloLocalizar,
            Herramienta::Leer | Herramienta::Documento => Posicion::LocalizarYLeer,
        };
        if self >= minima {
            Ok(())
        } else {
            Err(NoSale::Apagada)
        }
    }
}

#[derive(Debug, Clone, Copy)]
enum Herramienta {
    Localizar,
    Leer,
    Documento,
}

/// La posición guardada. **Sin ajuste, o con uno que no se entiende, la
/// puerta está apagada**: un valor que no es ninguna posición no puede abrir
/// nada, venga de un error o de una versión que no es ésta.
pub fn posicion(store: &Store) -> crate::Result<Posicion> {
    Ok(
        crate::seguridad::leer_ajuste(store.conn(), Posicion::CLAVE)?
            .and_then(|v| Posicion::desde(&v))
            .unwrap_or(Posicion::Apagada),
    )
}

/// Escribe la posición. Sólo [`crate::Brain::set_gate_position`], que decide
/// cuándo hace falta el PIN, la llama.
pub(crate) fn poner_posicion(store: &Store, p: Posicion) -> crate::Result<()> {
    crate::seguridad::poner_ajuste(store.conn(), Posicion::CLAVE, p.as_str())?;
    Ok(())
}

/// Un resultado de búsqueda antes de vestirlo: documento, ruta y por dónde
/// salió.
struct Encontrado {
    entity: EntityId,
    path: String,
    ramas: Vec<(String, usize)>,
    chunk: Option<i64>,
    /// Si salió de la [`Vitrina`]: su `chunk` es de ella.
    tachado: bool,
}

/// El vector de la consulta, calculado una vez para los dos índices.
struct UnaVez<'a> {
    modelo: &'a dyn Embedder,
    hecho: RefCell<Option<Vec<Vec<f32>>>>,
}

impl Embedder for UnaVez<'_> {
    fn model(&self) -> ModelId {
        self.modelo.model()
    }
    fn embed(&self, textos: &[&str], para: Role) -> obrain_embed::Result<Vec<Vec<f32>>> {
        if let Some(v) = &*self.hecho.borrow() {
            return Ok(v.clone());
        }
        let v = self.modelo.embed(textos, para)?;
        *self.hecho.borrow_mut() = Some(v.clone());
        Ok(v)
    }
}

/// [`buscar`] en lo normal y en la vitrina a la vez.
///
/// Cada rama se junta antes de fundir. Los cosenos son comparables —es el
/// mismo modelo— y se ordenan juntos. Los BM25 no, porque dependen de cada
/// índice: van alternados por puesto, y lo que tiene todas las palabras siempre
/// por delante de lo que sólo tiene algunas.
fn buscar_en_los_dos(
    store: &Store,
    vitrina: &Vitrina,
    embedder: Option<&dyn Embedder>,
    consulta: &str,
    limite: usize,
    at: TimePoint,
) -> crate::Result<(Vec<Encontrado>, bool)> {
    const N: usize = obrain_embed::search::CANDIDATES;
    let fuentes = [
        (store, Elegibles::SoloNormal, false),
        (&vitrina.store, Elegibles::Ventana, true),
    ];
    let mut lexicos: Vec<((bool, usize, bool), EntityId, String)> = Vec::new();
    let mut vecinos: Vec<(obrain_embed::Hit, bool)> = Vec::new();
    let una = embedder.map(|modelo| UnaVez {
        modelo,
        hecho: RefCell::new(None),
    });
    for (s, elegibles, tachado) in fuentes {
        let (hits, parcial) =
            obrain_extract::search::search_eligible_mode(s, consulta, N, at, None, elegibles)?;
        for (i, h) in hits.into_iter().enumerate() {
            lexicos.push(((parcial, i, tachado), h.entity, h.path));
        }
        if let Some(e) = &una {
            let hits =
                obrain_embed::search::semantic_eligible(s, e, consulta, N, at, None, elegibles)?;
            vecinos.extend(hits.into_iter().map(|h| (h, tachado)));
        }
    }
    // Con algo exacto en cualquiera de los dos, lo parcial del otro sobra: es
    // lo que hace la búsqueda en un solo índice.
    if lexicos.iter().any(|((parcial, _, _), _, _)| !parcial) {
        lexicos.retain(|((parcial, _, _), _, _)| !parcial);
    }
    lexicos.sort_by_key(|(orden, _, _)| *orden);
    vecinos.sort_by(|(a, _), (b, _)| b.score.total_cmp(&a.score));
    lexicos.truncate(N);
    vecinos.truncate(N);

    let ramas = [
        Ranking {
            name: "bm25",
            items: lexicos.iter().map(|(_, e, _)| e.clone()).collect(),
        },
        Ranking {
            name: "knn",
            items: vecinos.iter().map(|(h, _)| h.entity.clone()).collect(),
        },
    ];
    let fundidos = rrf(&ramas, limite)
        .into_iter()
        .filter_map(|f| {
            let vecino = vecinos.iter().find(|(h, _)| h.entity == f.item);
            let path = vecino.map(|(h, _)| h.path.clone()).or_else(|| {
                lexicos
                    .iter()
                    .find(|(_, e, _)| *e == f.item)
                    .map(|(_, _, p)| p.clone())
            })?;
            Some(Encontrado {
                path,
                ramas: f.ranks,
                chunk: vecino.and_then(|(h, _)| h.chunk),
                tachado: vitrina.tiene(&f.item),
                entity: f.item,
            })
        })
        .collect();
    Ok((fundidos, una.is_some()))
}

/// Las dos ramas con `SoloNormal`; sin modelo, sólo la léxica.
fn buscar(
    store: &Store,
    vitrina: Option<&Vitrina>,
    embedder: Option<&dyn Embedder>,
    consulta: &str,
    limite: usize,
    at: TimePoint,
) -> crate::Result<(Vec<Encontrado>, bool)> {
    let limite = limite.min(LIMITE_MAXIMO);
    if let Some(v) = vitrina {
        return buscar_en_los_dos(store, v, embedder, consulta, limite, at);
    }
    Ok(match embedder {
        Some(e) => {
            let (fused, _, _) = obrain_embed::search::hybrid_eligible(
                store,
                e,
                consulta,
                limite,
                at,
                None,
                Elegibles::SoloNormal,
            )?;
            let v = fused
                .into_iter()
                .map(|h| Encontrado {
                    entity: h.entity,
                    path: h.path,
                    ramas: h.ranks,
                    chunk: h.chunk,
                    tachado: false,
                })
                .collect();
            (v, true)
        }
        None => {
            let v = obrain_extract::search_eligible(
                store,
                consulta,
                limite,
                at,
                None,
                Elegibles::SoloNormal,
            )?
            .into_iter()
            .enumerate()
            .map(|(i, h)| Encontrado {
                entity: h.entity,
                path: h.path,
                ramas: vec![("bm25".to_string(), i + 1)],
                chunk: None,
                tachado: false,
            })
            .collect();
            (v, false)
        }
    })
}

/// Dónde cae `path` dentro de las bibliotecas: el nombre de la biblioteca y
/// la ruta relativa, con `/`. `None` si no está en ninguna; entonces no sale,
/// porque no hay ruta relativa que dar y la completa no puede salir.
fn en_biblioteca(bibliotecas: &[String], path: &str) -> Option<(String, String)> {
    let normal = |p: &str| p.replace('\\', "/");
    let ruta = normal(path);
    bibliotecas
        .iter()
        .map(|b| normal(b).trim_end_matches('/').to_string())
        .filter(|b| !b.is_empty() && ruta.len() > b.len() + 1)
        .filter(|b| ruta.starts_with(b.as_str()) && ruta.as_bytes()[b.len()] == b'/')
        .max_by_key(String::len)
        .map(|b| {
            let nombre = b.rsplit('/').next().unwrap_or_default().to_string();
            (nombre, ruta[b.len() + 1..].to_string())
        })
}

fn bibliotecas(store: &Store, at: TimePoint) -> crate::Result<Vec<String>> {
    Ok(obrain_link::libraries(store, at)?
        .into_iter()
        .map(|(_, ruta)| ruta)
        .collect())
}

fn marca_de_tiempo(store: &Store, e: &EntityId, predicado: &str, at: TimePoint) -> Option<i64> {
    let a = store.resolve(e, predicado, at).ok()??;
    match a.object {
        obrain_core::Value::Timestamp(t) => Some(t),
        obrain_core::Value::Number(n) if n.is_finite() => Some(n as i64),
        _ => None,
    }
}

fn bytes(store: &Store, e: &EntityId, at: TimePoint) -> Option<u64> {
    let a = store.resolve(e, "file_size", at).ok()??;
    match a.object {
        obrain_core::Value::Number(n) if n.is_finite() && n >= 0.0 => Some(n as u64),
        _ => None,
    }
}

fn colecciones_de(store: &Store, e: &EntityId, at: TimePoint) -> crate::Result<Vec<String>> {
    Ok(colecciones::de(store, e, at)?
        .into_iter()
        .map(|p| tachar_nombre(&p.name))
        .collect())
}

/// El nombre de un documento, con los números que lleve tachados.
fn nombre_de(store: &Store, e: &EntityId, at: TimePoint) -> String {
    tachar_nombre(&obrain_link::label(store, e, at))
}

/// ¿Puede salir esta entidad en esta posición? `Some(true)` si sale tachada.
fn sale(
    store: &Store,
    posicion: Posicion,
    e: &EntityId,
    at: TimePoint,
) -> crate::Result<Option<bool>> {
    if puede_salir(store, e, at)? {
        return Ok(Some(false));
    }
    if posicion.con_tachado() && soltable::suelto(store, e, at)?.is_some() {
        return Ok(Some(true));
    }
    Ok(None)
}

/// La vitrina, si la posición la usa.
fn vitrina(
    store: &Store,
    posicion: Posicion,
    embedder: Option<&dyn Embedder>,
    at: TimePoint,
) -> crate::Result<Option<Vitrina>> {
    if !posicion.con_tachado() {
        return Ok(None);
    }
    Vitrina::armar(store, embedder.map(|e| e.model()), at).map(Some)
}

/// ¿Es normal esta entidad, y puede salir por la puerta? La misma condición que
/// filtra las búsquedas, sobre una sola entidad.
fn puede_salir(store: &Store, e: &EntityId, at: TimePoint) -> crate::Result<bool> {
    let sql = format!(
        "SELECT 1 FROM entities x WHERE x.id = :id AND {}",
        Elegibles::SoloNormal.sql("x.id")
    );
    Ok(store
        .conn()
        .query_row(
            &sql,
            named_params! {":id": e.as_str(), ":valid": at.valid, ":known": at.known},
            |_| Ok(()),
        )
        .optional()
        .map_err(obrain_core::Error::from)?
        .is_some())
}

/// Biblioteca, ruta relativa y carpeta relativa de `path`, tachadas.
fn ubicar(libs: &[String], path: &str) -> Option<(String, String, String)> {
    let (biblioteca, ruta) = en_biblioteca(libs, path)?;
    let (biblioteca, ruta) = (tachar_nombre(&biblioteca), tachar_nombre(&ruta));
    let carpeta = ruta
        .rsplit_once('/')
        .map(|(c, _)| c.to_string())
        .unwrap_or_default();
    Some((biblioteca, ruta, carpeta))
}

/// **`localizar`**: nombres y rutas de lo normal que casa con la consulta, sin
/// ningún texto de los documentos. Ver el módulo.
pub fn localizar(
    store: &Store,
    embedder: Option<&dyn Embedder>,
    consulta: &str,
    limite: usize,
    at: TimePoint,
) -> crate::Result<Result<Localizado, NoSale>> {
    let posicion = posicion(store)?;
    if let Err(no) = posicion.deja(Herramienta::Localizar) {
        return Ok(Err(no));
    }
    let vitrina = vitrina(store, posicion, embedder, at)?;
    let (encontrados, semantica) = buscar(store, vitrina.as_ref(), embedder, consulta, limite, at)?;
    let libs = bibliotecas(store, at)?;
    // Lo que sale por el texto, en su orden, y lo que sale por el nombre, la
    // carpeta o una colección (ADR-0043), fundidos con RRF como las otras dos
    // ramas: un documento que sale por las dos sube; a igual peso, primero el
    // del texto.
    let mut lista = encontrados;
    for (i, (entity, path)) in por_nombre(store, vitrina.as_ref(), &libs, consulta, limite, at)?
        .into_iter()
        .enumerate()
    {
        let rama = ("nombre".to_string(), i + 1);
        match lista.iter_mut().find(|x| x.entity == entity) {
            Some(x) => x.ramas.push(rama),
            None => lista.push(Encontrado {
                tachado: vitrina.as_ref().is_some_and(|v| v.tiene(&entity)),
                entity,
                path,
                ramas: vec![rama],
                chunk: None,
            }),
        }
    }
    let peso = |ramas: &[(String, usize)]| -> f64 {
        ramas.iter().map(|(_, p)| 1.0 / (RRF_K + *p as f64)).sum()
    };
    lista.sort_by(|a, b| peso(&b.ramas).total_cmp(&peso(&a.ramas)));
    lista.truncate(limite.min(LIMITE_MAXIMO));

    let mut resultados = Vec::with_capacity(lista.len());
    for Encontrado {
        entity,
        path,
        ramas,
        tachado,
        ..
    } in lista
    {
        let Some((biblioteca, ruta, carpeta)) = ubicar(&libs, &path) else {
            continue;
        };
        let nombre = nombre_de(store, &entity, at);
        resultados.push(Ubicacion {
            tachado: tachado || nombre != obrain_link::label(store, &entity, at),
            nombre,
            biblioteca,
            ruta,
            carpeta,
            modificado_ms: marca_de_tiempo(store, &entity, "modified_at", at),
            bytes: bytes(store, &entity, at),
            colecciones: colecciones_de(store, &entity, at)?,
            ramas,
            id: entity.0,
        });
    }
    Ok(Ok(Localizado {
        resultados,
        semantica,
        aviso: posicion.aviso(),
    }))
}

/// La constante de la fusión por rangos (RRF): la misma que usa la búsqueda
/// híbrida, para que la rama `nombre` pese como las otras.
const RRF_K: f64 = 60.0;

/// Palabras de una pregunta que no dicen qué se busca: si contaran, «¿dónde
/// está el documento…?» encontraría cualquier archivo con «documento» en la
/// ruta. Ya sin acentos.
const VACIAS: &str = "que donde esta estan este estos esto tengo tiene hay guarde guardado \
guardada guardados guardadas deje puse documento documentos archivo archivos coleccion colecciones \
carpeta carpetas del las los una uno unos unas para por con sobre mis mio mia todo todos todas algo \
alguna alguno algun como cual cuales mas muy sin brain busca buscar dame";

/// Las palabras de la consulta que buscan algo en un nombre: minúsculas, sin
/// acentos (el mismo `fold` que las reglas de clasificación y que FTS5), de
/// tres letras o más y sin las [`VACIAS`].
fn terminos(consulta: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for t in obrain_guard::rules::fold(consulta).split(|c: char| !c.is_alphanumeric()) {
        if t.chars().count() >= 3
            && !VACIAS.split_whitespace().any(|v| v == t)
            && !out.iter().any(|x| x == t)
        {
            out.push(t.to_string());
        }
    }
    out
}

/// ¿Nombra `palabra` (de un nombre, una carpeta o una colección) el término?
/// Por el principio de la palabra, y sin la `s` del plural en términos de
/// más de cuatro letras: «nóminas» encuentra `nomina-2026-10.txt`, «japón»
/// encuentra `itinerario-japon.txt`.
fn casa(termino: &str, palabra: &str) -> bool {
    palabra.starts_with(termino)
        || (termino.chars().count() > 4
            && termino.ends_with('s')
            && palabra.starts_with(&termino[..termino.len() - 1]))
}

/// **La rama `nombre` de [`localizar`]** (ADR-0043): los documentos que
/// pueden salir cuyo nombre, carpeta (la ruta dentro de la biblioteca) o
/// colecciones contienen alguna palabra de la consulta, de más a menos
/// palabras, hasta `limite`. Mira sólo lo que [`Elegibles::SoloNormal`] deja,
/// dentro de la misma consulta: el nombre de una carpeta o una colección de
/// algo protegido nunca hace salir nada, ni cuenta. Nada de esto lee texto de
/// un documento: es lo mismo que la [`Ubicacion`] ya enseña.
fn por_nombre(
    store: &Store,
    vitrina: Option<&Vitrina>,
    libs: &[String],
    consulta: &str,
    limite: usize,
    at: TimePoint,
) -> crate::Result<Vec<(EntityId, String)>> {
    let terminos = terminos(consulta);
    if terminos.is_empty() || limite == 0 {
        return Ok(Vec::new());
    }
    let sql = format!(
        "SELECT x.id, {ruta} FROM entities x WHERE {elegible}",
        ruta = obrain_core::elegibilidad::ruta_vigente_sql("x.id"),
        elegible = Elegibles::SoloNormal.sql("x.id"),
    );
    let mut filas: Vec<(String, String)> = {
        let mut stmt = store
            .conn()
            .prepare(&sql)
            .map_err(obrain_core::Error::from)?;
        let filas = stmt
            .query_map(
                named_params! {":valid": at.valid, ":known": at.known},
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
            )
            .map_err(obrain_core::Error::from)?;
        filas
            .collect::<Result<_, _>>()
            .map_err(obrain_core::Error::from)?
    };
    // Lo tachado, con su ruta ya tachada: ni un número del nombre casa.
    filas.extend(
        vitrina
            .iter()
            .flat_map(|v| v.rutas.iter().map(|(e, p)| (e.0.clone(), p.clone()))),
    );
    let mut puntuados = Vec::new();
    for (id, path) in filas {
        let Some((_, ruta, _)) = ubicar(libs, &path) else {
            continue;
        };
        let e = EntityId(id);
        let mut donde = ruta.clone();
        for c in colecciones_de(store, &e, at)? {
            donde.push(' ');
            donde.push_str(&c);
        }
        let donde = obrain_guard::rules::fold(&donde);
        let palabras: Vec<&str> = donde
            .split(|c: char| !c.is_alphanumeric())
            .filter(|p| !p.is_empty())
            .collect();
        let n = terminos
            .iter()
            .filter(|t| palabras.iter().any(|p| casa(t, p)))
            .count();
        if n > 0 {
            puntuados.push((n, ruta, e, path));
        }
    }
    puntuados.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    puntuados.truncate(limite.min(LIMITE_MAXIMO));
    Ok(puntuados.into_iter().map(|(_, _, e, p)| (e, p)).collect())
}

/// Cuándo extrajo Brain el texto que hoy publica de esta entidad.
fn leido_ms(store: &Store, e: &EntityId) -> crate::Result<Option<i64>> {
    Ok(store
        .conn()
        .query_row(
            "SELECT extracted_at FROM extractions
              WHERE entity = ?1 AND chunker = ?2 AND chunker_ver = ?3 AND status = 'ok'",
            obrain_core::rusqlite::params![
                e.as_str(),
                obrain_extract::chunk::CHUNKER,
                obrain_extract::chunk::CHUNKER_VERSION
            ],
            |r| r.get(0),
        )
        .optional()
        .map_err(obrain_core::Error::from)?)
}

/// **`leer`**: pasajes literales de lo normal que casa con la consulta, cada
/// uno con su documento, su método y sus dos fechas. Ver el módulo.
pub fn leer(
    store: &Store,
    embedder: Option<&dyn Embedder>,
    consulta: &str,
    limite: usize,
    at: TimePoint,
) -> crate::Result<Result<Leido, NoSale>> {
    let posicion = posicion(store)?;
    if let Err(no) = posicion.deja(Herramienta::Leer) {
        return Ok(Err(no));
    }
    let vitrina = vitrina(store, posicion, embedder, at)?;
    let (encontrados, semantica) = buscar(store, vitrina.as_ref(), embedder, consulta, limite, at)?;
    let libs = bibliotecas(store, at)?;
    let mut pasajes = Vec::new();
    for f in encontrados {
        if en_biblioteca(&libs, &f.path).is_none() {
            continue;
        }
        // El texto de lo tachado sale de la vitrina, donde no hay otro.
        let textos = match (&vitrina, f.tachado) {
            (Some(v), true) => &v.store,
            _ => store,
        };
        let nombre = nombre_de(store, &f.entity, at);
        let leido = leido_ms(store, &f.entity)?;
        let modificado = marca_de_tiempo(store, &f.entity, "modified_at", at);
        // Primero lo que encuentran las palabras; después, si quedó hueco, el
        // fragmento que encontró el significado. Así cada pasaje dice de
        // verdad qué lo trajo.
        let lexicos = obrain_extract::search::passages_for(
            textos,
            &f.entity,
            consulta,
            None,
            PASAJES_POR_DOCUMENTO,
        )?;
        let todos = match f.chunk {
            Some(_) => obrain_extract::search::passages_for(
                textos,
                &f.entity,
                consulta,
                f.chunk,
                PASAJES_POR_DOCUMENTO,
            )?,
            None => lexicos.clone(),
        };
        // Lo normal también se tacha en la cuarta posición, que es la que deja
        // salir texto del equipo: `content` clasifica con reglas estrictas, y un
        // número mal leído o una contraseña apuntada a mano caben en un documento
        // normal. Se mira el texto entero, no el trozo.
        let entero = if posicion.con_tachado() && !f.tachado {
            match obrain_extract::index::document_text(store.conn(), &f.entity)? {
                // Y lo que dice ser de salud, una nómina, un extracto o una
                // identidad no se lee, aunque ningún número lo hiciera sensible.
                Some(t) if !tachado::frena(&t) => Some(t),
                _ => continue,
            }
        } else {
            None
        };
        let con_nombre_tachado = nombre != obrain_link::label(store, &f.entity, at);
        for mut p in todos {
            let mut tachado = f.tachado || con_nombre_tachado;
            if let Some(t) = &entero {
                let trozo = (t.get(p.span.0..p.span.1) == Some(p.text.as_str()))
                    .then(|| tachado::tachar_trozo(t, p.span.0..p.span.1))
                    .flatten();
                let Some(trozo) = trozo else { continue };
                tachado |= trozo != p.text;
                p.text = trozo;
            }
            let metodo = if lexicos.iter().any(|l| l.span == p.span) {
                "bm25"
            } else {
                "knn"
            };
            pasajes.push(Pasaje {
                documento: f.entity.0.clone(),
                nombre: nombre.clone(),
                texto: p.text,
                metodo,
                leido_ms: leido,
                modificado_ms: modificado,
                tachado,
            });
        }
    }
    Ok(Ok(Leido {
        pasajes,
        semantica,
        aviso: posicion.aviso(),
    }))
}

/// **Abrir desde Aetheris** (ADR-0041): la ruta completa de un documento que
/// la puerta podría servir, para que `obrain-app --abrir` o `--revelar` lo
/// abran. La ruta no sale de ese proceso: la usa y termina.
///
/// Las mismas reglas que [`documento`] para decidir qué es «servible»
/// (`SoloNormal`, una ruta vigente dentro de una biblioteca) y la misma
/// respuesta para todo lo demás, sin decir cuál de los casos es. Del ajuste
/// basta con que no esté apagada: abrir es un acto de JP, no una lectura de un
/// modelo, así que «sólo localizar» también deja.
///
/// Lo que sale tachado **no se abre por aquí** (ADR-0048): el original tiene los
/// números, es sensible y se abre desde la ventana, con su PIN si lo tiene.
pub fn ruta_para_abrir(
    store: &Store,
    id: &str,
    at: TimePoint,
) -> crate::Result<Result<String, NoSale>> {
    if let Err(no) = posicion(store)?.deja(Herramienta::Localizar) {
        return Ok(Err(no));
    }
    let e = EntityId(id.to_string());
    if !puede_salir(store, &e, at)? {
        return Ok(Err(NoSale::FueraDeLaPuerta));
    }
    let Some(ruta) = store
        .resolve(&e, "path_observed_at", at)?
        .and_then(|a| a.object.as_text().map(str::to_string))
    else {
        return Ok(Err(NoSale::FueraDeLaPuerta));
    };
    if ubicar(&bibliotecas(store, at)?, &ruta).is_none() {
        return Ok(Err(NoSale::FueraDeLaPuerta));
    }
    Ok(Ok(ruta))
}

/// **`documento`**: la ficha de un documento normal, o
/// [`NoSale::FueraDeLaPuerta`] para todo lo demás, sin decir qué es. Ver el
/// módulo.
pub fn documento(store: &Store, id: &str, at: TimePoint) -> crate::Result<Result<Ficha, NoSale>> {
    let posicion = posicion(store)?;
    if let Err(no) = posicion.deja(Herramienta::Documento) {
        return Ok(Err(no));
    }
    let e = EntityId(id.to_string());
    let Some(sensible) = sale(store, posicion, &e, at)? else {
        return Ok(Err(NoSale::FueraDeLaPuerta));
    };
    let libs = bibliotecas(store, at)?;
    let Some(ruta_completa) = store
        .resolve(&e, "path_observed_at", at)?
        .and_then(|a| a.object.as_text().map(str::to_string))
    else {
        return Ok(Err(NoSale::FueraDeLaPuerta));
    };
    let Some((biblioteca, ruta, _)) = ubicar(&libs, &ruta_completa) else {
        return Ok(Err(NoSale::FueraDeLaPuerta));
    };

    let vence = store.resolve(&e, "expires_on", at)?.and_then(|a| {
        let valor = match &a.object {
            obrain_core::Value::Text(t) => t.clone(),
            obrain_core::Value::Timestamp(t) => t.to_string(),
            _ => return None,
        };
        Some(Afirmacion {
            valor,
            metodo: a.method.as_str().to_string(),
            fuente: a.source.clone(),
            confianza: a.confidence,
        })
    });

    let mut relaciones = Vec::new();
    for (predicado, tipo) in [
        ("contained_by", "carpeta"),
        ("duplicate_of", "copia_de"),
        (obrain_core::PART_OF, "dentro_de"),
    ] {
        for a in store.query(Some(&e), Some(predicado), at)? {
            let Some(destino) = a.object.as_entity() else {
                continue;
            };
            if tipo == "carpeta" {
                let Some(ruta_carpeta) = store
                    .resolve(destino, "folder_path", at)?
                    .and_then(|f| f.object.as_text().map(str::to_string))
                else {
                    continue;
                };
                // Una carpeta fuera de las bibliotecas no tiene ruta relativa:
                // la raíz de la biblioteca misma se nombra sin ruta.
                let (nombre, ruta) = match en_biblioteca(&libs, &ruta_carpeta) {
                    Some((_, r)) => (r.rsplit('/').next().unwrap_or_default().to_string(), r),
                    None if libs.iter().any(|b| {
                        b.replace('\\', "/").trim_end_matches('/')
                            == ruta_carpeta.replace('\\', "/").trim_end_matches('/')
                    }) =>
                    {
                        (biblioteca.clone(), String::new())
                    }
                    None => continue,
                };
                relaciones.push(Relacion {
                    tipo,
                    id: String::new(),
                    nombre: tachar_nombre(&nombre),
                    ruta: tachar_nombre(&ruta),
                });
                continue;
            }
            // Un relacionado sólo se nombra si él también puede salir.
            if sale(store, posicion, destino, at)?.is_none() {
                continue;
            }
            let Some(ruta_destino) = store
                .resolve(destino, "path_observed_at", at)?
                .and_then(|p| p.object.as_text().map(str::to_string))
            else {
                continue;
            };
            let Some((_, ruta)) = en_biblioteca(&libs, &ruta_destino) else {
                continue;
            };
            if relaciones
                .iter()
                .any(|r: &Relacion| r.tipo == tipo && r.id == destino.0)
            {
                continue;
            }
            relaciones.push(Relacion {
                tipo,
                id: destino.0.clone(),
                nombre: nombre_de(store, destino, at),
                ruta: tachar_nombre(&ruta),
            });
        }
    }

    let ruta_tachada = tachar_nombre(&ruta_completa);
    Ok(Ok(Ficha {
        nombre: nombre_de(store, &e, at),
        biblioteca,
        ruta,
        tachado: sensible || ruta_tachada != ruta_completa,
        ruta_completa: ruta_tachada,
        modificado_ms: marca_de_tiempo(store, &e, "modified_at", at),
        bytes: bytes(store, &e, at),
        colecciones: colecciones_de(store, &e, at)?,
        vence,
        relaciones,
        aviso: posicion.aviso(),
        id: e.0,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cada_posicion_deja_sus_herramientas_y_ninguna_mas() {
        use Herramienta::*;
        let deja = |p: Posicion| [Localizar, Leer, Documento].map(|h| p.deja(h).is_ok());
        assert_eq!(deja(Posicion::Apagada), [false, false, false]);
        assert_eq!(deja(Posicion::SoloLocalizar), [true, false, false]);
        assert_eq!(deja(Posicion::LocalizarYLeer), [true, true, true]);
        assert_eq!(Posicion::Apagada.deja(Leer), Err(NoSale::Apagada));
    }

    #[test]
    fn la_posicion_se_escribe_y_se_lee_con_el_mismo_texto() {
        for p in [
            Posicion::Apagada,
            Posicion::SoloLocalizar,
            Posicion::LocalizarYLeer,
        ] {
            assert_eq!(Posicion::desde(p.as_str()), Some(p));
            // La ventana la recibe y la manda en JSON con el mismo texto.
            let json = serde_json::to_string(&p).unwrap();
            assert_eq!(json, format!("\"{}\"", p.as_str()));
            assert_eq!(serde_json::from_str::<Posicion>(&json).unwrap(), p);
        }
        assert_eq!(Posicion::desde("Apagada"), None);
        assert_eq!(NoSale::Apagada.motivo(), "apagada");
        assert_eq!(NoSale::FueraDeLaPuerta.motivo(), "fuera_de_la_puerta");
    }

    #[test]
    fn los_terminos_de_una_pregunta_y_como_casan() {
        assert_eq!(
            terminos("¿Dónde está mi última NÓMINA de Japón? ¿Dónde?"),
            ["ultima", "nomina", "japon"]
        );
        assert!(terminos("¿Dónde están los documentos?").is_empty());
        assert!(casa("nomina", "nomina"));
        assert!(casa("nominas", "nomina"), "el plural");
        assert!(casa("viaje", "viajes"), "el principio de la palabra");
        assert!(!casa("mes", "me"), "sin plural en palabras cortas");
        assert!(!casa("oporto", "deporte"));
    }

    #[test]
    fn la_ruta_relativa_es_la_de_la_biblioteca_mas_profunda() {
        let libs = vec![
            "C:\\Users\\ana\\Documentos".to_string(),
            "C:\\Users\\ana\\Documentos\\Trámites".to_string(),
        ];
        assert_eq!(
            en_biblioteca(
                &libs,
                "C:\\Users\\ana\\Documentos\\Trámites\\2026\\visa.pdf"
            ),
            Some(("Trámites".into(), "2026/visa.pdf".into()))
        );
        assert_eq!(
            en_biblioteca(&libs, "C:\\Users\\ana\\Documentos\\notas.txt"),
            Some(("Documentos".into(), "notas.txt".into()))
        );
        // Un prefijo de texto que no es una carpeta no cuenta.
        assert_eq!(
            en_biblioteca(&libs, "C:\\Users\\ana\\DocumentosViejos\\x.txt"),
            None
        );
        assert_eq!(en_biblioteca(&libs, "D:\\otra\\x.txt"), None);
    }
}
