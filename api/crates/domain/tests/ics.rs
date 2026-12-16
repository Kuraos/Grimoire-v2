//! Casos de la 5.6.1 (fase-5-calendario.md). Los esperados salen de correr `backend/ics.py` de la
//! v1 sobre sus fixtures de `test_api.py` (`SAMPLE_ICS`, `ICS_SIN_UID`, `ICS_BYDAY_RECORTADO`).

use chrono::{Duration, NaiveDate, NaiveDateTime};
use grimoire_domain::calendar::Recurrence;
use grimoire_domain::ics::{IcsError, ImportedEvent, MAX_BYTES, MAX_VEVENTS, import, unescape};

fn dt(s: &str) -> NaiveDateTime {
    NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M").unwrap()
}

fn d(s: &str) -> NaiveDate {
    s.parse().unwrap()
}

/// Bogotá, UTC−5 sin horario de verano: lo que haría `Intl` en el worker.
fn bogota(t: NaiveDateTime) -> NaiveDateTime {
    t - Duration::hours(5)
}

fn ok(text: &str) -> grimoire_domain::ics::Import {
    import(text, &bogota).unwrap()
}

const SAMPLE_ICS: &str = r"BEGIN:VCALENDAR
VERSION:2.0
BEGIN:VTIMEZONE
TZID:America/Bogota
BEGIN:STANDARD
TZNAME:-05
DTSTART:19141123T000000
END:STANDARD
END:VTIMEZONE
BEGIN:VEVENT
DTSTART;TZID=America/Bogota:20260805T170000
DTEND;TZID=America/Bogota:20260805T182000
SUMMARY:COLOMBIA: ESPACIO\, TIEMPO\, DIFERENCIA CBCC 1177 11
RRULE:FREQ=WEEKLY;UNTIL=20260926T225900;BYDAY=WE,FR
UID:evt-1
LOCATION:Campus: CAMPUS PRINCIPAL
DESCRIPTION:NRC: 33707\nNivel: PREGRADO
END:VEVENT
BEGIN:VEVENT
DTSTART;TZID=America/Bogota:20260805T093000
DTEND;TZID=America/Bogota:20260805T105000
SUMMARY:ASTROF&Iacute\;SICA EXTRAGAL&Aacute\;CTICA FISI 2940 1
RRULE:FREQ=WEEKLY;UNTIL=20261128T225900;BYDAY=WE,FR
UID:evt-2
END:VEVENT
END:VCALENDAR
";

#[test]
fn sample_expands_byday_and_decodes_entities() {
    let r = ok(SAMPLE_ICS);
    assert_eq!(r.events_in_file, 2);
    assert_eq!(r.events.len(), 4);
    assert!(r.warnings.is_empty());
    assert_eq!(
        r.titles,
        [
            "COLOMBIA: ESPACIO, TIEMPO, DIFERENCIA CBCC 1177 11",
            "ASTROFÍSICA EXTRAGALÁCTICA FISI 2940 1",
        ]
    );
    let cbu = |start: &str, uid: &str| ImportedEvent {
        title: "COLOMBIA: ESPACIO, TIEMPO, DIFERENCIA CBCC 1177 11".into(),
        start: dt(start),
        end: Some(dt(start) + Duration::minutes(80)),
        notes: Some("Campus: CAMPUS PRINCIPAL\nNRC: 33707\nNivel: PREGRADO".into()),
        recurrence: Recurrence::Weekly,
        until: Some(d("2026-09-26")),
        ics_uid: uid.into(),
    };
    let astro = |start: &str, uid: &str| ImportedEvent {
        title: "ASTROFÍSICA EXTRAGALÁCTICA FISI 2940 1".into(),
        start: dt(start),
        end: Some(dt(start) + Duration::minutes(80)),
        notes: None,
        recurrence: Recurrence::Weekly,
        until: Some(d("2026-11-28")),
        ics_uid: uid.into(),
    };
    assert_eq!(
        r.events,
        [
            // miércoles 5 y viernes 7 de agosto: hora de pared, sin correr
            cbu("2026-08-05T17:00", "evt-1#2"),
            cbu("2026-08-07T17:00", "evt-1#4"),
            astro("2026-08-05T09:30", "evt-2#2"),
            astro("2026-08-07T09:30", "evt-2#4"),
        ]
    );
}

#[test]
fn reimporting_gives_the_same_keys() {
    let a: Vec<_> = ok(SAMPLE_ICS)
        .events
        .into_iter()
        .map(|e| e.ics_uid)
        .collect();
    let b: Vec<_> = ok(SAMPLE_ICS)
        .events
        .into_iter()
        .map(|e| e.ics_uid)
        .collect();
    assert_eq!(a, b);
}

#[test]
fn without_uid_uses_the_v1_synthetic_key() {
    let r = ok("BEGIN:VCALENDAR
VERSION:2.0
BEGIN:VEVENT
DTSTART:20260907T080000
DTEND:20260907T090000
SUMMARY:Taller sin identificador
END:VEVENT
END:VCALENDAR
");
    assert_eq!(r.events.len(), 1);
    let e = &r.events[0];
    assert_eq!(e.ics_uid, "grimoire:48ad3fef34eabf69a125");
    assert_eq!(e.recurrence, Recurrence::None);
    assert_eq!(e.until, None);
    assert_eq!(e.end, Some(dt("2026-09-07T09:00")));
}

#[test]
fn until_drops_a_branch_without_shifting_suffixes() {
    let r = ok("BEGIN:VCALENDAR
BEGIN:VEVENT
DTSTART:20260904T100000
DTEND:20260904T110000
SUMMARY:Mixto recortado
RRULE:FREQ=WEEKLY;UNTIL=20260908T235900;BYDAY=MO,WE,FR
UID:evt-mixto
END:VEVENT
END:VCALENDAR
");
    // el miércoles 9 cae después de UNTIL: solo entran lunes 7 y viernes 4
    let got: Vec<_> = r
        .events
        .iter()
        .map(|e| (e.ics_uid.as_str(), e.start))
        .collect();
    assert_eq!(
        got,
        [
            ("evt-mixto#0", dt("2026-09-07T10:00")),
            ("evt-mixto#4", dt("2026-09-04T10:00")),
        ]
    );
}

#[test]
fn unsupported_rules_warn_like_v1() {
    let r = ok("BEGIN:VCALENDAR
BEGIN:VEVENT
DTSTART:20261001T070000
SUMMARY:Cada dos
RRULE:FREQ=WEEKLY;INTERVAL=2
END:VEVENT
BEGIN:VEVENT
DTSTART:20261001
SUMMARY:Mensual
RRULE:FREQ=MONTHLY
END:VEVENT
BEGIN:VEVENT
DTSTART:20261001T060000
SUMMARY:Diario
RRULE:FREQ=DAILY;UNTIL=20261010
END:VEVENT
END:VCALENDAR
");
    let got: Vec<_> = r
        .events
        .iter()
        .map(|e| (e.ics_uid.as_str(), e.start, e.recurrence, e.until, e.end))
        .collect();
    assert_eq!(
        got,
        [
            (
                "grimoire:a0e1c36c8881b7bccd45",
                dt("2026-10-01T07:00"),
                Recurrence::Weekly,
                None,
                None
            ),
            // solo fecha: medianoche
            (
                "grimoire:5fe97d5aa03840a704ed",
                dt("2026-10-01T00:00"),
                Recurrence::None,
                None,
                None
            ),
            (
                "grimoire:f673fe67fbce5fd399ff",
                dt("2026-10-01T06:00"),
                Recurrence::Daily,
                Some(d("2026-10-10")),
                None
            ),
        ]
    );
    assert_eq!(
        r.warnings,
        [
            "«Cada dos»: INTERVAL=2 no soportado, se importó como cada período.",
            "«Mensual»: FREQ=MONTHLY no soportado, se importó como evento único.",
        ]
    );
}

#[test]
fn utc_times_move_to_wall_clock() {
    // Google exporta en UTC: 01:00Z del jueves es 20:00 del miércoles en Bogotá, y el BYDAY se
    // ancla en el miércoles local. La v1 lo dejaba a la 01:00 del jueves.
    let r = ok("BEGIN:VCALENDAR
BEGIN:VEVENT
DTSTART:20260806T010000Z
DTEND:20260806T020000Z
SUMMARY:Noche
RRULE:FREQ=WEEKLY;UNTIL=20260827T045959Z;BYDAY=WE
UID:n
END:VEVENT
END:VCALENDAR
");
    let e = &r.events[0];
    assert_eq!(e.start, dt("2026-08-05T20:00"));
    assert_eq!(e.end, Some(dt("2026-08-05T21:00")));
    assert_eq!(e.until, Some(d("2026-08-26")));
    assert_eq!(e.ics_uid, "n#2");
}

#[test]
fn valarm_does_not_overwrite_the_event() {
    let r = ok("BEGIN:VCALENDAR
BEGIN:VEVENT
DTSTART:20261001T070000
SUMMARY:Con alarma
DESCRIPTION:La de verdad
UID:a
BEGIN:VALARM
ACTION:DISPLAY
DESCRIPTION:This is an event reminder
TRIGGER:-P0DT0H30M0S
END:VALARM
END:VEVENT
END:VCALENDAR
");
    assert_eq!(r.events[0].notes.as_deref(), Some("La de verdad"));
}

#[test]
fn folded_lines_and_crlf() {
    let r = ok(
        "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nDTSTART:20261001T070000\r\nSUMMARY:Un título \r\n muy largo\r\nUID:f\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
    );
    assert_eq!(r.titles, ["Un título muy largo"]);
}

#[test]
fn events_without_start_or_title_are_skipped() {
    let r = ok("BEGIN:VCALENDAR
BEGIN:VEVENT
SUMMARY:Sin inicio
END:VEVENT
BEGIN:VEVENT
DTSTART:20261001T070000
END:VEVENT
END:VCALENDAR
");
    assert_eq!(r.events_in_file, 2);
    assert!(r.events.is_empty());
}

#[test]
fn rejects_garbage_and_oversize() {
    assert_eq!(import("no soy un ics", &bogota), Err(IcsError::NoEvents));
    let big = "x".repeat(MAX_BYTES + 1);
    assert_eq!(import(&big, &bogota), Err(IcsError::TooLarge));
    let one = "BEGIN:VEVENT\nDTSTART:20261001\nSUMMARY:e\nEND:VEVENT\n";
    let many = one.repeat(MAX_VEVENTS + 1);
    assert_eq!(import(&many, &bogota), Err(IcsError::TooManyEvents));
    assert_eq!(
        import(&one.repeat(MAX_VEVENTS), &bogota)
            .unwrap()
            .events
            .len(),
        MAX_VEVENTS
    );
}

#[test]
fn unescape_text_and_entities() {
    assert_eq!(unescape(r"a\, b\; c\\ d\ne"), "a, b; c\\ d\ne");
    assert_eq!(unescape("&Oacute;&ntilde;&#233;&#xE9;&amp;"), "Óñéé&");
    // lo que no es entidad queda literal
    assert_eq!(unescape("A & B &noexiste; &"), "A & B &noexiste; &");
}
