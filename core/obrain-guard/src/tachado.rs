//! **Tachar los números de un texto**, y saber cuándo no basta con tacharlos
//! ([ADR-0048](../../../docs/adr/0048-numeros-tachados-y-copia-sin-lo-reservado.md),
//! puntos 2 y 4).
//!
//! Aquí sólo hay texto: ni base ni entidades. Quién puede salir con sus números
//! tachados lo decide [`crate::soltable`].
//!
//! ## Buscar para tachar no es buscar para clasificar
//!
//! [`crate::content`] decide si un documento es sensible, y por eso es estricto:
//! avisar de más taparía medio disco. Aquí la decisión ya está tomada y lo caro
//! es lo contrario, así que esto busca **más ancho**: todos los hallazgos y no el
//! primero, en minúsculas, con guiones, puntos, saltos de línea o pegados a su
//! rótulo, y también lo que un rótulo dice que es un número aunque su dígito de
//! control no cuadre (un OCR que leyó un 8 donde había un 3). Tachar de más
//! cuesta un número de pedido; tachar de menos, una cuenta.
//!
//! La marca es fija por tipo: no dice cuántas cifras había ni cuáles eran las
//! últimas, porque «acaba en 1332» ya confirma una cuenta.

use crate::content;
use crate::rules::{SENSITIVE_SUBSTR, fold};
use std::ops::Range;

const IBAN: &str = "[IBAN tachado]";
const DNI: &str = "[DNI o NIE tachado]";
const CURP: &str = "[CURP tachada]";
const RFC: &str = "[RFC tachado]";
const CLABE: &str = "[CLABE tachada]";
const TARJETA: &str = "[tarjeta tachada]";
const CUENTA: &str = "[cuenta tachada]";
const PASAPORTE: &str = "[pasaporte tachado]";
const SOCIAL: &str = "[Seguridad Social tachada]";
const MRZ: &str = "[zona de pasaporte tachada]";
const NUMERO: &str = "[número tachado]";

/// Cuánto mide el IBAN de cada país. Sin la longitud, un IBAN seguido de una
/// palabra en mayúsculas se lee con la palabra dentro y su módulo no cuadra.
const IBAN_LARGO: &[(&str, usize)] = &[
    ("AD", 24),
    ("AE", 23),
    ("AT", 20),
    ("BE", 16),
    ("BG", 22),
    ("CH", 21),
    ("CY", 28),
    ("CZ", 24),
    ("DE", 22),
    ("DK", 18),
    ("EE", 20),
    ("ES", 24),
    ("FI", 18),
    ("FR", 27),
    ("GB", 22),
    ("GI", 23),
    ("GR", 27),
    ("HR", 21),
    ("HU", 28),
    ("IE", 22),
    ("IS", 26),
    ("IT", 27),
    ("LI", 21),
    ("LT", 20),
    ("LU", 20),
    ("LV", 21),
    ("MC", 27),
    ("MT", 31),
    ("NL", 18),
    ("NO", 15),
    ("PL", 28),
    ("PT", 25),
    ("RO", 24),
    ("RS", 22),
    ("SE", 24),
    ("SI", 19),
    ("SK", 24),
    ("SM", 27),
    ("TR", 26),
    ("UA", 29),
];

/// Un carácter del texto, como lo miran los buscadores.
struct Car {
    ini: usize,
    fin: usize,
    /// La letra o la cifra, en mayúscula y ASCII; `0` si no lo es.
    c: u8,
    /// Algo de una palabra, también `ñ` o `é`.
    palabra: bool,
    minuscula: bool,
    /// Puede ir entre dos grupos de un mismo número.
    sep: bool,
}

fn caracteres(texto: &str) -> Vec<Car> {
    texto
        .char_indices()
        .map(|(ini, ch)| {
            // Las cifras de ancho completo que dejan algunos PDF.
            let plano = match ch {
                '０'..='９' => char::from(b'0' + (ch as u32 - '０' as u32) as u8),
                _ => ch,
            };
            Car {
                ini,
                fin: ini + ch.len_utf8(),
                c: if plano.is_ascii_alphanumeric() {
                    plano.to_ascii_uppercase() as u8
                } else {
                    0
                },
                palabra: ch.is_alphanumeric(),
                minuscula: ch.is_lowercase(),
                sep: ch.is_whitespace()
                    || matches!(
                        ch,
                        '-' | '.'
                            | '\u{00AD}'
                            | '\u{200B}'..='\u{200D}'
                            | '\u{2010}'..='\u{2015}'
                            | '\u{2060}'
                            | '\u{FEFF}'
                            | '·'
                    ),
            }
        })
        .collect()
}

/// Cuántos separadores seguidos puede haber dentro de un número: los de un
/// salto de línea con su sangría, no los de una tabla.
const HUECO: usize = 4;

/// `n` letras o cifras desde `i`, saltando separadores, y el índice siguiente
/// al último. `None` si se cruza otra cosa.
fn tomar(cs: &[Car], i: usize, n: usize) -> Option<(Vec<u8>, usize)> {
    let mut out = Vec::with_capacity(n);
    let mut k = i;
    let mut hueco = 0;
    while out.len() < n {
        let car = cs.get(k)?;
        if car.c != 0 {
            out.push(car.c);
            hueco = 0;
        } else if car.sep && hueco < HUECO && !out.is_empty() {
            hueco += 1;
        } else {
            return None;
        }
        k += 1;
    }
    Some((out, k))
}

fn cifra_en(cs: &[Car], k: usize) -> bool {
    cs.get(k).is_some_and(|c| c.c.is_ascii_digit())
}

fn palabra_en(cs: &[Car], k: usize) -> bool {
    cs.get(k).is_some_and(|c| c.palabra)
}

fn iban(cs: &[Car], i: usize) -> Option<usize> {
    // Esto corre en cada letra del texto: lo barato primero.
    let cabeza = [cs[i].c, cs.get(i + 1)?.c];
    let sigue = cs.get(i + 2)?;
    if !(sigue.c.is_ascii_digit() || sigue.sep) {
        return None;
    }
    let largo = IBAN_LARGO
        .iter()
        .find(|(p, _)| p.as_bytes() == &cabeza[..])
        .map(|(_, l)| *l)?;
    let (v, fin) = tomar(cs, i, largo)?;
    let s = std::str::from_utf8(&v).ok()?;
    // Diez cifras o más en el cuerpo: «de 25 de octubre…» también son dos
    // letras y dos cifras, y el módulo 97 acierta por casualidad.
    (v[2..4].iter().all(u8::is_ascii_digit)
        && v[4..].iter().filter(|c| c.is_ascii_digit()).count() >= 10
        && content::iban_mod97(s))
    .then_some(fin)
}

fn curp(cs: &[Car], i: usize) -> Option<usize> {
    let (v, fin) = tomar(cs, i, 18)?;
    (!palabra_en(cs, fin) && content::curp_valida(&v)).then_some(fin)
}

fn rfc(cs: &[Car], i: usize) -> Option<usize> {
    let (v, fin) = tomar(cs, i, 13)?;
    (!palabra_en(cs, fin) && content::rfc_valido(&v)).then_some(fin)
}

/// DNI o NIE: ocho cifras y su letra, o `X`/`Y`/`Z`, siete y su letra.
fn dni(cs: &[Car], i: usize) -> Option<usize> {
    let (primero, valor) = match cs[i].c {
        b'X' => (1, Some(0u32)),
        b'Y' => (1, Some(1)),
        b'Z' => (1, Some(2)),
        c if c.is_ascii_digit() => (0, None),
        _ => return None,
    };
    let (v, fin) = tomar(cs, i, 9)?;
    let (cifras, letra) = (&v[primero..8], v[8]);
    if !cifras.iter().all(u8::is_ascii_digit) || palabra_en(cs, fin) {
        return None;
    }
    // Una letra suelta detrás de un espacio y en minúscula es una palabra («y»),
    // no la letra de un DNI.
    if cs[fin - 1].minuscula && fin >= 2 && cs[fin - 2].c == 0 {
        return None;
    }
    let n = cifras
        .iter()
        .fold(valor.unwrap_or(0), |n, d| n * 10 + (d - b'0') as u32);
    (content::DNI_LETRAS[(n % 23) as usize] == letra).then_some(fin)
}

/// `n` cifras desde `i` que no sigan en otra pegada.
fn cifras(cs: &[Car], i: usize, n: usize) -> Option<(String, usize)> {
    let (v, fin) = tomar(cs, i, n)?;
    if !v.iter().all(u8::is_ascii_digit) || cifra_en(cs, fin) {
        return None;
    }
    Some((String::from_utf8(v).ok()?, fin))
}

/// La cuenta española de veinte cifras, la que va dentro de un IBAN: dos
/// dígitos de control, uno por la entidad y la oficina y otro por la cuenta.
fn ccc(cs: &[Car], i: usize) -> Option<usize> {
    let (d, fin) = cifras(cs, i, 20)?;
    let control = |s: &str| {
        let suma: u32 = s
            .bytes()
            .zip([1u32, 2, 4, 8, 5, 10, 9, 7, 3, 6])
            .map(|(c, p)| (c - b'0') as u32 * p)
            .sum();
        match 11 - suma % 11 {
            11 => 0,
            10 => 1,
            x => x,
        }
    };
    let dc = |k: usize| (d.as_bytes()[k] - b'0') as u32;
    let ok = d.bytes().any(|c| c != b'0')
        && control(&format!("00{}", &d[..8])) == dc(8)
        && control(&d[10..]) == dc(9);
    ok.then_some(fin)
}

fn clabe(cs: &[Car], i: usize) -> Option<usize> {
    let (d, fin) = cifras(cs, i, 18)?;
    content::clabe_valida(&d).then_some(fin)
}

fn tarjeta(cs: &[Car], i: usize) -> Option<usize> {
    // El primer grupo, de cuatro cifras seguidas: así una fila de números
    // sueltos no es una tarjeta (ver `content::find_card`).
    if !(0..4).all(|k| cifra_en(cs, i + k)) {
        return None;
    }
    [19, 18, 17, 16, 15, 14, 13].into_iter().find_map(|n| {
        let (d, fin) = cifras(cs, i, n)?;
        (content::emisor_conocido(&d) && content::luhn(&d)).then_some(fin)
    })
}

/// Rótulos que dicen que lo que sigue es un número que se tacha, con su marca.
/// Plegados, sin acentos.
const ROTULOS: &[(&str, &str)] = &[
    ("iban", IBAN),
    ("dni", DNI),
    ("nie", DNI),
    ("nif", DNI),
    ("documento nacional de identidad", DNI),
    ("numero de identidad de extranjero", DNI),
    ("curp", CURP),
    ("rfc", RFC),
    ("clabe", CLABE),
    ("cuenta", CUENTA),
    ("cuenta bancaria", CUENTA),
    ("cuenta corriente", CUENTA),
    ("tarjeta", TARJETA),
    ("tarjeta de credito", TARJETA),
    ("tarjeta de debito", TARJETA),
    ("pasaporte", PASAPORTE),
    ("passport", PASAPORTE),
    ("nss", SOCIAL),
    ("nuss", SOCIAL),
    ("naf", SOCIAL),
    ("imss", SOCIAL),
    ("seguro social", SOCIAL),
    ("seguridad social", SOCIAL),
    ("afiliacion", SOCIAL),
];

/// Lo que puede ir entre el rótulo y su número.
const RELLENO: &[&str] = &[
    "n",
    "no",
    "nº",
    "n°",
    "num",
    "numero",
    "number",
    "o",
    "de",
    "es",
    "el",
    "con",
    "nie",
    "nif",
    "dni",
    "iban",
    "cif",
    "bancaria",
    "corriente",
    "espanol",
    "espanola",
    "mexicano",
    "mexicana",
    "s",
    "a",
    "la",
    "imss",
];

/// Los números que anuncia un rótulo, cuadre o no su dígito de control.
fn con_rotulo(texto: &str, out: &mut Vec<Hallazgo>) {
    // Las palabras, por su sitio. Se pliegan sólo las que se miran: con un
    // texto largo, plegarlas todas es casi todo lo que tarda esto.
    let mut palabras: Vec<Range<usize>> = Vec::new();
    let mut ini = None;
    for (i, ch) in texto.char_indices().chain([(texto.len(), ' ')]) {
        match (ini, ch.is_alphanumeric() || matches!(ch, 'º' | '°')) {
            (None, true) => ini = Some(i),
            (Some(a), false) => {
                palabras.push(a..i);
                ini = None;
            }
            _ => {}
        }
    }
    let plegada = |r: &Range<usize>| fold(&texto[r.clone()]);
    for i in 0..palabras.len() {
        // Sin un rótulo que empiece por esta letra no hay nada que mirar.
        // Ninguno empieza por una que pueda llevar acento.
        let inicial = texto.as_bytes()[palabras[i].start].to_ascii_lowercase();
        for (rotulo, marca) in ROTULOS {
            if rotulo.as_bytes()[0] != inicial {
                continue;
            }
            // «cuentas», «tarjetas»: también en plural.
            let igual = |w: &str, p: &str| w == p || w.strip_suffix('s') == Some(p);
            let largo = rotulo.split(' ').count();
            let casa = rotulo
                .split(' ')
                .enumerate()
                .all(|(k, p)| palabras.get(i + k).is_some_and(|r| igual(&plegada(r), p)));
            if !casa {
                continue;
            }
            let mut j = i + largo;
            let tope = j + 5;
            while j < tope
                && palabras
                    .get(j)
                    .is_some_and(|r| RELLENO.contains(&plegada(r).as_str()))
            {
                j += 1;
            }
            // Desde ahí, los grupos con cifras (y una letra de control suelta)
            // que no estén separados por otra cosa que separadores.
            let desde = j;
            while let Some(r) = palabras.get(j) {
                let w = &texto[r.clone()];
                let junto = j == desde
                    || texto[palabras[j - 1].end..r.start]
                        .chars()
                        .all(|c| (c.is_whitespace() && c != '\n') || matches!(c, '-' | '.' | '/'));
                let vale = w.contains(|c: char| c.is_ascii_digit())
                    || (w.len() <= 2 && !w.contains(char::is_lowercase));
                if !junto || !vale {
                    break;
                }
                j += 1;
            }
            let total: usize = palabras[desde..j]
                .iter()
                .map(|r| texto[r.clone()].bytes().filter(u8::is_ascii_digit).count())
                .sum();
            if total >= 6 {
                out.push(Hallazgo {
                    tramo: palabras[desde].start..palabras[j - 1].end,
                    marca,
                });
            }
        }
    }
}

/// Las zonas MRZ: llevan juntos el número, el nombre y la fecha de nacimiento.
/// Se tacha la palabra que trae la fecha que cuadra, toda la que use sus flechas
/// de relleno (aunque un dígito esté mal leído), y las que tenga al lado en su
/// línea hechas de las mismas letras: un OCR mete espacios donde no los hay.
fn zonas_mrz(texto: &str, out: &mut Vec<Hallazgo>) {
    let fecha = content::find_mrz(texto);
    if fecha.is_none() && !texto.contains("<<") {
        return;
    }
    let mut ini = 0;
    for linea in texto.split_inclusive('\n') {
        let mut palabras: Vec<Range<usize>> = Vec::new();
        for trozo in linea.split_inclusive(char::is_whitespace) {
            let largo = trozo.trim_end().len();
            if largo > 0 {
                palabras.push(ini..ini + largo);
            }
            ini += trozo.len();
        }
        let de_mrz = |r: &Range<usize>| {
            texto[r.clone()]
                .bytes()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'<')
        };
        for (i, r) in palabras.iter().enumerate() {
            let con_fecha = fecha
                .as_ref()
                .is_some_and(|f| f.start < r.end && r.start < f.end);
            if !con_fecha && !texto[r.clone()].contains("<<") {
                continue;
            }
            let antes = palabras[..i].iter().rev().take_while(|r| de_mrz(r));
            let despues = palabras[i + 1..].iter().take_while(|r| de_mrz(r));
            out.push(Hallazgo {
                tramo: antes.last().unwrap_or(r).start..despues.last().unwrap_or(r).end,
                marca: MRZ,
            });
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Hallazgo {
    tramo: Range<usize>,
    marca: &'static str,
}

/// Todos los números de `texto` que se tachan, en orden y sin solaparse.
fn hallazgos(texto: &str) -> Vec<Hallazgo> {
    let cs = caracteres(texto);
    let mut todos: Vec<Hallazgo> = Vec::new();
    for i in 0..cs.len() {
        if cs[i].c == 0 {
            continue;
        }
        let pegado = i > 0 && cs[i - 1].palabra;
        let tras_cifra = i > 0 && cs[i - 1].c.is_ascii_digit();
        let mut hallado = |fin: Option<usize>, marca| {
            if let Some(fin) = fin {
                todos.push(Hallazgo {
                    tramo: cs[i].ini..cs[fin - 1].fin,
                    marca,
                });
            }
        };
        if cs[i].c.is_ascii_alphabetic() {
            // Pegado a su rótulo también («IBANES91…», «NIEX1234567L»): estos
            // tres llevan forma y dígito de sobra para no necesitar frontera.
            hallado(iban(&cs, i), IBAN);
            hallado(dni(&cs, i), DNI);
            // Los dos empiezan por cuatro letras; se mira aquí porque casi
            // ninguna palabra seguida de cifras lo hace, y esto corre en cada una.
            if !pegado && tomar(&cs, i, 5).is_some_and(|(v, _)| v[4].is_ascii_digit()) {
                hallado(curp(&cs, i), CURP);
                hallado(rfc(&cs, i), RFC);
            }
        } else if !tras_cifra {
            hallado(dni(&cs, i), DNI);
            hallado(ccc(&cs, i), CUENTA);
            hallado(clabe(&cs, i), CLABE);
            hallado(tarjeta(&cs, i), TARJETA);
        }
    }
    con_rotulo(texto, &mut todos);
    // Estos dos no sueltan un documento por sí solos (ver `soltable::NUMEROS`),
    // pero en uno que el usuario libera se tachan como los demás.
    let mut desde = 0;
    while let Some(r) = content::find_nss(&texto[desde..]) {
        todos.push(Hallazgo {
            tramo: desde + r.start..desde + r.end,
            marca: SOCIAL,
        });
        desde += r.end;
    }
    zonas_mrz(texto, &mut todos);
    // Lo que se solapa es un solo tachón: el de más a la izquierda da la marca.
    todos.sort_by(|a, b| {
        a.tramo
            .start
            .cmp(&b.tramo.start)
            .then(b.tramo.end.cmp(&a.tramo.end))
    });
    let mut out: Vec<Hallazgo> = Vec::new();
    for h in todos {
        match out.last_mut() {
            Some(u) if h.tramo.start < u.tramo.end => u.tramo.end = u.tramo.end.max(h.tramo.end),
            _ => out.push(h),
        }
    }
    out
}

/// ¿Queda en `texto` algún número de los que se tachan, para cualquiera de los
/// dos juegos de buscadores?
pub fn queda_algo(texto: &str) -> bool {
    !hallazgos(texto).is_empty() || !content::sensitive_rules(texto).is_empty()
}

/// `texto` con todos sus números tachados, **o `None` si después de tachar
/// queda alguno**: entonces lo que lo contiene no puede salir (ADR-0048,
/// punto 4).
pub fn tachar(texto: &str) -> Option<String> {
    let mut out = pasada(texto);
    // Quitar un número puede dejar juntos dos trozos que forman otro.
    for _ in 0..3 {
        if !queda_algo(&out) {
            return Some(out);
        }
        out = pasada(&out);
    }
    (!queda_algo(&out)).then_some(out)
}

fn pasada(texto: &str) -> String {
    let mut out = String::with_capacity(texto.len());
    let mut desde = 0;
    for h in hallazgos(texto) {
        out.push_str(&texto[desde..h.tramo.start]);
        out.push_str(h.marca);
        desde = h.tramo.end;
    }
    out.push_str(&texto[desde..]);
    out
}

/// Un nombre, una ruta o una colección, tachados. Nunca falla: si no se puede
/// garantizar que no quede nada, no se enseña nada de él.
pub fn tachar_nombre(nombre: &str) -> String {
    tachar(nombre).unwrap_or_else(|| NUMERO.to_string())
}

// ───────────────────────────────────────────────────────── palabras de freno

/// Lo que sólo dice quien **es** ese documento: con una vez basta. Salud,
/// nómina y extracto de banco.
const FRENO_SEGURO: &[&str] = &[
    "historia clinica",
    "historial clinico",
    "historial medico",
    "informe medico",
    "informe clinico",
    "informe de alta",
    "informe de urgencias",
    "alta hospitalaria",
    "receta medica",
    "juicio clinico",
    "juicio diagnostico",
    "diagnostico principal",
    "diagnostico:",
    "anamnesis",
    "exploracion fisica",
    "motivo de consulta",
    "motivo de ingreso",
    "antecedentes personales",
    "antecedentes familiares",
    "hemograma",
    "hemoglobina",
    "leucocitos",
    "analisis clinicos",
    "analitica de sangre",
    "resonancia magnetica",
    "ecografia",
    "radiografia",
    "anatomia patologica",
    "tarjeta sanitaria",
    "medical record",
    "medical report",
    "discharge summary",
    "liquido a percibir",
    "liquido total a percibir",
    "total devengado",
    "total a deducir",
    "total deducciones",
    "total percepciones",
    "neto a pagar",
    "neto a percibir",
    "recibo de salarios",
    "recibo individual justificativo",
    "recibo de nomina",
    "net pay",
    "gross pay",
    "payslip",
    "extracto bancario",
    "extracto de cuenta",
    "extracto de movimientos",
    "estado de cuenta",
    "saldo anterior",
    "saldo inicial",
    "saldo final",
    "bank statement",
    "opening balance",
    "credencial para votar",
    "instituto nacional electoral",
];

/// Palabras de salud que en otro documento aparecen de paso: frenan como título
/// o repetidas.
const FRENO_SALUD: &[&str] = &[
    "diagnostic",
    "diagnosis",
    "paciente",
    "patient",
    "sintoma",
    "medicacion",
    "medicamento",
    "farmaco",
    "enfermedad",
    "patologi",
    "psicolog",
    "psiquiatr",
    "embarazo",
    "oncolog",
    "cirugia",
    "quirurgic",
    "clinica",
    "clinico",
    "hospital",
    "urgencias",
    "alergia",
    "posologia",
    "dosis",
    "vacuna",
    "discapacidad",
    "salud mental",
    "incapacidad temporal",
    "baja medica",
    "medico",
    "laboratorio",
    "mg/dl",
];

/// Documentos de identidad. Un contrato los menciona («con pasaporte nº…»), así
/// que repetidos no dicen nada hasta la tercera; como título, sí.
const FRENO_IDENTIDAD: &[&str] = &[
    "documento nacional de identidad",
    "national identity card",
    "tarjeta de residencia",
    "permiso de residencia",
    "residence permit",
    "permiso de conduc",
    "driving licence",
    "fecha de nacimiento",
    "date of birth",
];

/// Una línea así de corta es un título o el rótulo de un campo.
const TITULO: usize = 60;
/// Lo primero que dice un documento, cuando su texto no trae líneas.
const CABECERA: usize = 80;

/// ¿Dice este texto que **es** un documento de salud, una nómina, un documento
/// de identidad o un extracto de banco? (ADR-0048, punto 2.)
///
/// Es lo que impide que tachar el DNI de un informe médico lo suelte: hoy ese
/// informe es sensible sólo por su DNI. **No atrapa todo**, y ante la duda
/// frena: un contrato frenado de más se libera con un clic, un diagnóstico que
/// salió no se recoge.
pub fn frena(texto: &str) -> bool {
    // Una zona MRZ con un dígito mal leído no es una zona MRZ para `content`,
    // pero esas flechas no las escribe nadie más.
    if texto.contains("<<<") {
        return true;
    }
    let lineas: Vec<String> = llano(texto);
    let corrido = lineas.join(" ");
    let cabecera: String = corrido.chars().take(CABECERA).collect();
    let titulo = |t: &str| {
        en(&cabecera, t) > 0
            || lineas
                .iter()
                .any(|l| l.chars().count() <= TITULO && en(l, t) > 0)
    };
    if FRENO_SEGURO.iter().any(|t| en(&corrido, t) > 0) {
        return true;
    }
    if FRENO_SALUD
        .iter()
        .any(|t| en(&corrido, t) >= 2 || titulo(t))
    {
        return true;
    }
    // Varias palabras de salud distintas, aunque cada una salga una vez.
    if FRENO_SALUD.iter().filter(|t| en(&corrido, t) > 0).count() >= 3 {
        return true;
    }
    let (identidad, dinero): (Vec<&str>, Vec<&str>) = SENSITIVE_SUBSTR
        .iter()
        .chain(FRENO_IDENTIDAD)
        .partition(|t| es_identidad(t));
    dinero.iter().any(|t| en(&corrido, t) >= 2 || titulo(t))
        || identidad.iter().any(|t| {
            en(&corrido, t) >= 3
                || lineas
                    .iter()
                    .any(|l| l.chars().count() <= TITULO && en(l, t) > 0)
        })
}

fn es_identidad(t: &str) -> bool {
    FRENO_IDENTIDAD.contains(&t)
        || matches!(
            t,
            "pasaporte" | "passport" | "cedula" | "carnet de identidad" | "licencia de conducir"
        )
}

/// Cuántas veces empieza una palabra de `texto` por `t`.
fn en(texto: &str, t: &str) -> usize {
    texto
        .match_indices(t)
        .filter(|(i, _)| {
            !texto[..*i]
                .chars()
                .next_back()
                .is_some_and(char::is_alphanumeric)
        })
        .count()
}

/// Las líneas del texto como las lee una persona: sin acentos ni mayúsculas,
/// con las palabras partidas por un guion juntas otra vez, sin ligaduras y con
/// los rótulos `N Ó M I N A` leídos como palabra.
fn llano(texto: &str) -> Vec<String> {
    let mut limpio = String::with_capacity(texto.len());
    for ch in texto.chars() {
        match ch {
            // Acentos sueltos (el texto descompuesto de algunos PDF) y
            // caracteres que no se ven.
            '\u{0300}'..='\u{036F}'
            | '\u{00AD}'
            | '\u{200B}'..='\u{200D}'
            | '\u{2060}'
            | '\u{FEFF}' => {}
            'ﬁ' => limpio.push_str("fi"),
            'ﬂ' => limpio.push_str("fl"),
            '\r' => {}
            c => limpio.push(c),
        }
    }
    let limpio = fold(&limpio).replace("-\n", "");
    limpio
        .lines()
        .map(|l| {
            let palabras: Vec<&str> = l.split_whitespace().collect();
            let sueltas = palabras
                .iter()
                .filter(|p| p.chars().count() == 1 && p.chars().all(char::is_alphabetic))
                .count();
            if sueltas >= 5 && sueltas * 3 >= palabras.len() * 2 {
                // Con dos espacios entre palabras se conservan; con uno, se
                // pega todo y los términos de una palabra siguen casando.
                l.split("  ")
                    .map(|p| p.split_whitespace().collect::<String>())
                    .filter(|p| !p.is_empty())
                    .collect::<Vec<_>>()
                    .join(" ")
            } else {
                palabras.join(" ")
            }
        })
        .filter(|l| !l.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(s: &str) -> String {
        tachar(s).unwrap_or_else(|| panic!("no se pudo tachar: {s}"))
    }

    #[test]
    fn se_tachan_todos_y_no_el_primero() {
        assert_eq!(
            t(
                "Casero: ES91 2100 0418 4502 0005 1332. Inquilino: 12345678Z, \
               cuenta GB82 WEST 1234 5698 7654 32 y NIE X1234567L."
            ),
            "Casero: [IBAN tachado]. Inquilino: [DNI o NIE tachado], \
             cuenta [IBAN tachado] y NIE [DNI o NIE tachado]."
        );
    }

    /// Lo que `content` no ve por estar escrito de otra manera, aquí sí.
    #[test]
    fn se_tachan_las_formas_en_que_se_escriben_de_verdad() {
        for (texto, espera) in [
            (
                "ES9121000418450200051332 ANA RUIZ",
                "[IBAN tachado] ANA RUIZ",
            ),
            (
                "ES91 2100 0418 4502 0005 1332 TITULAR",
                "[IBAN tachado] TITULAR",
            ),
            ("es91-2100-0418-4502-0005-1332", "[IBAN tachado]"),
            (
                "ES91 2100 0418\n   4502 0005 1332 fin",
                "[IBAN tachado] fin",
            ),
            (
                "ES91\u{a0}2100\u{a0}0418\u{a0}4502\u{a0}0005\u{a0}1332",
                "[IBAN tachado]",
            ),
            ("IBANES9121000418450200051332", "IBAN[IBAN tachado]"),
            ("CCC 2100 0418 45 0200051332", "CCC [cuenta tachada]"),
            (
                "D. Luis, 12.345.678-Z, vecino",
                "D. Luis, [DNI o NIE tachado], vecino",
            ),
            ("con 12345678z y", "con [DNI o NIE tachado] y"),
            ("X-1234567-L", "[DNI o NIE tachado]"),
            ("NIEX1234567L", "NIE[DNI o NIE tachado]"),
            ("curp ruaa900515mjcznn01.", "curp [CURP tachada]."),
            ("RUAA-900515-A18", "[RFC tachado]"),
            (
                "Transferir a 012180001234567899",
                "Transferir a [CLABE tachada]",
            ),
            (
                "4111-1111-1111-1111 cad. 12/27",
                "[tarjeta tachada] cad. 12/27",
            ),
        ] {
            assert_eq!(t(texto), espera, "{texto}");
        }
    }

    /// Un OCR lee un 8 por un 3 y el dígito de control ya no cuadra. Si al lado
    /// pone qué es, se tacha igual.
    #[test]
    fn lo_que_anuncia_su_rotulo_se_tacha_aunque_no_cuadre() {
        for (texto, espera) in [
            ("DNI nº 12345679Z.", "DNI nº [DNI o NIE tachado]."),
            (
                "IBAN: ES91 2100 0418 4502 0005 1333",
                "IBAN: [IBAN tachado]",
            ),
            (
                "con pasaporte número AAB123456, y",
                "con pasaporte número [pasaporte tachado], y",
            ),
            (
                "Cuenta corriente 2100 0418 40 0200051332",
                "Cuenta corriente [cuenta tachada]",
            ),
        ] {
            assert_eq!(t(texto), espera, "{texto}");
        }
    }

    #[test]
    fn lo_demas_se_queda_como_estaba() {
        for s in [
            "Málaga, 25 de octubre de 2026. Renta: 850,00 € al mes, 2 meses de fianza.",
            "Avisar con 30 días de antelación al 612 345 678 (Ana Ruiz, C/ Larga 12, 29001).",
            "Factura 20240115 por la cuenta de 2024. La tarjeta caduca en 12/27.",
            "Artículo 11 de la Ley 29/1994, de 24 de noviembre.",
        ] {
            assert_eq!(t(s), s);
        }
    }

    /// La marca no puede volver a parecer un número, y tachar dos veces es lo
    /// mismo que una.
    #[test]
    fn tachar_es_estable_y_no_deja_nada() {
        let s = "DNI 12345678Z NIE X1234567L 29001 ES9121000418450200051332 4111111111111111 \
                 012180001234567899 RUAA900515MJCZNN01 RUAA900515A18";
        let una = t(s);
        assert!(!queda_algo(&una), "{una}");
        assert_eq!(t(&una), una);
        assert!(
            una.chars().filter(char::is_ascii_digit).count() <= 5,
            "{una}"
        );
    }

    /// En lo que el usuario libera —una nómina, un pasaporte— también se tachan
    /// los números que por sí solos nunca sueltan nada.
    #[test]
    fn la_seguridad_social_y_la_zona_mrz_tambien() {
        for (texto, espera) in [
            (
                "Nº afiliación S.S.: 28 12345678 40. Base 1.200,00",
                "Nº afiliación S.S.: [Seguridad Social tachada]. Base 1.200,00",
            ),
            (
                "NAF 28/12345678/40 y NSS (IMSS): 12345678903",
                "NAF [Seguridad Social tachada] y NSS (IMSS): [Seguridad Social tachada]",
            ),
            (
                "PASSPORT\nP<UTOERIKSSON<<ANNA<MARIA<<<<<<<<<<<<<<<<<<<\n\
                 L898902C36UTO7408122F1204159ZE184226B<<<<<10\nfin",
                "PASSPORT\n[zona de pasaporte tachada]\n[zona de pasaporte tachada]\nfin",
            ),
            (
                "L898902C36 UTO 7408122F 1204159 ZE184226B<<<<<10\nfin",
                "[zona de pasaporte tachada]\nfin",
            ),
        ] {
            assert_eq!(t(texto), espera, "{texto}");
        }
    }

    /// La red de abajo: lo que un buscador ve y el otro no sabe tachar no se
    /// devuelve a medio tachar.
    #[test]
    fn si_queda_algo_no_se_devuelve_nada() {
        let s = "RFC de prueba. A&RU900515AB8.";
        assert_eq!(content::sensitive_rules(s), ["contenido:rfc"]);
        assert_eq!(tachar(s), None);
        assert_eq!(tachar_nombre(s), NUMERO);
    }

    #[test]
    fn los_nombres_tambien() {
        assert_eq!(
            tachar_nombre("Expedientes/consultaExpte_X1234567L_29.pdf"),
            "Expedientes/consultaExpte_[DNI o NIE tachado]_29.pdf"
        );
    }

    #[test]
    fn frena_lo_que_dice_ser_de_salud_una_nomina_un_extracto_o_una_identidad() {
        for s in [
            "Hospital de Prueba\nServicio de Digestivo\nPaciente: Ana Ruiz  DNI 12345678Z\n\
             Se recomienda dieta y revisión en seis meses.",
            "Ana Ruiz, 12345678Z. Acude por dolor. Juicio clínico: gastritis crónica.",
            "EMPRESA DE PRUEBA SL\nTrabajador: Ana Ruiz 12345678Z\nTotal devengado 1.500,00\n\
             Líquido a percibir 1.200,00",
            "N Ó M I N A\nAna Ruiz 12345678Z enero",
            "No\u{301}mina de enero\nAna Ruiz 12345678Z",
            "Movimientos de enero de Ana Ruiz, 12345678Z. Saldo anterior 20,00. Compra 5,00.",
            "REINO DE ESPAÑA\nDOCUMENTO NACIONAL DE IDENTIDAD\nRUIZ\nANA\n12345678Z",
            "IDESPAAA000000412345678Z<<<<<<\nRUIZ<<ANA<<<<",
            "Estimada Ana: le confirmamos la cita con psi-\ncología y el tratamiento. Traiga su \
             medicación. Su psicóloga la espera. DNI 12345678Z",
        ] {
            assert!(frena(s), "{s}");
        }
    }

    #[test]
    fn no_frena_un_contrato_que_solo_lo_menciona() {
        for s in [
            "CONTRATO DE ARRENDAMIENTO DE VIVIENDA\nEn Málaga, a 1 de septiembre de 2026, \
             REUNIDOS de una parte D. Luis Pérez, con DNI 12345678Z, y de otra Dña. Ana Ruiz, \
             con pasaporte AAB123456, mayores de edad, que aporta su última nómina como garantía.\n\
             PRIMERA. La renta es de 850 euros, que se pagan en la cuenta \
             ES91 2100 0418 4502 0005 1332.\nSEGUNDA. El inquilino avisará con 30 días.",
            "Factura de internet\nTitular: Ana Ruiz, 12345678Z\nSe cargará en ES91 2100 0418 4502 \
             0005 1332 el día 5. Tratamiento de datos según el RGPD.",
        ] {
            assert!(!frena(s), "{s}");
        }
    }
}
