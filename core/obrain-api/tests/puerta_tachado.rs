//! La cuarta posición de la puerta (ADR-0048): lo sensible que sale con sus
//! números tachados. Son las pruebas que el ADR pide «antes de encenderla», de
//! punta a punta: una biblioteca inventada se indexa como la indexa la ventana
//! y se pregunta por la puerta, con su apertura de sólo lectura.
//!
//! Todos los nombres, números y documentos son inventados.

use obrain_api::lectura::abrir_para_leer;
use obrain_api::puerta::{self, AVISO, AVISO_TACHADO, NoSale, Posicion};
use obrain_api::seguridad::abrir_con;
use obrain_api::{Brain, SalidaIa, indexar, marks};
use obrain_core::{EntityId, Sensitivity, Store, TimePoint, Value};
use obrain_embed::ModelId;
use obrain_embed::embedder::{Embedder, Role, normalize};
use obrain_keys::KdfParams;
use std::path::PathBuf;
use std::sync::Mutex;

const K: KdfParams = KdfParams::FAST_FOR_TESTS;

const IBAN: &str = "ES91 2100 0418 4502 0005 1332";
const IBAN_2: &str = "GB82 WEST 1234 5698 7654 32";
const DNI: &str = "12345678Z";

/// Un trozo de cada número que no puede aparecer en ninguna respuesta, escrito
/// sin separadores.
const PROHIBIDO: &[&str] = &[
    "0418", "51332", "ES91", "GB82", "7654", "12345678", "1234567L",
];

fn contrato() -> String {
    format!(
        "CONTRATO DE ARRENDAMIENTO DE VIVIENDA\n\nREUNIDOS de una parte D. Luis Pérez, con DNI \
         {DNI}, y de otra Dña. Ana Ruiz, mayores de edad.\n\nPRIMERA. La renta es de 850 euros al \
         mes y se paga en la cuenta {IBAN}. La fianza se devuelve en {IBAN_2}.\n\nSEGUNDA. \
         El inquilino puede desistir si lo comunica por burofax con treinta días de antelación."
    )
}

/// Un modelo de juguete: cada palabra cae en una casilla. Apunta todo lo que
/// se le pide vectorizar.
#[derive(Default)]
struct Juguete {
    visto: Mutex<Vec<String>>,
}

impl Embedder for Juguete {
    fn model(&self) -> ModelId {
        ModelId {
            id: "juguete",
            version: 1,
            dim: 64,
        }
    }
    fn embed(&self, textos: &[&str], _: Role) -> obrain_embed::Result<Vec<Vec<f32>>> {
        let mut visto = self.visto.lock().unwrap();
        Ok(textos
            .iter()
            .map(|t| {
                visto.push(t.to_string());
                let mut v = vec![0.0; 64];
                for p in t.to_lowercase().split(|c: char| !c.is_alphanumeric()) {
                    let h = p.bytes().fold(7usize, |h, b| h * 31 % 65_521 + b as usize);
                    v[h % 64] += 1.0;
                }
                normalize(&mut v);
                v
            })
            .collect())
    }
}

struct Prueba {
    raiz: PathBuf,
}

impl Prueba {
    fn nueva(nombre: &str) -> Self {
        let raiz = std::env::temp_dir().join(format!(
            "obrain-tachado-{nombre}-{}-{}",
            std::process::id(),
            EntityId::new()
        ));
        std::fs::create_dir_all(raiz.join("Biblioteca")).unwrap();
        Self { raiz }
    }
    fn biblioteca(&self) -> PathBuf {
        self.raiz.join("Biblioteca")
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
    fn indexar(&self, modelo: Option<&dyn Embedder>) -> Brain {
        std::fs::create_dir_all(self.db().parent().unwrap()).unwrap();
        let mut store = abrir_con(&self.db(), K).unwrap();
        Brain::initialize_store(&mut store).unwrap();
        let r = indexar::index_with(&mut store, &[self.biblioteca()], modelo, None).unwrap();
        assert!(r.errors.is_empty(), "{r:?}");
        let mut brain = Brain::try_from_store(store).unwrap();
        brain
            .set_gate_position(Posicion::LocalizarYLeerTachado)
            .unwrap();
        brain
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

fn id(store: &Store, p: &Prueba, ruta: &str) -> EntityId {
    store
        .find_subject_by_value("path_observed_at", &p.ruta(ruta), ahora())
        .unwrap()
        .unwrap_or_else(|| panic!("{ruta} no está en el log"))
}

fn por_la_puerta<T>(p: &Prueba, f: impl FnOnce(&Store) -> obrain_api::Result<T>) -> T {
    let l = abrir_para_leer(&p.db()).unwrap();
    let mut fuera = None;
    l.leer(|s| {
        fuera = Some(f(s).map_err(|e| obrain_core::Error::Corrupt(e.to_string()))?);
        Ok(())
    })
    .unwrap();
    fuera.unwrap()
}

/// Todo lo que las tres herramientas contestan a una consulta, en JSON.
fn todo(p: &Prueba, modelo: Option<&dyn Embedder>, consulta: &str) -> String {
    por_la_puerta(p, |s| {
        let l = puerta::localizar(s, modelo, consulta, 50, ahora())?.unwrap();
        let r = puerta::leer(s, modelo, consulta, 50, ahora())?.unwrap();
        let mut out = serde_json::to_string(&(&l, &r)).unwrap();
        for u in &l.resultados {
            let f = puerta::documento(s, &u.id, ahora())?.unwrap();
            out.push_str(&serde_json::to_string(&f).unwrap());
        }
        Ok(out)
    })
}

/// Los documentos que salen por `localizar`, por su ruta.
fn rutas(p: &Prueba, consulta: &str) -> Vec<String> {
    let mut v: Vec<String> =
        por_la_puerta(p, |s| puerta::localizar(s, None, consulta, 50, ahora()))
            .unwrap()
            .resultados
            .into_iter()
            .map(|u| u.ruta)
            .collect();
    v.sort();
    v
}

fn sin_numeros(json: &str) {
    let junto: String = json.chars().filter(char::is_ascii_alphanumeric).collect();
    for x in PROHIBIDO {
        assert!(!junto.contains(x), "salió {x}: {json}");
    }
}

#[test]
fn un_contrato_sale_entero_salvo_sus_numeros() {
    let p = Prueba::nueva("contrato");
    p.archivo("Casa/contrato piso.txt", &contrato());
    let brain = p.indexar(None);
    let e = id(brain.store(), &p, "Casa/contrato piso.txt");
    assert_eq!(
        brain.store().sensitivity(&e).unwrap(),
        Sensitivity::Sensitive,
        "en la ventana sigue con su candado"
    );
    assert_eq!(brain.entity(&e).unwrap().ai, Some(SalidaIa::PorNumeros));
    drop(brain);

    let r = por_la_puerta(&p, |s| {
        puerta::leer(s, None, "burofax antelación", 10, ahora())
    })
    .unwrap();
    assert_eq!(r.pasajes.len(), 1, "{r:?}");
    assert!(r.pasajes[0].texto.contains("treinta días"));
    assert!(r.pasajes[0].tachado);
    assert_eq!(r.aviso, AVISO_TACHADO);
    let r = por_la_puerta(&p, |s| puerta::leer(s, None, "renta cuenta", 10, ahora())).unwrap();
    assert!(r.pasajes[0].texto.contains("[IBAN tachado]"), "{r:?}");
    for q in ["burofax", "renta cuenta", "Luis Pérez DNI", "contrato"] {
        let json = todo(&p, None, q);
        assert!(json.contains("contrato piso.txt"), "{q}: {json}");
        sin_numeros(&json);
    }
}

/// Un número entre dos fragmentos, con los dos llenos de texto: tachar por
/// fragmento dejaría salir una mitad en cada uno.
#[test]
fn un_numero_entre_dos_fragmentos_no_sale_por_ninguno() {
    let p = Prueba::nueva("frontera");
    // Un párrafo de más de 2.400 bytes se corta a la fuerza: se prueba con el
    // IBAN en muchos sitios alrededor del corte.
    for k in 45..65 {
        let relleno = "cláusula octava y novena del texto\n".repeat(20 + k);
        p.archivo(
            &format!("Casa/contrato{k}.txt"),
            &format!(
                "{relleno}{IBAN} titular {DNI} {}",
                "anexo quinto del mismo texto\n".repeat(90)
            ),
        );
    }
    let brain = p.indexar(None);
    // Sin un corte por en medio, la prueba no probaría nada.
    let cortado = (45..65).any(|k| {
        let e = id(brain.store(), &p, &format!("Casa/contrato{k}.txt"));
        let trozos: Vec<String> = brain
            .store()
            .conn()
            .prepare("SELECT text FROM chunks WHERE entity = ?1")
            .unwrap()
            .query_map([e.as_str()], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        let entero = |t: &String| t.contains(IBAN);
        let empieza = |t: &String| t.contains("ES91 2100");
        trozos.iter().any(|t| empieza(t) && !entero(t))
    });
    assert!(cortado, "ningún fragmento partió el IBAN");
    drop(brain);
    assert_eq!(rutas(&p, "titular").len(), 20);
    for q in [
        "titular",
        "cláusula",
        "anexo",
        "ES91 2100",
        "1332",
        "4502 0005",
    ] {
        sin_numeros(&todo(&p, None, q));
    }
}

/// Hoy sólo los protege su DNI. Si tacharlo bastara, saldrían.
#[test]
fn una_nomina_y_un_informe_medico_con_nombres_que_no_los_delatan_no_cruzan() {
    let p = Prueba::nueva("frenos");
    p.archivo("Casa/contrato.txt", &contrato());
    p.archivo(
        "Varios/escaneo_014.txt",
        &format!(
            "Centro Sanitario de Prueba\nPaciente: Ana Ruiz, DNI {DNI}\n\nAcude a revisión por \
             burofax. Juicio clínico: gastritis crónica."
        ),
    );
    p.archivo(
        "Varios/doc_enero.txt",
        &format!(
            "Empresa de Prueba SL\nTrabajadora: Ana Ruiz, {DNI}\n\nSalario base 1.200,00 burofax\n\
             Total devengado 1.500,00\nLíquido a percibir 1.230,00 en {IBAN}"
        ),
    );
    p.archivo(
        "Varios/cita.txt",
        &format!("Ana Ruiz {DNI} NSS (IMSS): 12345678903 burofax"),
    );
    // Lo dice la carpeta, dos niveles arriba. Con textos distintos: uno igual a
    // otro reservado ya se queda por eso.
    for carpeta in ["Salud/2026", "Informes médicos/2026"] {
        p.archivo(
            &format!("{carpeta}/hoja.txt"),
            &format!(
                "Ana Ruiz {DNI}, próxima revisión en marzo, burofax. Hoja {}.",
                carpeta.len()
            ),
        );
    }
    // Y la zona MRZ, aunque su texto no diga más.
    p.archivo(
        "Varios/foto.txt",
        "burofax RUIZ ANA\nL898902C36UTO7408122F1204159ZE184226B<<<<<10",
    );
    drop(p.indexar(None));
    assert_eq!(rutas(&p, "burofax"), ["Casa/contrato.txt"]);
    let json = todo(&p, None, "burofax");
    for x in ["gastritis", "devengado", "Paciente", "revisión"] {
        assert!(!json.contains(x), "{json}");
    }
}

/// El log sólo apunta la señal que gana: aquí, el IBAN.
#[test]
fn una_nomina_que_el_log_apunta_como_iban_no_cruza() {
    let p = Prueba::nueva("log");
    p.archivo(
        "Casa/nómina marzo.txt",
        &format!("Ingreso del mes en {IBAN}, burofax."),
    );
    // Una sigla en el nombre, que el texto no repite.
    p.archivo(
        "Casa/DNI Ana.txt",
        &format!("Entregado en ventanilla. {IBAN}, burofax."),
    );
    let brain = p.indexar(None);
    let e = id(brain.store(), &p, "Casa/nómina marzo.txt");
    let dicho = brain
        .store()
        .resolve(&e, "sensitivity_level", ahora())
        .unwrap()
        .unwrap();
    assert!(dicho.evidence.unwrap().contains("contenido:iban"));
    drop(brain);
    assert!(rutas(&p, "burofax").is_empty());
}

/// Preguntar por un número tiene que contestar lo mismo esté o no.
#[test]
fn buscar_un_numero_no_confirma_en_que_documento_esta() {
    let p = Prueba::nueva("confirmar");
    p.archivo("Casa/contrato.txt", &contrato());
    p.archivo(
        "Casa/tramite_X1234567L.txt",
        &format!("Trámite de {DNI}, burofax."),
    );
    p.archivo("Casa/receta.txt", "Receta de tortilla con cebolla.");
    p.archivo("Casa/viaje_X1234567L.txt", "Itinerario normal del viaje.");
    let modelo = Juguete::default();
    let mut brain = p.indexar(Some(&modelo));
    let c = EntityId(
        brain
            .create_collection("Cosas de X1234567L", "user@ui")
            .unwrap(),
    );
    let docs = [
        id(brain.store(), &p, "Casa/contrato.txt"),
        id(brain.store(), &p, "Casa/receta.txt"),
    ];
    brain.add_to_collection(&c, &docs, "user@ui").unwrap();
    drop(brain);

    // Ni por palabras ni por nombre, carpeta o colección.
    for (esta, no_esta) in [
        (IBAN, "ES79 2100 0813 6101 2345 6789"),
        ("ES9121000418450200051332", "ES7921000813610123456789"),
        (DNI, "87654321X"),
        ("X1234567L", "Y7654321G"),
        ("0418", "0999"),
    ] {
        let ids = |q: &str| rutas(&p, q);
        assert_eq!(ids(esta), ids(no_esta), "{esta}");
        assert!(ids(esta).is_empty(), "{esta}: {:?}", ids(esta));
    }
    // Y lo que sale por otra cosa no los lleva en ningún campo.
    for q in [
        "burofax",
        "trámite",
        "viaje itinerario",
        "receta tortilla",
        "cosas",
    ] {
        let json = todo(&p, None, q);
        assert!(json.contains(".txt"), "{q}");
        sin_numeros(&json);
    }

    // Por significado, ningún vector de esta salida vio un número.
    let visto = modelo.visto.lock().unwrap().clone();
    let tachados: Vec<&String> = visto.iter().filter(|t| t.contains("tachado]")).collect();
    assert!(!tachados.is_empty(), "lo tachado también se vectoriza");
    tachados.iter().for_each(|t| sin_numeros(t));
    let hits = por_la_puerta(&p, |s| {
        puerta::localizar(
            s,
            Some(&modelo),
            "desistir burofax treinta días",
            10,
            ahora(),
        )
    })
    .unwrap();
    assert!(hits.semantica);
    assert_eq!(hits.resultados[0].ruta, "Casa/contrato.txt");
    assert!(
        hits.resultados[0].ramas.iter().any(|(r, _)| r == "knn"),
        "{hits:?}"
    );
}

/// Un vector hecho con otra versión del texto no se usa.
#[test]
fn un_vector_viejo_no_se_usa() {
    let p = Prueba::nueva("viejo");
    p.archivo("Casa/contrato.txt", &contrato());
    let modelo = Juguete::default();
    let brain = p.indexar(Some(&modelo));
    brain
        .store()
        .conn()
        .execute("UPDATE vectores_tachados SET huella = 'otra'", [])
        .unwrap();
    drop(brain);
    let r = por_la_puerta(&p, |s| {
        puerta::localizar(s, Some(&modelo), "burofax", 10, ahora())
    })
    .unwrap();
    assert_eq!(r.resultados.len(), 1);
    assert_eq!(r.resultados[0].ramas, [("bm25".to_string(), 1)]);
}

#[test]
fn las_otras_posiciones_no_sueltan_nada_sensible() {
    let p = Prueba::nueva("posiciones");
    p.archivo("Casa/contrato.txt", &contrato());
    p.archivo("Casa/nota.txt", "Nota normal sobre el burofax.");
    let mut brain = p.indexar(None);
    let e = id(brain.store(), &p, "Casa/contrato.txt");
    for pos in [Posicion::SoloLocalizar, Posicion::LocalizarYLeer] {
        brain.set_gate_position(pos).unwrap();
        let r = por_la_puerta(&p, |s| puerta::localizar(s, None, "burofax", 10, ahora())).unwrap();
        assert_eq!(r.resultados.len(), 1, "{pos:?}");
        assert!(!r.resultados[0].tachado);
        assert_eq!(r.aviso, AVISO);
    }
    let f = por_la_puerta(&p, |s| puerta::documento(s, e.as_str(), ahora()));
    assert_eq!(f, Err(NoSale::FueraDeLaPuerta));
    // Abrir el original, con sus números, no es cosa de la puerta en ninguna.
    brain
        .set_gate_position(Posicion::LocalizarYLeerTachado)
        .unwrap();
    let abrir = por_la_puerta(&p, |s| puerta::ruta_para_abrir(s, e.as_str(), ahora()));
    assert_eq!(abrir, Err(NoSale::FueraDeLaPuerta));
}

/// Al presentarse, la puerta dice en qué posición está: de eso depende que
/// Aetheris deje leer a un modelo de fuera, y la versión del contrato es la
/// misma en todas.
#[test]
fn initialize_dice_la_posicion_del_ajuste() {
    use obrain_api::puerta_mcp::Puerta;
    let p = Prueba::nueva("inicio");
    p.archivo("Casa/nota.txt", "Nota normal sobre el burofax.");
    let mut brain = p.indexar(None);
    let mut puerta = Puerta::con_modelo(p.db(), Box::new(|| None));
    let pedir = br#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#;
    for pos in [
        Posicion::Apagada,
        Posicion::SoloLocalizar,
        Posicion::LocalizarYLeer,
        Posicion::LocalizarYLeerTachado,
    ] {
        brain.set_gate_position(pos).unwrap();
        let r = puerta.atender(pedir).unwrap();
        assert_eq!(
            r["result"]["_meta"]["dev.obrain/posicion"],
            pos.as_str(),
            "{pos:?}"
        );
        assert_eq!(r["result"]["serverInfo"]["version"], "2");
    }
}

/// Lo normal también pasa por el tachón en la cuarta: un número mal leído o una
/// contraseña apuntada a mano caben en un documento normal. En las otras, el
/// texto es el de siempre.
#[test]
fn lo_normal_tambien_se_tacha_en_la_cuarta() {
    let p = Prueba::nueva("normal");
    let mal_leido = "ES91 2100 0418 4502 0005 1339";
    p.archivo(
        "Casa/reforma.txt",
        &format!("Presupuesto del burofax. Pagar al albañil en {mal_leido} en mayo."),
    );
    p.archivo(
        "Casa/router.txt",
        "Router del burofax.\nContraseña: Zarzamora-771\n",
    );
    p.archivo(
        "Casa/apuntes.txt",
        "Informe de urgencias. Llegó un burofax.\nJuicio clínico: vértigo posicional.",
    );
    let mut brain = p.indexar(None);
    for r in ["Casa/reforma.txt", "Casa/router.txt", "Casa/apuntes.txt"] {
        let e = id(brain.store(), &p, r);
        assert_eq!(
            brain.store().sensitivity(&e).unwrap(),
            obrain_core::Sensitivity::Normal,
            "{r}"
        );
    }
    let textos = |p: &Prueba| {
        let r = por_la_puerta(p, |s| puerta::leer(s, None, "burofax", 10, ahora())).unwrap();
        r.pasajes
    };
    let v = textos(&p);
    assert_eq!(v.len(), 2, "{v:?}");
    assert!(v.iter().all(|x| x.tachado), "{v:?}");
    let todo: String = v.iter().map(|x| x.texto.as_str()).collect();
    assert!(todo.contains("[IBAN tachado] en mayo"), "{todo}");
    assert!(todo.contains("[contraseña tachada]"), "{todo}");
    for no in ["2100", "1339", "Zarzamora", "vértigo"] {
        assert!(!todo.contains(no), "{no}: {todo}");
    }

    brain.set_gate_position(Posicion::LocalizarYLeer).unwrap();
    let v = textos(&p);
    assert_eq!(v.len(), 3);
    assert!(v.iter().any(|x| x.texto.contains(mal_leido) && !x.tachado));
}

/// Abrir más, con PIN, pide la ventana desbloqueada; también esta posición.
#[test]
fn la_cuarta_posicion_pide_el_pin_y_viene_apagada() {
    let p = Prueba::nueva("pin");
    p.archivo("Casa/contrato.txt", &contrato());
    let mut brain = p.indexar(None);
    brain.set_gate_position(Posicion::LocalizarYLeer).unwrap();
    brain.set_pin("2468", None).unwrap();
    brain.lock();
    assert!(
        brain
            .set_gate_position(Posicion::LocalizarYLeerTachado)
            .is_err()
    );
    let e = id(brain.store(), &p, "Casa/contrato.txt");
    assert_eq!(brain.entity(&e).unwrap().ai, None, "bloqueado no dice nada");
    assert!(brain.release_to_ai(&e, true).is_err());
}

#[test]
fn marcar_reserva_y_soltar_libera_y_gana_lo_ultimo() {
    let p = Prueba::nueva("gestos");
    p.archivo("Casa/contrato.txt", &contrato());
    p.archivo(
        "Casa/informe médico.txt",
        &format!(
            "Paciente Ana Ruiz {DNI}, NAF 28/12345678/40. Juicio clínico: gastritis. Burofax."
        ),
    );
    let mut brain = p.indexar(None);
    let contrato = id(brain.store(), &p, "Casa/contrato.txt");
    let informe = id(brain.store(), &p, "Casa/informe médico.txt");
    let casa = marks::folder_at(brain.store(), &p.ruta("Casa"), ahora())
        .unwrap()
        .unwrap();
    let pausa = || std::thread::sleep(std::time::Duration::from_millis(3));
    let nada: [&str; 0] = [];

    assert_eq!(rutas(&p, "burofax"), ["Casa/contrato.txt"]);
    // Marcarlo a mano lo reserva, aunque sólo lleve números.
    brain
        .correct(
            &contrato,
            "sensitivity_level",
            Value::Text("sensitive".into()),
        )
        .unwrap();
    assert_eq!(rutas(&p, "burofax"), nada);
    // Soltarlo después gana.
    pausa();
    brain.release_to_ai(&contrato, true).unwrap();
    assert_eq!(rutas(&p, "burofax"), ["Casa/contrato.txt"]);
    // El informe, sea cual sea la razón: sale, y sin su DNI.
    assert_eq!(
        brain.entity(&informe).unwrap().ai,
        Some(SalidaIa::Reservado)
    );
    brain.release_to_ai(&informe, true).unwrap();
    assert_eq!(brain.entity(&informe).unwrap().ai, Some(SalidaIa::Liberado));
    assert_eq!(
        brain.store().sensitivity(&informe).unwrap(),
        Sensitivity::Sensitive
    );
    let json = todo(&p, None, "gastritis");
    assert!(json.contains("Juicio clínico"), "{json}");
    sin_numeros(&json);
    assert_eq!(rutas(&p, "burofax").len(), 2);
    // Y se puede quitar, con su historial.
    pausa();
    let antes = ahora();
    pausa();
    brain.release_to_ai(&informe, false).unwrap();
    assert_eq!(rutas(&p, "burofax"), ["Casa/contrato.txt"]);
    assert!(
        brain
            .store()
            .resolve(&informe, obrain_core::RELEASED_TO_AI, antes)
            .unwrap()
            .is_some(),
        "el log recuerda que estuvo suelto"
    );
    // Una carpeta marcada después reserva también lo que se soltó.
    pausa();
    brain
        .mark_folder(&casa, Some(Sensitivity::Sensitive))
        .unwrap();
    assert_eq!(rutas(&p, "burofax"), nada);
    // Y volver a soltarlo, otra vez, es lo último.
    pausa();
    brain.release_to_ai(&contrato, true).unwrap();
    assert_eq!(rutas(&p, "burofax"), ["Casa/contrato.txt"]);
    // De bóveda no hay forma.
    pausa();
    brain.mark_folder(&casa, Some(Sensitivity::Vault)).unwrap();
    assert!(brain.release_to_ai(&contrato, true).is_err());
    assert_eq!(rutas(&p, "burofax"), nada);
}

/// El mismo texto en un sitio reservado lo reserva; y un secreto dentro no se
/// suelta ni a mano.
#[test]
fn una_copia_reservada_y_un_secreto_dentro_no_dejan_salir() {
    let p = Prueba::nueva("copias");
    p.archivo("Casa/contrato.txt", &contrato());
    p.archivo("Privado/contrato copia.txt", &contrato());
    p.archivo(
        "Casa/wifi.txt",
        &format!("{DNI} burofax\nDB_PASSWORD=hunter2hunter2\n"),
    );
    let mut brain = p.indexar(None);
    assert_eq!(rutas(&p, "burofax").len(), 2, "las dos copias, sin marcar");
    let privado = marks::folder_at(brain.store(), &p.ruta("Privado"), ahora())
        .unwrap()
        .unwrap();
    brain
        .mark_folder(&privado, Some(Sensitivity::Sensitive))
        .unwrap();
    assert!(rutas(&p, "burofax").is_empty(), "ni la que está sin marcar");

    let wifi = id(brain.store(), &p, "Casa/wifi.txt");
    assert_eq!(
        brain.store().sensitivity(&wifi).unwrap(),
        Sensitivity::Vault
    );
    brain
        .correct(&wifi, "sensitivity_level", Value::Text("sensitive".into()))
        .unwrap();
    assert!(brain.release_to_ai(&wifi, true).is_err());
    assert_eq!(brain.entity(&wifi).unwrap().ai, None);
}

/// Un paquete con algo reservado dentro no sale, aunque él sólo lleve números.
#[test]
fn un_paquete_con_algo_reservado_dentro_no_sale() {
    let p = Prueba::nueva("paquete");
    let parrafos: Vec<String> = (0..8)
        .map(|i| {
            format!(
                "Párrafo inventado número {i} del anexo, con bastante texto propio para que el \
                 enlazador lo reconozca dentro de otro documento más largo sin ninguna duda."
            )
        })
        .collect();
    let anexo = parrafos.join("\n\n");
    p.archivo("Privado/anexo.txt", &anexo);
    p.archivo(
        "Casa/paquete.txt",
        &format!("{}\n\n{anexo}\n\nFirmado, burofax.", contrato()),
    );
    let mut brain = p.indexar(None);
    let paquete = id(brain.store(), &p, "Casa/paquete.txt");
    let dentro = brain
        .store()
        .pointing_at(&paquete, Some(obrain_core::PART_OF), ahora())
        .unwrap();
    assert_eq!(dentro.len(), 1, "el enlazador ve el anexo dentro");
    assert_eq!(rutas(&p, "firmado"), ["Casa/paquete.txt"]);
    let privado = marks::folder_at(brain.store(), &p.ruta("Privado"), ahora())
        .unwrap()
        .unwrap();
    brain
        .mark_folder(&privado, Some(Sensitivity::Sensitive))
        .unwrap();
    assert!(rutas(&p, "firmado").is_empty());
}

/// Entre lo normal y lo tachado, lo que tiene todas las palabras va antes.
#[test]
fn lo_exacto_de_un_indice_va_antes_que_lo_parcial_del_otro() {
    let p = Prueba::nueva("orden");
    p.archivo("Casa/contrato.txt", &contrato());
    p.archivo(
        "Casa/nota.txt",
        "El inquilino llamó por la antelación del pago; no dijo nada más.",
    );
    drop(p.indexar(None));
    let r = por_la_puerta(&p, |s| {
        puerta::leer(
            s,
            None,
            "inquilino desistir burofax antelación",
            10,
            ahora(),
        )
    })
    .unwrap();
    assert!(!r.pasajes.is_empty());
    assert!(
        r.pasajes.iter().all(|x| x.nombre == "contrato.txt"),
        "{r:?}"
    );
}
