//! Las tres herramientas de la puerta de Aetheris (ADR-0038, ADR-0039 paso
//! 3), de punta a punta: una biblioteca sintética se indexa como la indexa la
//! ventana, se marca una carpeta, se cierra, y la puerta la lee con su
//! apertura de sólo lectura.
//!
//! Sólo archivos inventados en carpetas temporales; ninguna prueba abre la
//! bóveda real.

use obrain_api::lectura::abrir_para_leer;
use obrain_api::puerta::{self, AVISO, NoSale, Posicion};
use obrain_api::seguridad::abrir_con;
use obrain_api::{Brain, indexar, marks};
use obrain_core::{EntityId, Lectura, Sensitivity, Store, TimePoint};
use obrain_keys::KdfParams;
use std::path::PathBuf;

const K: KdfParams = KdfParams::FAST_FOR_TESTS;

/// Una palabra que sólo está dentro del texto de un documento normal: nunca
/// en su nombre, en su ruta ni en una colección.
const SOLO_EN_EL_TEXTO: &str = "zanahoriológico";

const RECIBO: &str = "Recibo sintético de la academia: pagado en azafrán. La palabra \
zanahoriológico sólo aparece aquí dentro.";
const PASAPORTE: &str =
    "Pasaporte sintético de Ana Ruiz, número X0000000, con azafrán en el sello.";

struct Prueba {
    raiz: PathBuf,
}

impl Prueba {
    fn nueva(nombre: &str) -> Self {
        let raiz = std::env::temp_dir().join(format!(
            "obrain-puerta-{nombre}-{}-{}",
            std::process::id(),
            EntityId::new()
        ));
        std::fs::create_dir_all(raiz.join("Biblioteca Sintetica")).unwrap();
        Self { raiz }
    }
    fn biblioteca(&self) -> PathBuf {
        self.raiz.join("Biblioteca Sintetica")
    }
    fn db(&self) -> PathBuf {
        self.raiz.join("datos").join("brain.obrain")
    }
    fn archivo(&self, ruta: &str, texto: &str) {
        let p = self.biblioteca().join(ruta);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, texto).unwrap();
    }
    fn ruta(&self, ruta: &str) -> String {
        std::path::absolute(self.biblioteca().join(ruta))
            .unwrap()
            .to_string_lossy()
            .into_owned()
    }
}

impl Drop for Prueba {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.raiz);
    }
}

fn ahora() -> TimePoint {
    TimePoint::at(obrain_scan::now_ms())
}

/// La biblioteca de siempre, indexada, con `Identidad/` marcada como bóveda
/// y la puerta en «localizar y leer». `Tramites/copia.txt` es el pasaporte
/// otra vez, en una carpeta sin marcar.
fn preparar(p: &Prueba) -> Brain {
    let mut brain = preparar_con_la_puerta_de_fabrica(p);
    brain.set_gate_position(Posicion::LocalizarYLeer).unwrap();
    brain
}

/// Lo mismo, con la puerta como viene de fábrica.
fn preparar_con_la_puerta_de_fabrica(p: &Prueba) -> Brain {
    p.archivo("Normal/recibo.txt", RECIBO);
    p.archivo("Identidad/pasaporte.txt", PASAPORTE);
    p.archivo("Tramites/copia.txt", PASAPORTE);
    p.archivo(
        "Normal/informe.txt",
        "Informe sintético de la práctica, primera versión, sin especias.",
    );
    p.archivo(
        "Normal/informe_v2.txt",
        "Informe sintético de la práctica, segunda versión, también sin especias.",
    );
    std::fs::create_dir_all(p.db().parent().unwrap()).unwrap();
    let mut store = abrir_con(&p.db(), K).unwrap();
    Brain::initialize_store(&mut store).unwrap();
    let informe = indexar::index_with(&mut store, &[p.biblioteca()], None, None).unwrap();
    assert!(informe.errors.is_empty(), "{informe:?}");
    let mut brain = Brain::try_from_store(store).unwrap();
    brain.recovery_code().unwrap();
    brain.confirm_recovery_saved().unwrap();
    let carpeta = marks::folder_at(brain.store(), &p.ruta("Identidad"), ahora())
        .unwrap()
        .expect("la carpeta está en el log");
    brain
        .mark_folder(&carpeta, Some(Sensitivity::Vault))
        .unwrap();
    brain
}

fn id(store: &Store, p: &Prueba, ruta: &str) -> EntityId {
    store
        .find_subject_by_value("path_observed_at", &p.ruta(ruta), ahora())
        .unwrap()
        .unwrap_or_else(|| panic!("{ruta} no está en el log"))
}

/// Lo que hará la puerta en cada llamada: abrir, leer y soltar.
fn por_la_puerta<T>(p: &Prueba, f: impl FnOnce(&Store) -> obrain_api::Result<T>) -> T {
    let l: Lectura = abrir_para_leer(&p.db()).unwrap();
    let mut fuera = None;
    l.leer(|s| {
        fuera = Some(f(s).map_err(|e| obrain_core::Error::Corrupt(e.to_string()))?);
        Ok(())
    })
    .unwrap();
    fuera.unwrap()
}

#[test]
fn localizar_no_lleva_texto_ni_rutas_completas_ni_lo_protegido() {
    let p = Prueba::nueva("localizar");
    let brain = preparar(&p);
    let recibo = id(brain.store(), &p, "Normal/recibo.txt");
    drop(brain);

    let r = por_la_puerta(&p, |s| puerta::localizar(s, None, "azafrán", 10, ahora())).unwrap();
    let ids: Vec<&str> = r.resultados.iter().map(|u| u.id.as_str()).collect();
    assert_eq!(
        ids,
        [recibo.as_str()],
        "ni el pasaporte ni su copia sin marcar"
    );
    let u = &r.resultados[0];
    assert_eq!(u.nombre, "recibo.txt");
    assert_eq!(u.biblioteca, "Biblioteca Sintetica");
    assert_eq!(u.ruta, "Normal/recibo.txt");
    assert_eq!(u.carpeta, "Normal");
    assert!(u.modificado_ms.is_some() && u.bytes == Some(RECIBO.len() as u64));
    assert_eq!(u.ramas, [("bm25".to_string(), 1)]);
    assert_eq!(r.aviso, AVISO);

    // Buscando por la palabra que sólo está en el texto, sale el documento,
    // pero la palabra no viaja en la respuesta, ni la ruta de la biblioteca.
    let r = por_la_puerta(&p, |s| {
        puerta::localizar(s, None, SOLO_EN_EL_TEXTO, 10, ahora())
    })
    .unwrap();
    assert_eq!(r.resultados.len(), 1);
    let json = serde_json::to_string(&r).unwrap();
    assert!(!json.contains(SOLO_EN_EL_TEXTO), "{json}");
    assert!(!json.contains("pagado"), "{json}");
    let raiz = p.raiz.to_string_lossy().replace('\\', "/");
    assert!(!json.replace("\\\\", "/").contains(&raiz), "{json}");
}

/// ADR-0043: `localizar` también encuentra por el nombre, la carpeta y las
/// colecciones, aunque la palabra no esté en el texto; sólo entre lo que puede
/// salir, y sin cambiar `leer`.
#[test]
fn localizar_encuentra_por_nombre_carpeta_y_coleccion_solo_entre_lo_normal() {
    let p = Prueba::nueva("nombre");
    p.archivo(
        "Viajes/tarjeta-embarque-oporto.txt",
        "Vuelo sintético GV 2318, puerta B14, asiento 17C.",
    );
    p.archivo(
        "Viajes/hotel.txt",
        "Reserva sintética de dos noches con desayuno.",
    );
    // Lo protegido se llama igual: no puede salir ni contar.
    p.archivo(
        "Identidad/embarque-oporto-pasaporte.txt",
        "Copia sintética para el embarque, número X0000001.",
    );
    let mut brain = preparar(&p);
    let embarque = id(brain.store(), &p, "Viajes/tarjeta-embarque-oporto.txt");
    let hotel = id(brain.store(), &p, "Viajes/hotel.txt");
    let lisboa = EntityId(
        brain
            .create_collection("Escapada a Lisboa", "user@ui")
            .unwrap(),
    );
    brain
        .add_to_collection(&lisboa, std::slice::from_ref(&hotel), "user@ui")
        .unwrap();
    drop(brain);

    let ids = |r: &puerta::Localizado| -> Vec<String> {
        r.resultados.iter().map(|u| u.id.clone()).collect()
    };

    // Por el nombre: «oporto» y «embarque» no están en el texto.
    let r = por_la_puerta(&p, |s| {
        puerta::localizar(
            s,
            None,
            "¿Dónde está la tarjeta de embarque de Oporto?",
            10,
            ahora(),
        )
    })
    .unwrap();
    assert_eq!(
        ids(&r),
        std::slice::from_ref(&embarque.0),
        "ni el protegido que se llama igual"
    );
    assert_eq!(r.resultados[0].ramas, [("nombre".to_string(), 1)]);
    let json = serde_json::to_string(&r).unwrap();
    assert!(
        !json.contains("GV 2318") && !json.contains("X0000001"),
        "{json}"
    );

    // Por la colección: «Lisboa» sólo está en su nombre.
    let r = por_la_puerta(&p, |s| {
        puerta::localizar(s, None, "colección Escapada a Lisboa", 10, ahora())
    })
    .unwrap();
    assert_eq!(ids(&r), std::slice::from_ref(&hotel.0));
    assert_eq!(r.resultados[0].colecciones, ["Escapada a Lisboa"]);

    // Por la carpeta, y con plural: «viajes» casa la carpeta `Viajes`.
    let r = por_la_puerta(&p, |s| puerta::localizar(s, None, "viajes", 10, ahora())).unwrap();
    let mut todos = ids(&r);
    todos.sort();
    let mut esperados = vec![embarque.0.clone(), hotel.0.clone()];
    esperados.sort();
    assert_eq!(todos, esperados);

    // Preguntar por el nombre de lo protegido sigue siendo lo mismo que nada.
    let protegido = por_la_puerta(&p, |s| {
        puerta::localizar(s, None, "pasaporte identidad", 10, ahora())
    })
    .unwrap();
    let nada = por_la_puerta(&p, |s| puerta::localizar(s, None, "qwxzzyq", 10, ahora())).unwrap();
    assert_eq!(protegido, nada);

    // `leer` no cambia: sin la palabra en el texto, ningún pasaje.
    let leido = por_la_puerta(&p, |s| puerta::leer(s, None, "Oporto", 10, ahora())).unwrap();
    assert!(leido.pasajes.is_empty(), "{leido:?}");

    // El límite corta la lista fundida.
    let r = por_la_puerta(&p, |s| puerta::localizar(s, None, "viajes", 1, ahora())).unwrap();
    assert_eq!(r.resultados.len(), 1);
}

#[test]
fn preguntar_por_lo_protegido_responde_lo_mismo_que_por_nada() {
    let p = Prueba::nueva("nada");
    drop(preparar(&p));
    let protegido = por_la_puerta(&p, |s| {
        puerta::localizar(s, None, "pasaporte X0000000", 10, ahora())
    })
    .unwrap();
    let nada = por_la_puerta(&p, |s| puerta::localizar(s, None, "qwxzzyq", 10, ahora())).unwrap();
    assert_eq!(protegido, nada);
    assert!(protegido.resultados.is_empty());
    let leido = por_la_puerta(&p, |s| {
        puerta::leer(s, None, "pasaporte X0000000", 10, ahora())
    })
    .unwrap();
    assert!(leido.pasajes.is_empty());
    assert_eq!(leido.aviso, AVISO);
}

#[test]
fn leer_da_pasajes_de_lo_normal_con_metodo_y_dos_fechas() {
    let p = Prueba::nueva("leer");
    let brain = preparar(&p);
    let recibo = id(brain.store(), &p, "Normal/recibo.txt");
    drop(brain);

    let r = por_la_puerta(&p, |s| puerta::leer(s, None, "azafrán", 10, ahora())).unwrap();
    assert!(!r.pasajes.is_empty());
    for pasaje in &r.pasajes {
        assert_eq!(pasaje.documento, recibo.as_str());
        assert_eq!(pasaje.nombre, "recibo.txt");
        assert_eq!(pasaje.metodo, "bm25");
        assert!(pasaje.leido_ms.is_some() && pasaje.modificado_ms.is_some());
        assert!(
            RECIBO.contains(pasaje.texto.trim_matches('…').trim()),
            "{pasaje:?}"
        );
        assert!(!pasaje.texto.contains("X0000000"));
    }
}

#[test]
fn documento_responde_igual_a_lo_protegido_a_su_copia_a_lo_borrado_y_a_lo_inventado() {
    let p = Prueba::nueva("documento");
    let brain = preparar(&p);
    let pasaporte = id(brain.store(), &p, "Identidad/pasaporte.txt");
    let copia = id(brain.store(), &p, "Tramites/copia.txt");
    let borrado = id(brain.store(), &p, "Normal/informe.txt");
    drop(brain);
    // Se borra y la ventana vuelve a indexar: va a la papelera (ADR-0025).
    std::fs::remove_file(p.biblioteca().join("Normal/informe.txt")).unwrap();
    let mut store = abrir_con(&p.db(), K).unwrap();
    Brain::initialize_store(&mut store).unwrap();
    indexar::index_with(&mut store, &[p.biblioteca()], None, None).unwrap();
    assert!(
        obrain_api::papelera::of(&store, &borrado, ahora())
            .unwrap()
            .is_some()
    );
    drop(store);

    for (que, cual) in [
        ("de bóveda", pasaporte.as_str()),
        ("copia sin marcar de algo de bóveda", copia.as_str()),
        ("en la papelera", borrado.as_str()),
        ("inventado", "01SINTETICOINVENTADO0000000"),
        ("vacío", ""),
    ] {
        let r = por_la_puerta(&p, |s| puerta::documento(s, cual, ahora()));
        assert_eq!(r, Err(NoSale::FueraDeLaPuerta), "{que}");
    }
}

#[test]
fn la_ficha_de_lo_normal_trae_su_ruta_completa_y_ninguna_relacion_inferida() {
    let p = Prueba::nueva("ficha");
    let brain = preparar(&p);
    let v2 = id(brain.store(), &p, "Normal/informe_v2.txt");
    // Que la prueba no pase en vacío: el enlazador sí vio la versión.
    assert!(
        brain
            .store()
            .query(None, Some("version_of"), ahora())
            .unwrap()
            .iter()
            .any(|a| a.subject == v2 || a.object.as_entity() == Some(&v2)),
        "el enlazador de versiones no relacionó informe_v2"
    );
    drop(brain);

    let ficha = por_la_puerta(&p, |s| puerta::documento(s, v2.as_str(), ahora())).unwrap();
    assert_eq!(ficha.nombre, "informe_v2.txt");
    assert_eq!(ficha.ruta, "Normal/informe_v2.txt");
    assert_eq!(ficha.ruta_completa, p.ruta("Normal/informe_v2.txt"));
    assert_eq!(ficha.aviso, AVISO);
    assert!(
        ficha
            .relaciones
            .iter()
            .all(|r| ["carpeta", "copia_de", "dentro_de"].contains(&r.tipo)),
        "{:?}",
        ficha.relaciones
    );
    assert!(
        ficha
            .relaciones
            .iter()
            .any(|r| r.tipo == "carpeta" && r.ruta == "Normal" && r.id.is_empty()),
        "{:?}",
        ficha.relaciones
    );
}

#[test]
fn el_pin_y_el_desbloqueo_de_la_ventana_no_cambian_lo_que_sale() {
    let p = Prueba::nueva("pin");
    let brain = preparar(&p);
    let sin_pin = puerta::localizar(brain.store(), None, "azafrán", 10, ahora())
        .unwrap()
        .unwrap();
    brain.set_pin("2468", None).unwrap();
    let bloqueada = puerta::localizar(brain.store(), None, "azafrán", 10, ahora())
        .unwrap()
        .unwrap();
    brain.unlock("2468").unwrap();
    let desbloqueada = puerta::localizar(brain.store(), None, "azafrán", 10, ahora())
        .unwrap()
        .unwrap();
    assert_eq!(sin_pin, bloqueada);
    assert_eq!(sin_pin, desbloqueada);
    assert_eq!(sin_pin.resultados.len(), 1);
}

/// Un modelo de significado de juguete: lo que habla de especias apunta a un
/// lado y lo demás al otro. Determinista y sin descargar nada.
struct Especias;

impl obrain_api::Embedder for Especias {
    fn model(&self) -> obrain_embed::embedder::ModelId {
        obrain_embed::embedder::ModelId {
            id: "especias-de-prueba",
            version: 1,
            dim: 2,
        }
    }

    fn embed(
        &self,
        texts: &[&str],
        _role: obrain_embed::embedder::Role,
    ) -> obrain_embed::Result<Vec<Vec<f32>>> {
        Ok(texts
            .iter()
            .map(|t| {
                let t = t.to_lowercase();
                if t.contains("azafr") || t.contains("especia dorada") {
                    vec![1.0, 0.0]
                } else {
                    vec![0.0, 1.0]
                }
            })
            .collect())
    }
}

#[test]
fn por_significado_tambien_solo_sale_lo_normal_y_el_pasaje_dice_knn() {
    let p = Prueba::nueva("significado");
    let brain = preparar(&p);
    let recibo = id(brain.store(), &p, "Normal/recibo.txt");
    drop(brain);
    // Vectores para todo lo que la ventana deja vectorizar (lo de bóveda no).
    let mut store = abrir_con(&p.db(), K).unwrap();
    Brain::initialize_store(&mut store).unwrap();
    indexar::index_with(&mut store, &[p.biblioteca()], Some(&Especias), None).unwrap();
    drop(store);

    // Ninguna palabra de la consulta está en ningún texto: sólo el
    // significado lo encuentra. La copia sin marcar del pasaporte también
    // habla de azafrán, tiene vector y no sale.
    let r = por_la_puerta(&p, |s| {
        puerta::localizar(s, Some(&Especias), "especia dorada", 10, ahora())
    })
    .unwrap();
    assert!(r.semantica);
    let ids: Vec<&str> = r.resultados.iter().map(|u| u.id.as_str()).collect();
    assert_eq!(ids.first().copied(), Some(recibo.as_str()), "{r:?}");
    let copia = por_la_puerta(&p, |s| Ok(id(s, &p, "Tramites/copia.txt")));
    assert!(!ids.contains(&copia.as_str()), "{r:?}");
    assert!(r.resultados[0].ramas.iter().any(|(rama, _)| rama == "knn"));

    let l = por_la_puerta(&p, |s| {
        puerta::leer(s, Some(&Especias), "especia dorada", 10, ahora())
    })
    .unwrap();
    let del_recibo: Vec<_> = l
        .pasajes
        .iter()
        .filter(|x| x.documento == recibo.as_str())
        .collect();
    assert!(!del_recibo.is_empty(), "{l:?}");
    assert!(del_recibo.iter().all(|x| x.metodo == "knn"), "{l:?}");
    assert!(l.pasajes.iter().all(|x| x.documento != copia.as_str()));
}

/// Lo que contesta cada herramienta por la puerta, en el orden localizar,
/// leer, documento: `true` si dio respuesta, `false` si dijo `apagada`.
fn que_contesta(p: &Prueba, recibo: &EntityId) -> [bool; 3] {
    let dio = |r: Result<bool, NoSale>| match r {
        Ok(_) => true,
        Err(NoSale::Apagada) => false,
        Err(otro) => panic!("esperaba respuesta o apagada, no {otro}"),
    };
    let localizar = por_la_puerta(p, |s| {
        Ok(puerta::localizar(s, None, "azafrán", 10, ahora())?.map(|r| !r.resultados.is_empty()))
    });
    let leer = por_la_puerta(p, |s| {
        Ok(puerta::leer(s, None, "azafrán", 10, ahora())?.map(|r| !r.pasajes.is_empty()))
    });
    let documento = por_la_puerta(p, |s| {
        Ok(puerta::documento(s, recibo.as_str(), ahora())?.map(|f| f.id == recibo.as_str()))
    });
    for r in [localizar, leer, documento] {
        // Cuando contesta, contesta de verdad: no una lista vacía.
        assert_ne!(r, Ok(false));
    }
    [dio(localizar), dio(leer), dio(documento)]
}

#[test]
fn la_puerta_viene_apagada_y_cada_posicion_deja_lo_suyo() {
    let p = Prueba::nueva("posiciones");
    let mut brain = preparar_con_la_puerta_de_fabrica(&p);
    let recibo = id(brain.store(), &p, "Normal/recibo.txt");
    assert_eq!(brain.gate_position().unwrap(), Posicion::Apagada);
    assert_eq!(que_contesta(&p, &recibo), [false, false, false]);

    brain.set_gate_position(Posicion::SoloLocalizar).unwrap();
    assert_eq!(que_contesta(&p, &recibo), [true, false, false]);
    // Con «sólo localizar», un identificador inventado también dice
    // `apagada`: la herramienta no llega a mirar qué es.
    let inventado = por_la_puerta(&p, |s| puerta::documento(s, "01INVENTADO", ahora()));
    assert_eq!(inventado, Err(NoSale::Apagada));

    brain.set_gate_position(Posicion::LocalizarYLeer).unwrap();
    assert_eq!(brain.gate_position().unwrap(), Posicion::LocalizarYLeer);
    assert_eq!(que_contesta(&p, &recibo), [true, true, true]);

    brain.set_gate_position(Posicion::Apagada).unwrap();
    assert_eq!(que_contesta(&p, &recibo), [false, false, false]);
}

#[test]
fn abrir_la_puerta_pide_el_pin_y_cerrarla_nunca() {
    let p = Prueba::nueva("interruptor");
    let mut brain = preparar_con_la_puerta_de_fabrica(&p);
    brain.set_pin("2468", None).unwrap();
    brain.lock();
    assert!(matches!(
        brain.set_gate_position(Posicion::SoloLocalizar),
        Err(obrain_api::Error::Bloqueado)
    ));
    assert_eq!(brain.gate_position().unwrap(), Posicion::Apagada);

    brain.unlock("2468").unwrap();
    brain.set_gate_position(Posicion::SoloLocalizar).unwrap();
    brain.lock();
    assert!(matches!(
        brain.set_gate_position(Posicion::LocalizarYLeer),
        Err(obrain_api::Error::Bloqueado)
    ));
    assert_eq!(brain.gate_position().unwrap(), Posicion::SoloLocalizar);

    // Bloqueada, cerrar sí: de «sólo localizar» a apagada.
    brain.set_gate_position(Posicion::Apagada).unwrap();
    assert_eq!(brain.gate_position().unwrap(), Posicion::Apagada);
}

#[test]
fn un_ajuste_que_no_se_entiende_deja_la_puerta_apagada() {
    let p = Prueba::nueva("ajuste-raro");
    let brain = preparar_con_la_puerta_de_fabrica(&p);
    let recibo = id(brain.store(), &p, "Normal/recibo.txt");
    for raro in ["abierta", "LOCALIZAR_Y_LEER", " localizar_y_leer", ""] {
        obrain_api::seguridad::poner_ajuste(brain.store().conn(), Posicion::CLAVE, raro).unwrap();
        assert_eq!(
            brain.gate_position().unwrap(),
            Posicion::Apagada,
            "{raro:?}"
        );
        assert_eq!(que_contesta(&p, &recibo), [false, false, false], "{raro:?}");
    }
}

// ───────────────────────────────────────────── el programa de la puerta (paso 5)

/// Una conversación MCP entera con la puerta, como la tendría Aetheris: cada
/// petición en su línea, y las respuestas en el mismo orden.
fn conversar(
    p: &Prueba,
    cargar: obrain_api::puerta_mcp::Cargador,
    peticiones: &[serde_json::Value],
) -> Vec<serde_json::Value> {
    use obrain_api::puerta_mcp::{Puerta, servir};
    let mut entrada = String::new();
    for r in peticiones {
        entrada.push_str(&r.to_string());
        entrada.push('\n');
    }
    let mut puerta = Puerta::con_modelo(p.db(), cargar);
    let mut salida = Vec::new();
    servir(&mut puerta, entrada.as_bytes(), &mut salida).unwrap();
    salida
        .split(|b| *b == b'\n')
        .filter(|l| !l.is_empty())
        .map(|l| serde_json::from_slice(l).unwrap())
        .collect()
}

/// Sin modelo de significado.
fn sin_modelo() -> obrain_api::puerta_mcp::Cargador {
    Box::new(|| None)
}

/// El modelo de juguete, contando cuántas veces se carga.
fn con_especias(veces: &std::rc::Rc<std::cell::Cell<u32>>) -> obrain_api::puerta_mcp::Cargador {
    let veces = veces.clone();
    Box::new(move || {
        veces.set(veces.get() + 1);
        Some(Box::new(Especias) as Box<dyn obrain_api::Embedder>)
    })
}

fn llamada(id: u32, herramienta: &str, argumentos: serde_json::Value) -> serde_json::Value {
    serde_json::json!({
        "jsonrpc": "2.0", "id": id, "method": "tools/call",
        "params": { "name": herramienta, "arguments": argumentos }
    })
}

fn inicio() -> serde_json::Value {
    serde_json::json!({
        "jsonrpc": "2.0", "id": 0, "method": "initialize",
        "params": { "protocolVersion": "2025-06-18", "capabilities": {},
                    "clientInfo": { "name": "aetheris-de-prueba", "version": "0" } }
    })
}

fn motivo(r: &serde_json::Value) -> &str {
    r["result"]["structuredContent"]["no_disponible"]["motivo"]
        .as_str()
        .unwrap_or_default()
}

#[test]
fn la_puerta_por_stdio_contesta_lo_mismo_que_el_nucleo_y_no_cambia_la_base() {
    let p = Prueba::nueva("mcp");
    let brain = preparar(&p);
    let recibo = id(brain.store(), &p, "Normal/recibo.txt");
    let pasaporte = id(brain.store(), &p, "Identidad/pasaporte.txt");
    drop(brain);
    let antes = std::fs::read(p.db()).unwrap();

    let r = conversar(
        &p,
        sin_modelo(),
        &[
            inicio(),
            serde_json::json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
            serde_json::json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }),
            llamada(2, "localizar", serde_json::json!({ "consulta": "azafrán" })),
            llamada(
                3,
                "leer",
                serde_json::json!({ "consulta": "azafrán", "limite": 5 }),
            ),
            llamada(4, "documento", serde_json::json!({ "id": recibo.as_str() })),
            llamada(
                5,
                "documento",
                serde_json::json!({ "id": pasaporte.as_str() }),
            ),
            llamada(6, "documento", serde_json::json!({ "id": "01INVENTADO" })),
            llamada(
                7,
                "localizar",
                serde_json::json!({ "consulta": "azafrán", "pin": "2468" }),
            ),
        ],
    );
    // La notificación no tiene respuesta: ocho peticiones, ocho respuestas.
    assert_eq!(r.len(), 8, "{r:?}");
    assert_eq!(r[0]["result"]["serverInfo"]["version"], "1");
    assert_eq!(r[1]["result"]["tools"].as_array().unwrap().len(), 3);

    // Lo que dio el núcleo, abierto como lo abre la puerta.
    let localizado =
        por_la_puerta(&p, |s| puerta::localizar(s, None, "azafrán", 10, ahora())).unwrap();
    assert_eq!(
        r[2]["result"]["structuredContent"],
        serde_json::to_value(&localizado).unwrap()
    );
    assert_eq!(r[2]["result"]["isError"], false);
    let texto: serde_json::Value =
        serde_json::from_str(r[2]["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(texto, r[2]["result"]["structuredContent"]);

    let pasajes = r[3]["result"]["structuredContent"]["pasajes"]
        .as_array()
        .unwrap();
    assert!(!pasajes.is_empty());
    assert!(pasajes.iter().all(|x| x["documento"] == recibo.as_str()));

    assert_eq!(r[4]["result"]["structuredContent"]["id"], recibo.as_str());
    // Lo de bóveda y lo inventado, la misma respuesta.
    assert_eq!(motivo(&r[5]), "fuera_de_la_puerta");
    assert_eq!(r[5]["result"], r[6]["result"]);
    // Un argumento que no está en el esquema no llega al núcleo.
    assert_eq!(r[7]["error"]["code"], -32602);

    // Nada de lo de bóveda en ninguna respuesta, ni en el texto ni en la estructura.
    let todo = serde_json::to_string(&r).unwrap();
    assert!(
        !todo.contains("X0000000") && !todo.contains("pasaporte"),
        "{todo}"
    );
    // Leer no cambió ni un byte, ni dejó un log al lado.
    assert_eq!(std::fs::read(p.db()).unwrap(), antes);
    let log = format!("{}-wal", p.db().display());
    assert!(!std::path::Path::new(&log).exists());
}

#[test]
fn la_puerta_por_stdio_respeta_el_interruptor_y_no_carga_el_modelo_para_documento() {
    let p = Prueba::nueva("mcp-interruptor");
    let mut brain = preparar_con_la_puerta_de_fabrica(&p);
    let recibo = id(brain.store(), &p, "Normal/recibo.txt");
    let pide = |id: &EntityId| {
        vec![
            inicio(),
            llamada(1, "localizar", serde_json::json!({ "consulta": "azafrán" })),
            llamada(2, "leer", serde_json::json!({ "consulta": "azafrán" })),
            llamada(3, "documento", serde_json::json!({ "id": id.as_str() })),
        ]
    };
    let r = conversar(&p, sin_modelo(), &pide(&recibo));
    assert_eq!(
        [motivo(&r[1]), motivo(&r[2]), motivo(&r[3])],
        ["apagada"; 3]
    );

    brain.set_gate_position(Posicion::SoloLocalizar).unwrap();
    let r = conversar(&p, sin_modelo(), &pide(&recibo));
    assert_eq!(motivo(&r[1]), "");
    assert_eq!([motivo(&r[2]), motivo(&r[3])], ["apagada"; 2]);
    drop(brain);

    // Con el modelo de juguete, la búsqueda por significado corre. El modelo
    // se carga una vez para toda la conversación, y nunca para `documento`.
    let mut store = abrir_con(&p.db(), K).unwrap();
    Brain::initialize_store(&mut store).unwrap();
    indexar::index_with(&mut store, &[p.biblioteca()], Some(&Especias), None).unwrap();
    obrain_api::seguridad::poner_ajuste(store.conn(), Posicion::CLAVE, "localizar_y_leer").unwrap();
    drop(store);
    let veces = std::rc::Rc::new(std::cell::Cell::new(0));
    let r = conversar(
        &p,
        con_especias(&veces),
        &[
            inicio(),
            llamada(1, "documento", serde_json::json!({ "id": recibo.as_str() })),
        ],
    );
    assert_eq!(r[1]["result"]["structuredContent"]["id"], recibo.as_str());
    assert_eq!(veces.get(), 0);
    let r = conversar(
        &p,
        con_especias(&veces),
        &[
            inicio(),
            llamada(
                1,
                "localizar",
                serde_json::json!({ "consulta": "especia dorada" }),
            ),
            llamada(
                2,
                "leer",
                serde_json::json!({ "consulta": "especia dorada" }),
            ),
        ],
    );
    assert_eq!(
        r[1]["result"]["structuredContent"]["semantica"], true,
        "{r:?}"
    );
    assert_eq!(
        r[2]["result"]["structuredContent"]["semantica"], true,
        "{r:?}"
    );
    assert_eq!(veces.get(), 1);
}

#[test]
fn la_puerta_por_stdio_dice_ocupada_si_una_escritura_quedo_a_medias() {
    let p = Prueba::nueva("mcp-ocupada");
    drop(preparar(&p));
    let journal = format!("{}-journal", p.db().display());
    std::fs::write(&journal, b"").unwrap();
    let r = conversar(
        &p,
        sin_modelo(),
        &[
            inicio(),
            llamada(1, "localizar", serde_json::json!({ "consulta": "azafrán" })),
        ],
    );
    assert_eq!(motivo(&r[1]), "ocupada");
    // El mensaje no lleva la ruta de la base.
    let todo = serde_json::to_string(&r).unwrap();
    assert!(
        !todo.contains(&p.raiz.to_string_lossy().to_string()),
        "{todo}"
    );
}

/// ADR-0041: `--abrir` y `--revelar` sólo reciben la ruta de lo que la puerta
/// podría servir, y para todo lo demás el mismo motivo, sin decir qué es.
#[test]
fn abrir_desde_aetheris_solo_da_la_ruta_de_lo_que_la_puerta_serviria() {
    use obrain_api::desde_aetheris::{self, Accion};
    let ruta = |db: &std::path::Path, id: &str| {
        let r = desde_aetheris::ruta(Accion::Abrir, db, id);
        assert_eq!(r, desde_aetheris::ruta(Accion::Revelar, db, id), "{id}");
        r
    };
    let p = Prueba::nueva("abrir");
    let mut brain = preparar_con_la_puerta_de_fabrica(&p);
    let recibo = id(brain.store(), &p, "Normal/recibo.txt");
    let pasaporte = id(brain.store(), &p, "Identidad/pasaporte.txt");
    let copia = id(brain.store(), &p, "Tramites/copia.txt");

    // De fábrica, apagada: ni lo normal.
    assert_eq!(ruta(&p.db(), recibo.as_str()), Err("apagada"));

    // «Sólo localizar» basta: abrir es un acto de JP, no una lectura.
    brain.set_gate_position(Posicion::SoloLocalizar).unwrap();
    assert_eq!(
        ruta(&p.db(), recibo.as_str()),
        Ok(p.ruta("Normal/recibo.txt"))
    );
    brain.set_gate_position(Posicion::LocalizarYLeer).unwrap();
    assert_eq!(
        ruta(&p.db(), recibo.as_str()),
        Ok(p.ruta("Normal/recibo.txt"))
    );

    for (que, cual) in [
        ("de bóveda", pasaporte.as_str()),
        ("copia sin marcar de algo de bóveda", copia.as_str()),
        ("inventado", "01JD0000000000000000000000"),
        ("con forma de ruta", "../Identidad/pasaporte.txt"),
    ] {
        assert_eq!(ruta(&p.db(), cual), Err("fuera_de_la_puerta"), "{que}");
    }

    // Con la ventana todavía abierta (la puerta lee igual).
    brain.set_gate_position(Posicion::Apagada).unwrap();
    assert_eq!(ruta(&p.db(), recibo.as_str()), Err("apagada"));
}

/// ADR-0042: `--abrir` sólo abre documentos de la lista; algo que la puerta
/// serviría pero no lo es (una página HTML) se revela, pero no se abre, y el
/// motivo no trae la ruta.
#[test]
fn abrir_desde_aetheris_no_abre_lo_que_no_es_un_documento() {
    use obrain_api::desde_aetheris::{Accion, NO_ES_DOCUMENTO, ruta};
    let p = Prueba::nueva("abrir-no-documento");
    p.archivo(
        "Normal/pagina.html",
        "<p>Página sintética de la academia, con azafrán.</p>",
    );
    let mut brain = preparar_con_la_puerta_de_fabrica(&p);
    brain.set_gate_position(Posicion::SoloLocalizar).unwrap();
    let recibo = id(brain.store(), &p, "Normal/recibo.txt");
    let pagina = id(brain.store(), &p, "Normal/pagina.html");

    assert_eq!(
        ruta(Accion::Abrir, &p.db(), recibo.as_str()),
        Ok(p.ruta("Normal/recibo.txt"))
    );
    assert_eq!(
        ruta(Accion::Revelar, &p.db(), pagina.as_str()),
        Ok(p.ruta("Normal/pagina.html"))
    );
    assert_eq!(
        ruta(Accion::Mostrar, &p.db(), pagina.as_str()),
        Ok(p.ruta("Normal/pagina.html"))
    );
    assert_eq!(
        ruta(Accion::Abrir, &p.db(), pagina.as_str()),
        Err(NO_ES_DOCUMENTO)
    );

    // Un documento de la lista que ya no es un archivo normal (hoy, una
    // carpeta en su sitio) tampoco se abre.
    std::fs::remove_file(p.biblioteca().join("Normal/recibo.txt")).unwrap();
    std::fs::create_dir(p.biblioteca().join("Normal/recibo.txt")).unwrap();
    assert_eq!(
        ruta(Accion::Abrir, &p.db(), recibo.as_str()),
        Err(NO_ES_DOCUMENTO)
    );
}
