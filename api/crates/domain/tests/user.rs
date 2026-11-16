//! Casos de la 5.3.1 (fase-5-ajustes.md, decisión B): nombre del usuario en `PATCH /user`.

use grimoire_domain::user::{InvalidName, MAX_NAME_CHARS, normalize_name};

#[test]
fn name_is_trimmed() {
    assert_eq!(normalize_name("  Johan  ").unwrap(), "Johan");
    assert_eq!(
        normalize_name("Escriba Errante").unwrap(),
        "Escriba Errante"
    );
}

#[test]
fn empty_or_blank_name_is_rejected() {
    // v1 lo ignoraba con 200; la v2 responde 422
    assert_eq!(normalize_name(""), Err(InvalidName::Empty));
    assert_eq!(normalize_name("   \t "), Err(InvalidName::Empty));
}

#[test]
fn length_counts_characters_not_bytes() {
    assert_eq!(MAX_NAME_CHARS, 40);
    let forty = "Ñ".repeat(40); // 80 bytes
    assert_eq!(normalize_name(&forty).unwrap(), forty);
    assert_eq!(normalize_name(&"Ñ".repeat(41)), Err(InvalidName::TooLong));
    // los espacios de los bordes no cuentan
    assert_eq!(
        normalize_name(&format!("  {}  ", "a".repeat(40))).unwrap(),
        "a".repeat(40)
    );
}
