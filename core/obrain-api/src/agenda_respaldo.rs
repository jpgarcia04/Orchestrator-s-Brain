//! **Cuándo fue el último respaldo, y el respaldo que se hace solo**
//! ([ADR-0046]).
//!
//! Respaldar ya funcionaba ([`crate::respaldo::crear`]), pero sólo cuando la
//! persona se acordaba, y nada guardaba cuándo fue la última vez. Aquí se
//! recuerda el último respaldo hecho, el último intento que falló y, si la
//! persona lo pide, una carpeta y cada cuántos días respaldar al abrir la app.
//!
//! Se guarda en la tabla `seguridad` (ajustes, no conocimiento: no va al log y
//! está cifrada con la base). Nada de esto borra respaldos: cada uno va a una
//! subcarpeta nueva y los viejos se quedan hasta que la persona los quite.
//!
//! Brain no corre en segundo plano: el automático sólo se hace con la app
//! abierta, después de la primera actualización, y sólo si la carpeta está
//! (un disco externo desconectado no se crea vacío: se apunta el fallo).
//!
//! [ADR-0046]: ../../../docs/adr/0046-el-respaldo-se-recuerda-y-se-hace-solo.md

use crate::respaldo::{self, Result};
use crate::seguridad;
use obrain_core::rusqlite::Connection;
use std::path::{Path, PathBuf};

/// Sin respaldo en más de estos días (o nunca), la app avisa.
pub const AVISO_DIAS: i64 = 30;

const DIA_MS: i64 = 86_400_000;

const ULTIMO: &str = "respaldo_ultimo";
const FALLO: &str = "respaldo_fallo";
const AUTOMATICO: &str = "respaldo_automatico";

/// Un respaldo hecho: cuándo y en qué carpeta quedó.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Hecho {
    pub at: i64,
    pub carpeta: String,
}

/// Un intento que no salió, y por qué.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Fallo {
    pub at: i64,
    pub motivo: String,
}

/// El respaldo automático: dónde y cada cuántos días.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Automatico {
    pub carpeta: String,
    pub cada_dias: u32,
}

/// Lo que la app enseña del respaldo.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Estado {
    pub ultimo: Option<Hecho>,
    /// Días enteros desde el último respaldo; `None` si nunca se hizo.
    pub dias_desde: Option<i64>,
    /// El último intento falló después del último respaldo hecho.
    pub fallo: Option<Fallo>,
    pub automatico: Option<Automatico>,
    /// Nunca, o hace más de [`AVISO_DIAS`], o el último intento falló.
    pub avisar: bool,
}

fn leer<T: serde::de::DeserializeOwned>(conn: &Connection, clave: &str) -> Result<Option<T>> {
    // Un valor que no se entiende (de otra versión, o estropeado) es como si
    // no estuviera: se avisa de que no hay respaldo, nunca al revés.
    Ok(seguridad::leer_ajuste(conn, clave)?.and_then(|v| serde_json::from_str(&v).ok()))
}

fn poner<T: serde::Serialize>(conn: &Connection, clave: &str, valor: &T) -> Result<()> {
    let v = serde_json::to_string(valor)
        .map_err(|e| respaldo::Error::DestinoInvalido(e.to_string()))?;
    seguridad::poner_ajuste(conn, clave, &v)?;
    Ok(())
}

/// Apunta un respaldo hecho. Borra el fallo anterior: ya hay uno más nuevo.
pub fn registrar_hecho(conn: &Connection, at: i64, carpeta: &Path) -> Result<()> {
    poner(
        conn,
        ULTIMO,
        &Hecho {
            at,
            carpeta: carpeta.display().to_string(),
        },
    )?;
    seguridad::quitar_ajuste(conn, FALLO)?;
    Ok(())
}

/// Apunta un intento que falló. El último respaldo hecho no se toca.
pub fn registrar_fallo(conn: &Connection, at: i64, motivo: &str) -> Result<()> {
    poner(
        conn,
        FALLO,
        &Fallo {
            at,
            motivo: motivo.to_string(),
        },
    )
}

/// Enciende el automático en `carpeta` cada `cada_dias` días (al menos uno),
/// o lo apaga con `None`. Apagarlo no borra nada.
pub fn programar(conn: &Connection, automatico: Option<(&Path, u32)>) -> Result<()> {
    match automatico {
        Some((carpeta, dias)) => poner(
            conn,
            AUTOMATICO,
            &Automatico {
                carpeta: carpeta.display().to_string(),
                cada_dias: dias.max(1),
            },
        ),
        None => Ok(seguridad::quitar_ajuste(conn, AUTOMATICO)?),
    }
}

pub fn estado(conn: &Connection, now: i64) -> Result<Estado> {
    let ultimo: Option<Hecho> = leer(conn, ULTIMO)?;
    let fallo: Option<Fallo> =
        leer::<Fallo>(conn, FALLO)?.filter(|f| ultimo.as_ref().is_none_or(|u| f.at > u.at));
    let dias_desde = ultimo.as_ref().map(|u| ((now - u.at).max(0)) / DIA_MS);
    let avisar = fallo.is_some() || dias_desde.is_none_or(|d| d > AVISO_DIAS);
    Ok(Estado {
        ultimo,
        dias_desde,
        fallo,
        automatico: leer(conn, AUTOMATICO)?,
        avisar,
    })
}

/// La carpeta donde toca hacer el automático ahora, si toca: está encendido
/// y han pasado sus días desde el último respaldo (o nunca hubo uno).
pub fn toca(conn: &Connection, now: i64) -> Result<Option<PathBuf>> {
    let e = estado(conn, now)?;
    let Some(a) = e.automatico else {
        return Ok(None);
    };
    let pasaron = e
        .ultimo
        .is_none_or(|u| now - u.at >= i64::from(a.cada_dias) * DIA_MS);
    Ok(pasaron.then(|| PathBuf::from(a.carpeta)))
}

/// El nombre de la subcarpeta de un respaldo hecho en `now`: la misma forma
/// que el botón «Crear respaldo».
pub fn subcarpeta(carpeta: &Path, now: i64) -> PathBuf {
    carpeta.join(format!("obrain-respaldo-{}", now / 1000))
}

/// Hace el respaldo automático en una subcarpeta nueva de `carpeta`. Si la
/// carpeta no está (un disco desconectado), no se crea: es un error, y quien
/// llama lo apunta con [`registrar_fallo`].
pub fn crear_automatico(db: &Path, carpeta: &Path, now: i64) -> Result<PathBuf> {
    if !carpeta.is_dir() {
        return Err(respaldo::Error::DestinoInvalido(format!(
            "la carpeta de respaldos {} no está disponible (¿un disco desconectado?)",
            carpeta.display()
        )));
    }
    let destino = subcarpeta(carpeta, now);
    respaldo::crear(db, &destino)?;
    Ok(destino)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conn() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        seguridad::migrate(&c).unwrap();
        c
    }

    const T0: i64 = 1_800_000_000_000;

    #[test]
    fn sin_respaldo_nunca_avisa_y_no_toca_nada_automatico() {
        let c = conn();
        let e = estado(&c, T0).unwrap();
        assert_eq!((e.ultimo, e.dias_desde, e.avisar), (None, None, true));
        assert_eq!(toca(&c, T0).unwrap(), None, "apagado de fábrica");
    }

    #[test]
    fn un_respaldo_reciente_no_avisa_y_uno_viejo_si() {
        let c = conn();
        registrar_hecho(&c, T0, Path::new("/respaldos/obrain-respaldo-1")).unwrap();
        let e = estado(&c, T0 + 3 * DIA_MS).unwrap();
        assert_eq!((e.dias_desde, e.avisar), (Some(3), false));
        assert!(!estado(&c, T0 + AVISO_DIAS * DIA_MS).unwrap().avisar);
        assert!(estado(&c, T0 + (AVISO_DIAS + 1) * DIA_MS).unwrap().avisar);
    }

    #[test]
    fn un_fallo_avisa_hasta_el_siguiente_respaldo_hecho() {
        let c = conn();
        registrar_hecho(&c, T0, Path::new("/r/a")).unwrap();
        registrar_fallo(&c, T0 + DIA_MS, "la carpeta no está").unwrap();
        let e = estado(&c, T0 + DIA_MS).unwrap();
        assert!(e.avisar);
        assert_eq!(e.fallo.unwrap().motivo, "la carpeta no está");
        assert_eq!(e.ultimo.unwrap().at, T0, "el último hecho no se pierde");
        registrar_hecho(&c, T0 + 2 * DIA_MS, Path::new("/r/b")).unwrap();
        let e = estado(&c, T0 + 2 * DIA_MS).unwrap();
        assert_eq!((e.fallo, e.avisar), (None, false));
    }

    #[test]
    fn el_automatico_toca_cuando_pasan_sus_dias() {
        let c = conn();
        programar(&c, Some((Path::new("/media/usb/Brain"), 7))).unwrap();
        assert_eq!(
            toca(&c, T0).unwrap(),
            Some(PathBuf::from("/media/usb/Brain")),
            "nunca hubo uno: toca ya"
        );
        registrar_hecho(&c, T0, Path::new("/media/usb/Brain/obrain-respaldo-1")).unwrap();
        assert_eq!(toca(&c, T0 + 6 * DIA_MS).unwrap(), None);
        assert!(toca(&c, T0 + 7 * DIA_MS).unwrap().is_some());
        programar(&c, None).unwrap();
        assert_eq!(toca(&c, T0 + 30 * DIA_MS).unwrap(), None);
        assert_eq!(estado(&c, T0).unwrap().automatico, None);
    }

    #[test]
    fn cero_dias_es_uno() {
        let c = conn();
        programar(&c, Some((Path::new("/r"), 0))).unwrap();
        assert_eq!(estado(&c, T0).unwrap().automatico.unwrap().cada_dias, 1);
    }

    #[test]
    fn un_valor_estropeado_cuenta_como_sin_respaldo() {
        let c = conn();
        seguridad::poner_ajuste(&c, ULTIMO, "{no es json").unwrap();
        let e = estado(&c, T0).unwrap();
        assert_eq!((e.ultimo, e.avisar), (None, true));
    }

    #[test]
    fn sin_la_carpeta_no_se_crea_nada() {
        let falta = std::env::temp_dir().join(format!("obrain-sin-usb-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&falta);
        let err = crear_automatico(Path::new("/no/importa.obrain"), &falta, T0).unwrap_err();
        assert!(err.to_string().contains("no está disponible"), "{err}");
        assert!(
            !falta.exists(),
            "no se crea una carpeta vacía donde no hay disco"
        );
    }
}
