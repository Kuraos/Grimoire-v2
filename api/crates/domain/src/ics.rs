//! Lector mínimo de iCalendar (RFC 5545) para el subconjunto de VEVENT que necesita Grimoire,
//! portado de `backend/ics.py` de la v1 (`docs/tasks/fase-5-calendario.md`, decisión 3).
//!
//! Las horas con `TZID` o sin zona se leen como hora de pared, tal como están escritas: una clase
//! a las 17:00 en un horario de Bogotá sigue a las 17:00. Las horas en UTC (`…Z`) se pasan a la
//! zona del usuario con la función que da el worker (ADR 0009); la v1 les quitaba la `Z` y las
//! dejaba cinco horas corridas.

use std::collections::HashMap;

use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime};
use sha1::{Digest, Sha1};

use crate::calendar::Recurrence;

/// Tope del archivo: el horario de un semestre son unos pocos KB y la CPU por request son 10 ms.
pub const MAX_BYTES: usize = 256 * 1024;
/// Tope de VEVENT por archivo, por la misma razón.
pub const MAX_VEVENTS: usize = 200;

/// Convierte una hora UTC (`…Z`) a hora de pared del usuario. La da el worker (`Intl`).
pub type UtcToLocal<'a> = &'a dyn Fn(NaiveDateTime) -> NaiveDateTime;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IcsError {
    TooLarge,
    TooManyEvents,
    /// Ningún VEVENT: basura o un calendario vacío (v1: 400).
    NoEvents,
}

impl IcsError {
    pub fn message(self) -> &'static str {
        match self {
            Self::TooLarge => "El archivo .ics pasa de 256 KB.",
            Self::TooManyEvents => "El archivo .ics tiene más de 200 eventos.",
            Self::NoEvents => "El archivo no contiene eventos (VEVENT).",
        }
    }
}

/// Un VEVENT leído, sin expandir. Las horas ya están en hora de pared.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RawEvent {
    pub start: Option<NaiveDateTime>,
    pub end: Option<NaiveDateTime>,
    pub summary: String,
    pub location: String,
    pub description: String,
    /// `RRULE` sin interpretar; claves en mayúsculas.
    pub rrule: HashMap<String, String>,
    pub uid: String,
}

/// Un evento listo para guardar en el modelo de Grimoire.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportedEvent {
    pub title: String,
    pub start: NaiveDateTime,
    pub end: Option<NaiveDateTime>,
    /// `LOCATION` y `DESCRIPTION`, una por línea (v1).
    pub notes: Option<String>,
    pub recurrence: Recurrence,
    pub until: Option<NaiveDate>,
    /// Clave natural: reimportar actualiza la fila en vez de duplicarla.
    pub ics_uid: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Import {
    /// VEVENT del archivo, antes de expandir `BYDAY`.
    pub events_in_file: usize,
    pub events: Vec<ImportedEvent>,
    /// Títulos distintos, en orden de aparición.
    pub titles: Vec<String>,
    pub warnings: Vec<String>,
}

/// Lee el archivo entero y lo pasa al modelo de Grimoire.
pub fn import(text: &str, to_local: UtcToLocal) -> Result<Import, IcsError> {
    if text.len() > MAX_BYTES {
        return Err(IcsError::TooLarge);
    }
    let raw = parse_events(text, to_local);
    if raw.is_empty() {
        return Err(IcsError::NoEvents);
    }
    if raw.len() > MAX_VEVENTS {
        return Err(IcsError::TooManyEvents);
    }
    let mut events = Vec::new();
    let mut warnings = Vec::new();
    let mut titles: Vec<String> = Vec::new();
    for ev in &raw {
        let (occs, warning) = expand(ev, to_local);
        warnings.extend(warning);
        for o in occs {
            if !titles.contains(&o.title) {
                titles.push(o.title.clone());
            }
            events.push(o);
        }
    }
    Ok(Import {
        events_in_file: raw.len(),
        events,
        titles,
        warnings,
    })
}

/// RFC 5545 §3.1: un salto de línea seguido de espacio o tabulador continúa la línea anterior.
pub fn unfold(text: &str) -> Vec<String> {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut lines: Vec<String> = Vec::new();
    for raw in text.split('\n') {
        match (raw.chars().next(), lines.last_mut()) {
            (Some(' ' | '\t'), Some(last)) => last.push_str(&raw[1..]),
            _ => lines.push(raw.to_string()),
        }
    }
    lines.retain(|l| !l.trim().is_empty());
    lines
}

/// RFC 5545 §3.3.11 (escapes de TEXT) y después entidades HTML. Los exports de Ellucian
/// codifican dos veces: `&Oacute\;` necesita primero el escape de iCalendar y luego la entidad.
pub fn unescape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n' | 'N') => out.push('\n'),
                Some(next) => out.push(next),
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    html_unescape(&out)
}

/// Entidades con `;`: numéricas y las con nombre de Latin-1 y la puntuación común. `html.unescape`
/// de la v1 conoce todas las de HTML5 y también algunas sin `;`; lo que esta no conoce queda
/// literal (fila 66 de `caracterizacion-v1.md`).
fn html_unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let decoded = rest[1..].find(';').and_then(|j| {
            let body = &rest[1..1 + j];
            decode_entity(body).map(|c| (c, j + 2))
        });
        match decoded {
            Some((c, len)) => {
                out.push(c);
                rest = &rest[len..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn decode_entity(body: &str) -> Option<char> {
    if let Some(num) = body.strip_prefix('#') {
        let code = match num.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16).ok()?,
            None => num.parse().ok()?,
        };
        return char::from_u32(code);
    }
    ENTITIES.iter().find(|(n, _)| *n == body).map(|(_, c)| *c)
}

/// Generada con `html.entities` de Python: Latin-1 (160–255) y la puntuación común.
const ENTITIES: &[(&str, char)] = &[
    ("nbsp", '\u{a0}'),
    ("iexcl", '\u{a1}'),
    ("cent", '\u{a2}'),
    ("pound", '\u{a3}'),
    ("curren", '\u{a4}'),
    ("yen", '\u{a5}'),
    ("brvbar", '\u{a6}'),
    ("sect", '\u{a7}'),
    ("uml", '\u{a8}'),
    ("copy", '\u{a9}'),
    ("ordf", '\u{aa}'),
    ("laquo", '\u{ab}'),
    ("not", '\u{ac}'),
    ("shy", '\u{ad}'),
    ("reg", '\u{ae}'),
    ("macr", '\u{af}'),
    ("deg", '\u{b0}'),
    ("plusmn", '\u{b1}'),
    ("sup2", '\u{b2}'),
    ("sup3", '\u{b3}'),
    ("acute", '\u{b4}'),
    ("micro", '\u{b5}'),
    ("para", '\u{b6}'),
    ("middot", '\u{b7}'),
    ("cedil", '\u{b8}'),
    ("sup1", '\u{b9}'),
    ("ordm", '\u{ba}'),
    ("raquo", '\u{bb}'),
    ("frac14", '\u{bc}'),
    ("frac12", '\u{bd}'),
    ("frac34", '\u{be}'),
    ("iquest", '\u{bf}'),
    ("Agrave", '\u{c0}'),
    ("Aacute", '\u{c1}'),
    ("Acirc", '\u{c2}'),
    ("Atilde", '\u{c3}'),
    ("Auml", '\u{c4}'),
    ("Aring", '\u{c5}'),
    ("AElig", '\u{c6}'),
    ("Ccedil", '\u{c7}'),
    ("Egrave", '\u{c8}'),
    ("Eacute", '\u{c9}'),
    ("Ecirc", '\u{ca}'),
    ("Euml", '\u{cb}'),
    ("Igrave", '\u{cc}'),
    ("Iacute", '\u{cd}'),
    ("Icirc", '\u{ce}'),
    ("Iuml", '\u{cf}'),
    ("ETH", '\u{d0}'),
    ("Ntilde", '\u{d1}'),
    ("Ograve", '\u{d2}'),
    ("Oacute", '\u{d3}'),
    ("Ocirc", '\u{d4}'),
    ("Otilde", '\u{d5}'),
    ("Ouml", '\u{d6}'),
    ("times", '\u{d7}'),
    ("Oslash", '\u{d8}'),
    ("Ugrave", '\u{d9}'),
    ("Uacute", '\u{da}'),
    ("Ucirc", '\u{db}'),
    ("Uuml", '\u{dc}'),
    ("Yacute", '\u{dd}'),
    ("THORN", '\u{de}'),
    ("szlig", '\u{df}'),
    ("agrave", '\u{e0}'),
    ("aacute", '\u{e1}'),
    ("acirc", '\u{e2}'),
    ("atilde", '\u{e3}'),
    ("auml", '\u{e4}'),
    ("aring", '\u{e5}'),
    ("aelig", '\u{e6}'),
    ("ccedil", '\u{e7}'),
    ("egrave", '\u{e8}'),
    ("eacute", '\u{e9}'),
    ("ecirc", '\u{ea}'),
    ("euml", '\u{eb}'),
    ("igrave", '\u{ec}'),
    ("iacute", '\u{ed}'),
    ("icirc", '\u{ee}'),
    ("iuml", '\u{ef}'),
    ("eth", '\u{f0}'),
    ("ntilde", '\u{f1}'),
    ("ograve", '\u{f2}'),
    ("oacute", '\u{f3}'),
    ("ocirc", '\u{f4}'),
    ("otilde", '\u{f5}'),
    ("ouml", '\u{f6}'),
    ("divide", '\u{f7}'),
    ("oslash", '\u{f8}'),
    ("ugrave", '\u{f9}'),
    ("uacute", '\u{fa}'),
    ("ucirc", '\u{fb}'),
    ("uuml", '\u{fc}'),
    ("yacute", '\u{fd}'),
    ("thorn", '\u{fe}'),
    ("yuml", '\u{ff}'),
    ("amp", '\u{26}'),
    ("lt", '\u{3c}'),
    ("gt", '\u{3e}'),
    ("quot", '\u{22}'),
    ("apos", '\u{27}'),
    ("ndash", '\u{2013}'),
    ("mdash", '\u{2014}'),
    ("lsquo", '\u{2018}'),
    ("rsquo", '\u{2019}'),
    ("ldquo", '\u{201c}'),
    ("rdquo", '\u{201d}'),
    ("hellip", '\u{2026}'),
    ("euro", '\u{20ac}'),
    ("bull", '\u{2022}'),
];

/// `DTSTART;TZID=America/Bogota:20260805T170000` → (`DTSTART`, `20260805T170000`). Los
/// parámetros se ignoran: `TZID` se lee como hora de pared (ADR 0009) y `VALUE=DATE` ya lo dice
/// el formato del valor.
fn split_prop(line: &str) -> (String, &str) {
    let mut in_quotes = false;
    for (i, ch) in line.char_indices() {
        match ch {
            '"' => in_quotes = !in_quotes,
            ':' if !in_quotes => {
                let head = &line[..i];
                let name = head.split(';').next().unwrap_or("").to_uppercase();
                return (name, &line[i + 1..]);
            }
            _ => {}
        }
    }
    (line.to_uppercase(), "")
}

/// `20260805T170000`, `…Z` (UTC, se convierte) o solo la fecha `20260805` (medianoche).
fn parse_dt(value: &str, to_local: UtcToLocal) -> Option<NaiveDateTime> {
    let v = value.trim();
    let (v, utc) = match v.strip_suffix('Z') {
        Some(v) => (v, true),
        None => (v, false),
    };
    let t = ["%Y%m%dT%H%M%S", "%Y%m%dT%H%M"]
        .iter()
        .find_map(|f| NaiveDateTime::parse_from_str(v, f).ok())
        .or_else(|| {
            NaiveDate::parse_from_str(v, "%Y%m%d")
                .ok()
                .and_then(|d| d.and_hms_opt(0, 0, 0))
        })?;
    Some(if utc { to_local(t) } else { t })
}

fn parse_rrule(value: &str) -> HashMap<String, String> {
    value
        .split(';')
        .filter_map(|p| p.split_once('='))
        .map(|(k, v)| (k.to_uppercase(), v.to_string()))
        .collect()
}

/// Los VEVENT del archivo, sin expandir. Ignora los componentes anidados (`VALARM`): la v1 los
/// leía como parte del evento y el `DESCRIPTION` de un recordatorio pisaba el del evento
/// (fila 66).
pub fn parse_events(text: &str, to_local: UtcToLocal) -> Vec<RawEvent> {
    let mut events = Vec::new();
    let mut current: Option<RawEvent> = None;
    // componentes abiertos dentro del VEVENT actual
    let mut nested = 0usize;

    for line in unfold(text) {
        let (name, value) = split_prop(&line);
        let comp = value.trim().to_uppercase();
        match (name.as_str(), current.as_mut()) {
            ("BEGIN", None) if comp == "VEVENT" => current = Some(RawEvent::default()),
            ("BEGIN", Some(_)) => nested += 1,
            ("END", Some(_)) if nested > 0 => nested -= 1,
            ("END", Some(_)) if comp == "VEVENT" => events.extend(current.take()),
            (_, Some(ev)) if nested == 0 => match name.as_str() {
                "DTSTART" => ev.start = parse_dt(value, to_local),
                "DTEND" => ev.end = parse_dt(value, to_local),
                "SUMMARY" => ev.summary = unescape(value).trim().to_string(),
                "LOCATION" => ev.location = unescape(value).trim().to_string(),
                "DESCRIPTION" => ev.description = unescape(value).trim().to_string(),
                "RRULE" => ev.rrule = parse_rrule(value),
                "UID" => ev.uid = value.trim().to_string(),
                _ => {}
            },
            _ => {}
        }
    }
    events
}

/// Clave estable para un VEVENT sin UID: hash de título, arranque y repetición, como la v1
/// (`_synthetic_uid`), para que reimportar un archivo hecho a mano no duplique.
fn synthetic_uid(title: &str, start: NaiveDateTime, recurrence: Recurrence) -> String {
    let raw = format!(
        "{title}|{}|{}",
        start.format("%Y-%m-%dT%H:%M:%S"),
        recurrence.as_str()
    );
    let hash = Sha1::digest(raw.as_bytes());
    let hex: String = hash.iter().map(|b| format!("{b:02x}")).collect();
    format!("grimoire:{}", &hex[..20])
}

/// `RRULE` → modelo de Grimoire (`none`, `daily`, `weekly` anclado al arranque). Un `WEEKLY` con
/// varios `BYDAY` da un evento semanal por día de la semana. Devuelve los eventos y un aviso.
pub fn expand(ev: &RawEvent, to_local: UtcToLocal) -> (Vec<ImportedEvent>, Option<String>) {
    let Some(start) = ev.start else {
        return (vec![], None);
    };
    if ev.summary.is_empty() {
        return (vec![], None);
    }
    let duration = ev.end.filter(|e| *e > start).map(|e| e - start);
    let freq = ev
        .rrule
        .get("FREQ")
        .map(|f| f.to_uppercase())
        .unwrap_or_default();
    let until = ev
        .rrule
        .get("UNTIL")
        .and_then(|u| parse_dt(u, to_local))
        .map(|u| u.date());
    let notes = [ev.location.as_str(), ev.description.as_str()]
        .into_iter()
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    let notes = (!notes.is_empty()).then_some(notes);

    // el sintético va sobre el arranque del propio evento, no el de cada rama: las ramas de un
    // BYDAY comparten raíz y se distinguen por el sufijo, igual que con UID
    let make = |anchor: NaiveDateTime, recurrence: Recurrence, suffix: Option<u32>| {
        let key = if ev.uid.is_empty() {
            synthetic_uid(&ev.summary, start, recurrence)
        } else {
            ev.uid.clone()
        };
        ImportedEvent {
            title: ev.summary.clone(),
            start: anchor,
            end: duration.map(|d| anchor + d),
            notes: notes.clone(),
            recurrence,
            until: if recurrence == Recurrence::None {
                None
            } else {
                until
            },
            ics_uid: match suffix {
                Some(s) => format!("{key}#{s}"),
                None => key,
            },
        }
    };

    if freq.is_empty() {
        return (vec![make(start, Recurrence::None, None)], None);
    }

    let warning = ev
        .rrule
        .get("INTERVAL")
        .filter(|i| i.as_str() != "1")
        .map(|i| {
            format!(
                "«{}»: INTERVAL={i} no soportado, se importó como cada período.",
                ev.summary
            )
        });

    match freq.as_str() {
        "WEEKLY" => {
            let mut weekdays: Vec<u32> = ev
                .rrule
                .get("BYDAY")
                .map(|b| b.split(',').filter_map(byday).collect())
                .unwrap_or_default();
            weekdays.sort_unstable();
            weekdays.dedup();
            if weekdays.is_empty() {
                return (vec![make(start, Recurrence::Weekly, None)], warning);
            }
            let out = weekdays
                .into_iter()
                .filter_map(|d| {
                    let anchor = first_on_weekday(start, d);
                    if until.is_some_and(|u| anchor.date() > u) {
                        return None;
                    }
                    // el sufijo es el propio día de la semana: estable entre importaciones aunque
                    // UNTIL descarte otra rama (v1: el zip contra la lista sin filtrar los corría)
                    Some(make(anchor, Recurrence::Weekly, Some(d)))
                })
                .collect();
            (out, warning)
        }
        "DAILY" => (vec![make(start, Recurrence::Daily, None)], warning),
        _ => (
            vec![make(start, Recurrence::None, None)],
            Some(format!(
                "«{}»: FREQ={freq} no soportado, se importó como evento único.",
                ev.summary
            )),
        ),
    }
}

/// Token de `BYDAY` (`MO`, `1MO`, `-1FR`) → día de la semana, lunes = 0.
fn byday(token: &str) -> Option<u32> {
    let t = token.trim();
    if t.is_empty() {
        return None;
    }
    let code = t.get(t.len().saturating_sub(2)..)?.to_uppercase();
    ["MO", "TU", "WE", "TH", "FR", "SA", "SU"]
        .iter()
        .position(|d| *d == code)
        .map(|p| p as u32)
}

/// Primer instante en `weekday` desde `anchor` (incluido), con la misma hora.
fn first_on_weekday(anchor: NaiveDateTime, weekday: u32) -> NaiveDateTime {
    let delta = (weekday + 7 - anchor.weekday().num_days_from_monday()) % 7;
    anchor + Duration::days(i64::from(delta))
}
