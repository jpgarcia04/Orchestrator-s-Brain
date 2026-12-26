//! Señales de **contenido**, sobre el texto que M2 ya extrajo.
//!
//! Este módulo **no abre ningún archivo**. Lee la tabla `chunks`, que es una
//! proyección que ya existe. Es lo que le permite correr después de M2 sin
//! reabrir 460 archivos y, sobre todo, sin poder hidratar nada de OneDrive ni
//! por accidente: no tiene acceso al disco.
//!
//! ## La regla que gobierna el módulo entero
//!
//! **Ninguna señal viaja con el texto que la disparó.** [`Signal`] no tiene
//! campo para el fragmento encontrado, y eso es deliberado: un clasificador
//! que copia la clave de API que acaba de encontrar dentro del registro de
//! auditoría —que es append-only e inmutable por I1/I4— habría creado una fuga
//! permanente mientras intentaba evitarla. La evidencia que se guarda es
//! *dónde mirar*: identificador de regla y ordinal del fragmento.
//!
//! ## Por qué casi todas las reglas llevan suma de verificación
//!
//! «Veinte dígitos seguidos» está en cualquier volcado de datos. Un IBAN,
//! en cambio, lleva un módulo 97 y un DNI español una letra de control
//! calculada: comprobarlos convierte una heurística con 4 % de falsos
//! positivos en algo que se equivoca una vez entre miles. Cuando una señal no
//! tiene forma de verificarse, se apoya en un prefijo que ningún texto humano
//! produce por casualidad (`AKIA`, `ghp_`, `-----BEGIN`).

use crate::rules::Signal;
use obrain_core::Sensitivity;
use std::ops::Range;

/// La señal más fuerte que aparezca en el texto, o `None`.
///
/// Las de bóveda se comprueban primero y cortan: si hay una clave privada
/// dentro, da igual que además haya un IBAN.
pub fn scan(text: &str) -> Option<Signal> {
    locate(text).map(|(s, _)| s)
}

/// Como [`scan`], y además **dónde**: el tramo de bytes de `text` que disparó
/// la señal.
///
/// El tramo no viaja al log —la evidencia sigue siendo una dirección, regla y
/// fragmento—: se recalcula al enseñar el «¿por qué?», sobre el texto que ya
/// está en `chunks`, para marcarlo en la vista previa como los vencimientos.
pub fn locate(text: &str) -> Option<(Signal, Range<usize>)> {
    vault_signal(text).or_else(|| sensitive_signal(text))
}

// ────────────────────────────────────────────────────────────────── bóveda

fn vault_signal(text: &str) -> Option<(Signal, Range<usize>)> {
    // Una clave privada en PEM no se puede confundir con nada.
    if let Some(r) = find_pem(text) {
        return Some((
            sig("contenido:clave-privada-pem", Sensitivity::Vault, 0.99),
            r,
        ));
    }
    if let Some(r) = prefix_then_run(text, "AKIA", 16, 16, is_upper_alnum) {
        return Some((sig("contenido:clave-de-aws", Sensitivity::Vault, 0.95), r));
    }
    for p in ["ghp_", "gho_", "ghu_", "ghs_", "ghr_"] {
        if let Some(r) = prefix_then_run(text, p, 30, 255, is_token_char) {
            return Some((
                sig("contenido:token-de-github", Sensitivity::Vault, 0.95),
                r,
            ));
        }
    }
    for p in ["xoxb-", "xoxp-", "xoxa-", "xoxs-", "xoxr-"] {
        if let Some(r) = prefix_then_run(text, p, 10, 255, |c| is_token_char(c) || c == b'-') {
            return Some((sig("contenido:token-de-slack", Sensitivity::Vault, 0.95), r));
        }
    }
    if let Some(r) = prefix_then_run(text, "AIza", 35, 35, is_token_char) {
        return Some((
            sig("contenido:clave-de-google", Sensitivity::Vault, 0.95),
            r,
        ));
    }
    // `sk-` es corto; lo que lo hace fiable es exigir 32 caracteres de token
    // detrás sin un espacio.
    if let Some(r) = prefix_then_run(text, "sk-", 32, 255, is_token_char) {
        return Some((
            sig("contenido:clave-de-modelo", Sensitivity::Vault, 0.90),
            r,
        ));
    }
    if let Some(r) = find_jwt(text) {
        return Some((sig("contenido:jwt", Sensitivity::Vault, 0.85), r));
    }
    if let Some(r) = find_env_secret(text) {
        return Some((
            sig("contenido:variable-con-secreto", Sensitivity::Vault, 0.90),
            r,
        ));
    }
    if let Some(r) = find_url_password(text) {
        return Some((
            sig("contenido:url-con-contrasena", Sensitivity::Vault, 0.85),
            r,
        ));
    }
    None
}

// ────────────────────────────────────────────────────────────────── sensible

fn sensitive_signal(text: &str) -> Option<(Signal, Range<usize>)> {
    if let Some(r) = find_iban(text) {
        return Some((sig("contenido:iban", Sensitivity::Sensitive, 0.90), r));
    }
    if let Some(r) = find_dni(text) {
        return Some((sig("contenido:dni-o-nie", Sensitivity::Sensitive, 0.85), r));
    }
    if let Some(r) = find_curp(text) {
        return Some((sig("contenido:curp", Sensitivity::Sensitive, 0.85), r));
    }
    if let Some(r) = find_mrz(text) {
        return Some((sig("contenido:zona-mrz", Sensitivity::Sensitive, 0.85), r));
    }
    if let Some(r) = find_rfc(text) {
        return Some((sig("contenido:rfc", Sensitivity::Sensitive, 0.80), r));
    }
    if let Some(r) = find_clabe(text) {
        return Some((sig("contenido:clabe", Sensitivity::Sensitive, 0.85), r));
    }
    if let Some(r) = find_nss(text) {
        return Some((
            sig("contenido:seguridad-social", Sensitivity::Sensitive, 0.80),
            r,
        ));
    }
    if let Some(r) = find_card(text) {
        return Some((
            sig("contenido:tarjeta-de-pago", Sensitivity::Sensitive, 0.80),
            r,
        ));
    }
    None
}

/// **Todas** las reglas sensibles que dispara un texto, no sólo la primera.
///
/// [`scan`] da la señal que gana, y con ella no se puede decidir si un
/// documento está protegido *sólo* por números: un IBAN delante esconde que
/// además hay una zona MRZ (ADR-0048, «el log no dice por qué»).
pub fn sensitive_rules(text: &str) -> Vec<&'static str> {
    type Buscador = fn(&str) -> Option<Range<usize>>;
    let reglas: [(&'static str, Buscador); 8] = [
        ("contenido:iban", find_iban),
        ("contenido:dni-o-nie", find_dni),
        ("contenido:curp", find_curp),
        ("contenido:zona-mrz", find_mrz),
        ("contenido:rfc", find_rfc),
        ("contenido:clabe", find_clabe),
        ("contenido:seguridad-social", find_nss),
        ("contenido:tarjeta-de-pago", find_card),
    ];
    reglas
        .into_iter()
        .filter(|(_, busca)| busca(text).is_some())
        .map(|(regla, _)| regla)
        .collect()
}

/// ¿Hay algo de bóveda en este texto?
pub fn has_vault_signal(text: &str) -> bool {
    vault_signal(text).is_some()
}

/// `-----BEGIN … PRIVATE KEY-----`: de la cabecera al final de su marcador.
fn find_pem(text: &str) -> Option<Range<usize>> {
    let fin_marca = "PRIVATE KEY-----";
    if !(text.contains("-----BEGIN") && text.contains(fin_marca)) {
        return None;
    }
    let i = text.find("-----BEGIN")?;
    let f = text[i..]
        .find(fin_marca)
        .map_or(i + "-----BEGIN".len(), |k| i + k + fin_marca.len());
    Some(i..f)
}

const fn sig(rule: &'static str, level: Sensitivity, confidence: f64) -> Signal {
    Signal {
        rule,
        level,
        confidence,
    }
}

// ──────────────────────────────────────────────────────────── primitivas

fn is_upper_alnum(c: u8) -> bool {
    c.is_ascii_digit() || c.is_ascii_uppercase()
}

/// Alfabeto de los tokens de proveedor y de base64url.
fn is_token_char(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_' || c == b'-'
}

/// ¿Hay un `prefix` seguido de entre `min` y `max` caracteres de `pred`?
///
/// El límite superior importa tanto como el inferior: `AKIA` seguido de 200
/// mayúsculas es un volcado hexadecimal, no una credencial de AWS.
fn prefix_then_run(
    text: &str,
    prefix: &str,
    min: usize,
    max: usize,
    pred: fn(u8) -> bool,
) -> Option<Range<usize>> {
    let b = text.as_bytes();
    text.match_indices(prefix).find_map(|(i, _)| {
        let start = i + prefix.len();
        let mut n = 0;
        while start + n < b.len() && pred(b[start + n]) {
            n += 1;
        }
        (n >= min && n <= max).then_some(i..start + n)
    })
}

/// `eyJ…·eyJ…·` — cabecera y cuerpo de un JWT, ambos base64 de un `{`.
fn find_jwt(text: &str) -> Option<Range<usize>> {
    let b = text.as_bytes();
    text.match_indices("eyJ").find_map(|(i, _)| {
        let mut j = i;
        while j < b.len() && is_token_char(b[j]) {
            j += 1;
        }
        // cabecera de al menos 10 caracteres, y detrás un punto y otro `eyJ`
        (j - i >= 10 && b.get(j) == Some(&b'.') && b[j + 1..].starts_with(b"eyJ")).then_some(i..j)
    })
}

/// Valores que están en un `.env` para ser sustituidos, no para ser usados.
fn is_placeholder(v: &str) -> bool {
    let v = v.trim().trim_matches(['"', '\'']);
    if v.len() < 8 {
        return true;
    }
    let low = v.to_ascii_lowercase();
    if v.starts_with('<') || v.starts_with("${") || v.starts_with('$') {
        return true;
    }
    // Una sola letra repetida: `xxxxxxxx`, `--------`.
    if v.bytes().all(|c| c == v.as_bytes()[0]) {
        return true;
    }
    [
        "your",
        "changeme",
        "change_me",
        "example",
        "placeholder",
        "todo",
        "dummy",
        "sample",
    ]
    .iter()
    .any(|m| low.contains(m))
}

/// `NOMBRE_EN_MAYUSCULAS=valor` donde el nombre habla de un secreto.
///
/// Exigir el nombre en `UPPER_SNAKE` es lo que separa una línea de `.env` de
/// `const token = fetchToken()` en un `.ts`. El precio es que un `.ini` con
/// claves en minúscula se escapa; queda anotado como límite conocido y no
/// escondido detrás de una heurística de entropía que nadie podría auditar.
fn find_env_secret(text: &str) -> Option<Range<usize>> {
    const PALABRAS: &[&str] = &[
        "PASSWORD",
        "PASSWD",
        "SECRET",
        "TOKEN",
        "APIKEY",
        "API_KEY",
        "PRIVATE_KEY",
        "ACCESS_KEY",
        "CLAVE",
        "CREDENTIAL",
    ];
    let mut desde = 0;
    for bruta in text.split_inclusive('\n') {
        let inicio = desde;
        desde += bruta.len();
        let sin_salto = bruta.trim_end_matches(['\n', '\r']);
        let line = sin_salto.trim();
        if line.starts_with('#') || line.starts_with("//") {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim().trim_start_matches("export ").trim();
        let bien_formado = !key.is_empty()
            && key
                .bytes()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'_')
            && key.bytes().any(|c| c.is_ascii_uppercase());
        if bien_formado && PALABRAS.iter().any(|p| key.contains(p)) && !is_placeholder(value) {
            let izq = sin_salto.len() - sin_salto.trim_start().len();
            return Some(inicio + izq..inicio + sin_salto.trim_end().len());
        }
    }
    None
}

/// `postgres://usuario:contrasena@host` — la credencial más filtrada del mundo.
fn find_url_password(text: &str) -> Option<Range<usize>> {
    text.match_indices("://").find_map(|(i, _)| {
        let resto = &text[i + 3..];
        let fin = resto
            .find(|c: char| c == '/' || c.is_whitespace() || c == '"' || c == '\'')
            .unwrap_or(resto.len());
        let autoridad = &resto[..fin];
        let ok = match (autoridad.find(':'), autoridad.find('@')) {
            (Some(c), Some(a)) if c < a => {
                let pass = &autoridad[c + 1..a];
                // Ni vacía, ni un marcador, ni un número de puerto.
                !pass.is_empty()
                    && pass.len() >= 4
                    && !pass.bytes().all(|c| c.is_ascii_digit())
                    && !is_placeholder(pass)
            }
            _ => false,
        };
        ok.then_some(i + 3..i + 3 + fin)
    })
}

// ───────────────────────────────────────────────────── sumas de verificación

/// Países con IBAN. Exigir un código real es la primera criba; el módulo 97 es
/// la segunda.
const IBAN_PAISES: &[&str] = &[
    "AD", "AE", "AT", "BE", "BG", "CH", "CY", "CZ", "DE", "DK", "EE", "ES", "FI", "FR", "GB", "GI",
    "GR", "HR", "HU", "IE", "IS", "IT", "LI", "LT", "LU", "LV", "MC", "MT", "NL", "NO", "PL", "PT",
    "RO", "RS", "SE", "SI", "SK", "SM", "TR", "UA",
];

fn find_iban(text: &str) -> Option<Range<usize>> {
    let b = text.as_bytes();
    for i in 0..b.len().saturating_sub(14) {
        // frontera por delante, y forma `LL DD`
        if i > 0 && b[i - 1].is_ascii_alphanumeric() {
            continue;
        }
        if !(b[i].is_ascii_uppercase()
            && b[i + 1].is_ascii_uppercase()
            && b[i + 2].is_ascii_digit()
            && b[i + 3].is_ascii_digit())
        {
            continue;
        }
        if !IBAN_PAISES.contains(&&text[i..i + 2]) {
            continue;
        }
        // Se admiten espacios entre grupos: así es como se escribe a mano.
        let mut limpio = String::with_capacity(34);
        let mut j = i;
        while j < b.len() && limpio.len() < 34 {
            if is_upper_alnum(b[j]) {
                limpio.push(b[j] as char);
                j += 1;
            } else if b[j] == b' ' && j + 1 < b.len() && is_upper_alnum(b[j + 1]) {
                j += 1;
            } else {
                break;
            }
        }
        if limpio.len() >= 15 && iban_mod97(&limpio) {
            return Some(i..j);
        }
    }
    None
}

/// Los cuatro primeros caracteres pasan al final, las letras valen 10..35, y
/// el número entero módulo 97 tiene que dar 1.
pub(crate) fn iban_mod97(s: &str) -> bool {
    let mut rem: u32 = 0;
    for c in s[4..].bytes().chain(s[..4].bytes()) {
        rem = if c.is_ascii_digit() {
            (rem * 10 + (c - b'0') as u32) % 97
        } else {
            (rem * 100 + (c - b'A') as u32 + 10) % 97
        };
    }
    rem == 1
}

pub(crate) const DNI_LETRAS: &[u8] = b"TRWAGMYFPDXBNJZSQVHLCKE";

/// DNI (`12345678Z`) y NIE (`X1234567L`), ambos con letra de control.
fn find_dni(text: &str) -> Option<Range<usize>> {
    let b = text.as_bytes();
    for i in 0..b.len() {
        if i > 0 && b[i - 1].is_ascii_alphanumeric() {
            continue;
        }
        // El NIE antepone X, Y o Z, que valen 0, 1 y 2.
        let (prefijo, inicio) = match b[i] {
            b'X' => (0u32, i + 1),
            b'Y' => (1, i + 1),
            b'Z' => (2, i + 1),
            c if c.is_ascii_digit() => (u32::MAX, i),
            _ => continue,
        };
        let esperados = if prefijo == u32::MAX { 8 } else { 7 };
        if inicio + esperados >= b.len() {
            continue;
        }
        let digitos = &b[inicio..inicio + esperados];
        if !digitos.iter().all(u8::is_ascii_digit) {
            continue;
        }
        let letra = b[inicio + esperados];
        if !letra.is_ascii_uppercase() {
            continue;
        }
        // Y nada alfanumérico detrás: `12345678Z9` no es un DNI.
        if b.get(inicio + esperados + 1)
            .is_some_and(u8::is_ascii_alphanumeric)
        {
            continue;
        }
        let mut n: u32 = if prefijo == u32::MAX { 0 } else { prefijo };
        for d in digitos {
            n = n * 10 + (d - b'0') as u32;
        }
        if DNI_LETRAS[(n % 23) as usize] == letra {
            return Some(i..inicio + esperados + 1);
        }
    }
    None
}

/// Las claves de entidad federativa de la CURP, más `NE` (nacido en el
/// extranjero).
const CURP_ESTADOS: &[&[u8; 2]] = &[
    b"AS", b"BC", b"BS", b"CC", b"CL", b"CM", b"CS", b"CH", b"DF", b"DG", b"GT", b"GR", b"HG",
    b"JC", b"MC", b"MN", b"MS", b"NT", b"NL", b"OC", b"PL", b"QT", b"QR", b"SP", b"SL", b"SR",
    b"TC", b"TS", b"TL", b"VZ", b"YN", b"ZS", b"NE",
];

/// El valor de un carácter de la CURP para su dígito verificador: `0`–`9`
/// valen lo que dicen y las letras siguen desde 10 con la Ñ en su sitio (la
/// Ñ nunca aparece: la CURP la escribe X, así que de la N en adelante se
/// salta un valor).
fn curp_valor(c: u8) -> Option<u32> {
    match c {
        b'0'..=b'9' => Some((c - b'0') as u32),
        b'A'..=b'N' => Some((c - b'A') as u32 + 10),
        b'O'..=b'Z' => Some((c - b'A') as u32 + 11),
        _ => None,
    }
}

fn es_consonante(c: u8) -> bool {
    c.is_ascii_uppercase() && !matches!(c, b'A' | b'E' | b'I' | b'O' | b'U')
}

/// **CURP** (México): 18 caracteres con forma fija —cuatro letras del
/// nombre, la fecha de nacimiento, el sexo, la entidad, tres consonantes— y
/// **un dígito verificador**. Se exige todo: la fecha posible, una entidad
/// que existe y el dígito, que una cadena de letras y cifras cualquiera
/// acierta una vez de cada diez y, sumado a lo demás, casi nunca.
fn find_curp(text: &str) -> Option<Range<usize>> {
    let b = text.as_bytes();
    if b.len() < 18 {
        return None;
    }
    for i in 0..=b.len() - 18 {
        if i > 0 && b[i - 1].is_ascii_alphanumeric() {
            continue;
        }
        if b.get(i + 18).is_some_and(u8::is_ascii_alphanumeric) {
            continue;
        }
        if curp_valida(&b[i..i + 18]) {
            return Some(i..i + 18);
        }
    }
    None
}

/// Los 18 caracteres de una CURP: forma, fecha posible, entidad y dígito.
pub(crate) fn curp_valida(c: &[u8]) -> bool {
    let forma = c.len() == 18
        && c[..4].iter().all(u8::is_ascii_uppercase)
        && matches!(c[1], b'A' | b'E' | b'I' | b'O' | b'U' | b'X')
        && c[4..10].iter().all(u8::is_ascii_digit)
        && matches!(c[10], b'H' | b'M' | b'X')
        && CURP_ESTADOS.iter().any(|e| e[..] == c[11..13])
        && c[13..16].iter().all(|&x| es_consonante(x))
        && c[16].is_ascii_alphanumeric()
        && c[17].is_ascii_digit();
    if !forma || !fecha_posible(c) {
        return false;
    }
    c[..17]
        .iter()
        .enumerate()
        .map(|(k, &x)| curp_valor(x).map(|v| v * (18 - k as u32)))
        .sum::<Option<u32>>()
        .is_some_and(|suma| (10 - suma % 10) % 10 == (c[17] - b'0') as u32)
}

/// El mes y el día de `AAMMDD`, en las posiciones 4 a 9 de una CURP o un RFC.
fn fecha_posible(c: &[u8]) -> bool {
    let num = |k: usize| ((c[k] - b'0') * 10 + (c[k + 1] - b'0')) as u32;
    (1..=12).contains(&num(6)) && (1..=31).contains(&num(8))
}

/// La **zona MRZ** de un pasaporte o de una tarjeta de identidad (la TIE, la
/// INE, el DNI): la lee el detector de vencimientos, que sólo la da por buena
/// si cuadran sus dos dígitos de control (nacimiento y caducidad, ICAO 9303).
/// Si la hay, es un documento de identidad, se llame como se llame. El tramo
/// es el del campo de la caducidad, lo mismo que marca el vencimiento.
pub(crate) fn find_mrz(text: &str) -> Option<Range<usize>> {
    obrain_expiry::mrz::scan(text)
        .first()
        .map(|c| c.inicio..c.fin)
}

/// El valor de un carácter del RFC para su dígito verificador, en el orden
/// del SAT: cifras, `A`–`N`, `&`, `O`–`Z`. La `Ñ` y el espacio (que sólo
/// rellena el RFC de 12 de una empresa) no hacen falta: aquí sólo se lee el de
/// una persona.
fn rfc_valor(c: u8) -> Option<u32> {
    match c {
        b'0'..=b'9' => Some((c - b'0') as u32),
        b'A'..=b'N' => Some((c - b'A') as u32 + 10),
        b'&' => Some(24),
        b'O'..=b'Z' => Some((c - b'O') as u32 + 25),
        _ => None,
    }
}

/// **RFC de una persona física** (México): 13 caracteres —cuatro letras del
/// nombre, la fecha de nacimiento, dos de homoclave— y **un dígito
/// verificador** (pesos 13 a 2, módulo 11; 10 se escribe `A`).
///
/// Sólo el de 13: el de 12 es el de una empresa, que va impreso en cualquier
/// factura y no dice nada de nadie. «RFC» como palabra sigue sin contar (los
/// Request For Comments, `rules.rs`); aquí cuenta el número con su dígito.
/// Una CURP empieza igual, pero sigue con letras: la frontera la descarta.
fn find_rfc(text: &str) -> Option<Range<usize>> {
    let b = text.as_bytes();
    if b.len() < 13 {
        return None;
    }
    for i in 0..=b.len() - 13 {
        if i > 0 && b[i - 1].is_ascii_alphanumeric() {
            continue;
        }
        if b.get(i + 13).is_some_and(u8::is_ascii_alphanumeric) {
            continue;
        }
        if rfc_valido(&b[i..i + 13]) {
            return Some(i..i + 13);
        }
    }
    None
}

/// Los 13 caracteres del RFC de una persona: forma, fecha posible y dígito.
pub(crate) fn rfc_valido(c: &[u8]) -> bool {
    let forma = c.len() == 13
        && c[..4].iter().all(|&x| x.is_ascii_uppercase() || x == b'&')
        && c[4..10].iter().all(u8::is_ascii_digit)
        && c[10..12].iter().all(|&x| is_upper_alnum(x))
        && (c[12].is_ascii_digit() || c[12] == b'A');
    if !forma || !fecha_posible(c) {
        return false;
    }
    c[..12]
        .iter()
        .enumerate()
        .map(|(k, &x)| rfc_valor(x).map(|v| v * (13 - k as u32)))
        .sum::<Option<u32>>()
        .is_some_and(|suma| {
            c[12]
                == match 11 - suma % 11 {
                    11 => b'0',
                    10 => b'A',
                    d => b'0' + d as u8,
                }
        })
}

/// Cifras seguidas desde `i`, admitiendo un separador suelto entre grupos
/// (`' '`, `'-'` y, si se pide, `'/'`) como se escriben a mano. Devuelve las
/// cifras y dónde acaba el número, o `None` si algo alfanumérico va pegado
/// detrás.
fn cifras_desde(b: &[u8], i: usize, max: usize, barra: bool) -> Option<(String, usize)> {
    let mut cifras = String::with_capacity(max);
    let mut j = i;
    while j < b.len() && cifras.len() <= max {
        let sep = b[j] == b' ' || b[j] == b'-' || (barra && b[j] == b'/');
        if b[j].is_ascii_digit() {
            cifras.push(b[j] as char);
            j += 1;
        } else if sep && b.get(j + 1).is_some_and(u8::is_ascii_digit) {
            j += 1;
        } else {
            break;
        }
    }
    if b.get(j).is_some_and(u8::is_ascii_alphanumeric) {
        return None;
    }
    Some((cifras, j))
}

/// Si alguno de `rotulos` aparece, sin distinguir mayúsculas, en los 60
/// bytes antes de `inicio`.
///
/// Para los números que sólo traen un dígito de control (una cifra de
/// cada diez lo acierta, o una de cada 97) y ningún prefijo que los delate:
/// en un disco lleno de referencias numéricas, el rótulo que los imprime al
/// lado es lo que los separa de un pedido o un expediente. Un número sin
/// rótulo no cuenta, y eso es deliberado: avisar de menos aquí sólo deja el
/// documento como estaba, y avisar de más taparía medio disco.
fn rotulo_antes(b: &[u8], inicio: usize, rotulos: &[&[u8]]) -> bool {
    let ventana: Vec<u8> = b[inicio.saturating_sub(60)..inicio]
        .iter()
        .map(u8::to_ascii_lowercase)
        .collect();
    rotulos
        .iter()
        .any(|r| ventana.windows(r.len()).any(|w| w == *r))
}

/// Recorre los números de `b` (cada uno una vez) y devuelve el primero que
/// `acepta`, con su tramo.
fn primer_numero(
    b: &[u8],
    max: usize,
    barra: bool,
    acepta: impl Fn(&str, usize) -> bool,
) -> Option<Range<usize>> {
    let mut i = 0;
    while i < b.len() {
        if !b[i].is_ascii_digit() || (i > 0 && b[i - 1].is_ascii_alphanumeric()) {
            i += 1;
            continue;
        }
        match cifras_desde(b, i, max, barra) {
            Some((cifras, fin)) => {
                if acepta(&cifras, i) {
                    return Some(i..fin);
                }
                i = fin.max(i + 1);
            }
            None => i += 1,
        }
    }
    None
}

/// **CLABE** (México): 18 cifras, la última de control (pesos 3, 7, 1 y cada
/// producto módulo 10), **con el rótulo «CLABE»** delante: los estados de
/// cuenta y los datos para una transferencia siempre lo imprimen.
fn find_clabe(text: &str) -> Option<Range<usize>> {
    let b = text.as_bytes();
    primer_numero(b, 18, false, |d, inicio| {
        if d.len() != 18 || !rotulo_antes(b, inicio, &[b"clabe"]) {
            return false;
        }
        clabe_valida(d)
    })
}

/// El dígito de control de 18 cifras de una CLABE.
pub(crate) fn clabe_valida(d: &str) -> bool {
    let suma: u32 = d
        .bytes()
        .take(17)
        .enumerate()
        .map(|(k, c)| ((c - b'0') as u32 * [3, 7, 1][k % 3]) % 10)
        .sum();
    d.len() == 18 && (10 - suma % 10) % 10 == (d.as_bytes()[17] - b'0') as u32
}

/// Los rótulos que acompañan a un número de la Seguridad Social, en España
/// («Nº de afiliación», «NAF», «NUSS») y en México («NSS», «IMSS»).
const ROTULOS_NSS: &[&[u8]] = &[
    b"afiliaci",
    b"seguridad social",
    b"seguro social",
    b"nuss",
    b"naf",
    b"nss",
    b"imss",
];

/// **Número de la Seguridad Social**, con su rótulo delante:
///
/// - **España** (NUSS, 12 cifras): provincia, número y dos de control, que son
///   provincia y número leídos juntos módulo 97 (si el número no llega a
///   10.000.000, provincia × 10.000.000 + número). Se escribe a menudo
///   `28/12345678/40`.
/// - **México** (NSS del IMSS, 11 cifras): la última es de control por Luhn.
pub(crate) fn find_nss(text: &str) -> Option<Range<usize>> {
    let b = text.as_bytes();
    primer_numero(b, 12, true, |d, inicio| {
        let control = match d.len() {
            12 => {
                let provincia: u64 = d[..2].parse().unwrap_or(0);
                let numero: u64 = d[2..10].parse().unwrap_or(0);
                let dc: u64 = d[10..].parse().unwrap_or(u64::MAX);
                let valor = if numero < 10_000_000 {
                    provincia * 10_000_000 + numero
                } else {
                    provincia * 100_000_000 + numero
                };
                (matches!(provincia, 1..=53) || provincia == 66) && valor % 97 == dc
            }
            11 => luhn(d),
            _ => false,
        };
        control && rotulo_antes(b, inicio, ROTULOS_NSS)
    })
}

/// Tarjeta de pago: Luhn **y** prefijo de emisor conocido.
///
/// Luhn sola acierta por casualidad una vez de cada diez, que en un disco lleno
/// de identificadores numéricos es demasiado. El prefijo es lo que la hace
/// utilizable.
fn find_card(text: &str) -> Option<Range<usize>> {
    let b = text.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if !b[i].is_ascii_digit() || (i > 0 && b[i - 1].is_ascii_alphanumeric()) {
            i += 1;
            continue;
        }
        // Se admiten grupos separados por un espacio o un guion, pero todos los
        // grupos deben tener 4 dígitos o más: así `1 2 3 4 5 6 7 8 9 0 1 2 3 4`
        // —catorce dígitos sueltos de cualquier tabla— no cuenta como tarjeta.
        let mut digitos = String::with_capacity(19);
        let mut j = i;
        let mut grupo = 0usize;
        let mut valido = true;
        while j < b.len() && digitos.len() < 19 {
            if b[j].is_ascii_digit() {
                digitos.push(b[j] as char);
                grupo += 1;
                j += 1;
            } else if (b[j] == b' ' || b[j] == b'-') && j + 1 < b.len() && b[j + 1].is_ascii_digit()
            {
                if grupo < 4 {
                    valido = false;
                    break;
                }
                grupo = 0;
                j += 1;
            } else {
                break;
            }
        }
        if valido
            && !b.get(j).is_some_and(u8::is_ascii_alphanumeric)
            && (13..=19).contains(&digitos.len())
            && emisor_conocido(&digitos)
            && luhn(&digitos)
        {
            return Some(i..j);
        }
        // saltar el número entero: no reprocesar sus dígitos uno a uno
        i = j.max(i + 1);
    }
    None
}

pub(crate) fn emisor_conocido(d: &str) -> bool {
    let dos: u32 = d[..2].parse().unwrap_or(0);
    d.starts_with('4')                        // Visa
        || (51..=55).contains(&dos)           // Mastercard
        || (dos == 34 || dos == 37)           // American Express
        || d.starts_with("6011")              // Discover
        || (dos == 35)                        // JCB
        || (dos == 62) // UnionPay
}

pub(crate) fn luhn(d: &str) -> bool {
    let suma: u32 = d
        .bytes()
        .rev()
        .enumerate()
        .map(|(i, c)| {
            let n = (c - b'0') as u32;
            if i % 2 == 1 {
                if n * 2 > 9 { n * 2 - 9 } else { n * 2 }
            } else {
                n
            }
        })
        .sum();
    suma % 10 == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nivel(t: &str) -> Option<Sensitivity> {
        scan(t).map(|s| s.level)
    }

    /// El tramo de [`locate`]: exactamente lo que disparó la señal, para
    /// marcarlo en la vista previa.
    #[test]
    fn locate_dice_donde_esta_lo_que_encontro() {
        fn tramo(t: &str) -> (&'static str, &str) {
            let (s, r) = locate(t).unwrap();
            (s.rule, &t[r])
        }
        assert_eq!(
            tramo("TARJETA DE IDENTIDAD\nNIE X1234567L  RESIDENCIA"),
            ("contenido:dni-o-nie", "X1234567L")
        );
        assert_eq!(
            tramo("Domiciliación: ES91 2100 0418 4502 0005 1332, a nombre de…"),
            ("contenido:iban", "ES91 2100 0418 4502 0005 1332")
        );
        assert_eq!(
            tramo("Pago con 4111 1111 1111 1111 el lunes"),
            ("contenido:tarjeta-de-pago", "4111 1111 1111 1111")
        );
        assert_eq!(
            tramo("# config\n  DB_PASSWORD=hunter2hunter2\nOTRA=1"),
            (
                "contenido:variable-con-secreto",
                "DB_PASSWORD=hunter2hunter2"
            )
        );
        assert_eq!(
            tramo("url postgres://jp:s3creta99@db.local/app"),
            ("contenido:url-con-contrasena", "jp:s3creta99@db.local")
        );
        assert!(locate("Apuntes de SQL con Oracle.").is_none());
    }

    #[test]
    fn una_clave_privada_es_boveda() {
        let t = "-----BEGIN OPENSSH PRIVATE KEY-----\nb3BlbnNzaC1rZXk\n";
        assert_eq!(nivel(t), Some(Sensitivity::Vault));
    }

    #[test]
    fn los_tokens_de_proveedor_son_boveda() {
        assert_eq!(
            nivel("AWS_ID = AKIAIOSFODNN7EXAMPLE"),
            Some(Sensitivity::Vault)
        );
        // Token sintético ensamblado dinámicamente para no activar escáneres estáticos de secretos.
        let token_github = format!("token: ghp_{}", "16C7e42F292c6912E7710c838347Ae178B4a");
        assert_eq!(nivel(&token_github), Some(Sensitivity::Vault));
        // Una clave de Google son 39 caracteres exactos: `AIza` + 35.
        let google = "AIzaSyD-1234567890abcdefghijklmnopqrstu";
        assert_eq!(google.len(), 39);
        assert_eq!(nivel(google), Some(Sensitivity::Vault));
    }

    /// Regresión del corpus real: el informe de M2 dejó anotado que en el
    /// índice habían entrado ficheros `.env` con variables de credenciales.
    #[test]
    fn un_env_con_credenciales_es_boveda() {
        let t = "# configuracion\nDATABASE_PASSWORD=Zx9!kqm2LpVt\nPORT=5432\n";
        assert_eq!(nivel(t), Some(Sensitivity::Vault));
    }

    #[test]
    fn un_env_de_ejemplo_no_lo_es() {
        let t = "DATABASE_PASSWORD=your_password_here\nAPI_KEY=<tu-clave>\nSECRET=xxxxxxxx\n";
        assert_eq!(nivel(t), None, "un .env.example no es un secreto");
    }

    /// `const token = ...` en un `.ts` no es una variable de entorno.
    #[test]
    fn el_codigo_en_minusculas_no_dispara_la_regla_de_env() {
        assert_eq!(nivel("const token = await getToken();"), None);
        assert_eq!(nivel("let api_key = process.env.API_KEY;"), None);
    }

    #[test]
    fn una_url_con_contrasena_es_boveda() {
        assert_eq!(
            nivel("postgres://admin:Tr0ub4dor@db.interno:5432/prod"),
            Some(Sensitivity::Vault)
        );
        assert_eq!(nivel("https://ejemplo.com/pagina"), None);
        assert_eq!(
            nivel("http://localhost:5432/salud"),
            None,
            "un puerto no es una clave"
        );
    }

    #[test]
    fn un_iban_valido_es_sensible() {
        // IBAN de prueba con módulo 97 correcto.
        assert_eq!(
            nivel("Cuenta: ES9121000418450200051332"),
            Some(Sensitivity::Sensitive)
        );
        assert_eq!(
            nivel("Cuenta: ES91 2100 0418 4502 0005 1332"),
            Some(Sensitivity::Sensitive)
        );
    }

    #[test]
    fn una_cadena_con_forma_de_iban_pero_sin_checksum_no_dispara() {
        assert_eq!(nivel("ES9121000418450200051333"), None);
        assert_eq!(nivel("XX9121000418450200051332"), None, "pais inexistente");
    }

    /// Una CURP inventada (Ana Ruiz, 15/05/1990, Jalisco) con su dígito bien.
    const CURP: &str = "RUAA900515MJCZNN01";

    #[test]
    fn una_curp_valida_es_sensible() {
        assert_eq!(
            nivel(&format!("Constancia de estudios. CURP: {CURP}.")),
            Some(Sensitivity::Sensitive)
        );
        let (s, r) = locate(&format!("CURP {CURP}\n")).unwrap();
        assert_eq!(s.rule, "contenido:curp");
        assert_eq!(r, 5..23);
    }

    #[test]
    fn una_cadena_con_forma_de_curp_pero_sin_su_digito_no_dispara() {
        assert_eq!(nivel("RUAA900515MJCZNN02"), None, "dígito verificador");
        assert_eq!(nivel("RUAA900515MXXZNN01"), None, "entidad que no existe");
        assert_eq!(nivel("RUAA901315MJCZNN01"), None, "mes 13");
        assert_eq!(nivel("XRUAA900515MJCZNN01"), None, "pegada a otra letra");
        assert_eq!(
            nivel("ruaa900515mjczzn01"),
            None,
            "en minúsculas no es una CURP"
        );
    }

    #[test]
    fn la_zona_mrz_de_un_pasaporte_es_sensible() {
        // El espécimen de ICAO 9303, como lo deja el OCR al pie de la foto.
        let t = "PASSPORT\nP<UTOERIKSSON<<ANNA<MARIA<<<<<<<<<<<<<<<<<<<\nL898902C36UTO7408122F1204159ZE184226B<<<<<10\n";
        let (s, r) = locate(t).unwrap();
        assert_eq!(
            (s.rule, s.level),
            ("contenido:zona-mrz", Sensitivity::Sensitive)
        );
        assert_eq!(&t[r], "1204159");
        // Con un dígito de control que no cuadra, no es una MRZ.
        assert_eq!(nivel("L898902C36UTO7408122F1204158ZE184226B<<<<<10"), None);
    }

    #[test]
    fn un_dni_valido_es_sensible() {
        assert_eq!(
            nivel("DNI 12345678Z del solicitante"),
            Some(Sensitivity::Sensitive)
        );
        assert_eq!(nivel("NIE X1234567L"), Some(Sensitivity::Sensitive));
    }

    /// Regresión de la primera pasada real, y el hallazgo del trabajo: el NIE
    /// no aparecía dentro de ningún documento, sino **incrustado en el nombre
    /// del expediente**, y ese nombre estaba citado en la documentación del
    /// propio repositorio. Un identificador no necesita un párrafo alrededor
    /// para ser un identificador.
    #[test]
    fn un_nie_dentro_del_nombre_de_un_expediente_se_detecta() {
        let t = "el archivo consultaExpte_X1234567L_2900202500332.pdf del tramite";
        assert_eq!(nivel(t), Some(Sensitivity::Sensitive));
    }

    #[test]
    fn ocho_digitos_con_una_letra_cualquiera_no_son_un_dni() {
        assert_eq!(nivel("codigo 12345678A"), None);
        assert_eq!(nivel("build 20240115B"), None);
    }

    #[test]
    fn una_tarjeta_valida_es_sensible() {
        assert_eq!(
            nivel("VISA 4111 1111 1111 1111"),
            Some(Sensitivity::Sensitive)
        );
        assert_eq!(nivel("4111111111111111"), Some(Sensitivity::Sensitive));
    }

    #[test]
    fn una_lista_de_numeros_no_es_una_tarjeta() {
        assert_eq!(nivel("1 2 3 4 5 6 7 8 9 0 1 2 3 4"), None);
        assert_eq!(
            nivel("1234567890123456"),
            None,
            "no pasa Luhn ni tiene emisor"
        );
        assert_eq!(nivel("timestamp 1735689600000 evento"), None);
    }

    #[test]
    fn el_texto_normal_no_dispara_nada() {
        let t = "El documento maestro describe la arquitectura del sistema. \
                 La version 2.0 se publico el 15 de enero de 2024 con 1.291 archivos.";
        assert_eq!(nivel(t), None);
    }

    /// La señal no lleva el texto encontrado. Es el invariante del módulo.
    #[test]
    fn la_senal_nunca_transporta_el_secreto() {
        let s = scan("DATABASE_PASSWORD=Zx9!kqm2LpVt").expect("deberia disparar");
        assert!(!s.rule.contains("Zx9"));
        assert_eq!(s.rule, "contenido:variable-con-secreto");
    }

    /// El RFC inventado de Ana Ruiz (15/05/1990), con su dígito bien.
    const RFC: &str = "RUAA900515A18";

    #[test]
    fn el_rfc_de_una_persona_es_sensible() {
        let t = format!("Constancia de situación fiscal\nRFC: {RFC}\nRégimen…");
        let (s, r) = locate(&t).unwrap();
        assert_eq!((s.rule, s.level), ("contenido:rfc", Sensitivity::Sensitive));
        assert_eq!(&t[r], RFC);
        // El digito 10 se escribe A.
        assert_eq!(nivel("RUAA900515ABA"), Some(Sensitivity::Sensitive));
    }

    #[test]
    fn un_rfc_sin_su_digito_o_de_empresa_no_dispara() {
        assert_eq!(nivel("RUAA900515A17"), None, "dígito verificador");
        assert_eq!(nivel("RUAA901315A18"), None, "mes 13");
        assert_eq!(nivel("ruaa900515a18"), None, "en minúsculas");
        // La CURP empieza igual que el RFC: sigue siendo CURP, no RFC.
        assert_eq!(scan(CURP).unwrap().rule, "contenido:curp");
        // El RFC de 12 de una empresa, en cualquier factura: no es de nadie.
        assert_eq!(nivel("Emisor: AAA010101AAA, Factura 123"), None);
        assert_eq!(nivel("Ver RFC 7231 y RFC 9110"), None);
    }

    /// Una CLABE inventada (banco 012) con su dígito bien.
    const CLABE: &str = "012180001234567899";

    #[test]
    fn una_clabe_con_su_rotulo_es_sensible() {
        let t = format!("Datos para transferir. CLABE: {CLABE}");
        let (s, r) = locate(&t).unwrap();
        assert_eq!(s.rule, "contenido:clabe");
        assert_eq!(&t[r], CLABE);
        assert_eq!(
            nivel("Cuenta CLABE 012 180 00123456789 9"),
            Some(Sensitivity::Sensitive),
            "agrupada como se imprime"
        );
    }

    #[test]
    fn una_clabe_sin_rotulo_o_sin_su_digito_no_dispara() {
        assert_eq!(nivel(&format!("Pedido {CLABE}")), None, "sin rótulo");
        assert_eq!(nivel("CLABE 012180001234567898"), None, "dígito");
        assert_eq!(nivel("CLABE 0121800012345678990"), None, "19 cifras");
    }

    #[test]
    fn el_numero_de_la_seguridad_social_con_su_rotulo_es_sensible() {
        for t in [
            "Nº afiliación S.S.: 28 12345678 40",
            "NAF 28/12345678/40",
            "Número de Seguridad Social 280123456742",
            "NSS (IMSS): 12345678903",
        ] {
            let (s, _) = locate(t).unwrap_or_else(|| panic!("{t}"));
            assert_eq!(s.rule, "contenido:seguridad-social", "{t}");
        }
    }

    #[test]
    fn un_numero_de_la_seguridad_social_sin_rotulo_o_mal_no_dispara() {
        assert_eq!(nivel("Expediente 28 12345678 40"), None, "sin rótulo");
        assert_eq!(nivel("NAF 28/12345678/41"), None, "control español");
        assert_eq!(nivel("NAF 99/12345678/40"), None, "provincia");
        assert_eq!(nivel("NSS 12345678904"), None, "Luhn");
    }
}
