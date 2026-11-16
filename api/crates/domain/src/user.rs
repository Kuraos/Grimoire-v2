//! Datos del usuario que se pueden editar (fase-5-ajustes.md, decisión B).

/// Tope del nombre, en caracteres.
pub const MAX_NAME_CHARS: usize = 40;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InvalidName {
    Empty,
    TooLong,
}

/// Nombre recortado; vacío o de más de 40 caracteres se rechaza.
pub fn normalize_name(raw: &str) -> Result<String, InvalidName> {
    let name = raw.trim();
    if name.is_empty() {
        Err(InvalidName::Empty)
    } else if name.chars().count() > MAX_NAME_CHARS {
        Err(InvalidName::TooLong)
    } else {
        Ok(name.to_owned())
    }
}
