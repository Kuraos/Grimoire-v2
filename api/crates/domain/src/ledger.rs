//! Erario: asientos, arcas, partidas y reliquias (v1: `routers/ledger.py`;
//! `docs/tasks/fase-5-erario.md`).
//!
//! La tesis de la v1 se porta tal cual: el XP premia asentar y revisar, nunca el monto, y gastar de
//! más no penaliza. El dinero va en pesos enteros (`amount_minor`, solo COP) y siempre positivo: el
//! signo lo pone el tipo de asiento. Saldos y ahorro se derivan de los asientos, no se guardan.

use chrono::NaiveDate;

use crate::calendar::is_hex_color;

pub mod month;

/// Tope de un monto, en pesos (fila 91): miles de asientos en el tope siguen dentro del entero
/// seguro de JavaScript (2^53 − 1), que era el tope de la v1 para cada uno.
pub const MAX_AMOUNT: i64 = 1_000_000_000_000;
/// XP de dejar el libro al día, una vez por día del acto (v1: `BASE_XP["ledger_day"]`).
pub const LEDGER_DAY_XP: i64 = 5;
/// XP de cerrar un mes, una sola vez (v1: `BASE_XP["ledger_month_close"]`).
pub const MONTH_CLOSE_XP: i64 = 30;
/// XP plano de una reliquia sellada, sea cual sea su monto (v1: `BASE_XP["relic_achieved"]`).
pub const RELIC_XP: i64 = 50;

/// Tipo de una partida: gasto o ingreso.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flow {
    Expense,
    Income,
}

impl Flow {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "expense" => Some(Self::Expense),
            "income" => Some(Self::Income),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Expense => "expense",
            Self::Income => "income",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    Expense,
    Income,
    Transfer,
}

impl EntryKind {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "expense" => Some(Self::Expense),
            "income" => Some(Self::Income),
            "transfer" => Some(Self::Transfer),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Expense => "expense",
            Self::Income => "income",
            Self::Transfer => "transfer",
        }
    }

    /// `None` en un traspaso: mover dinero entre arcas propias no es gastarlo ni ganarlo.
    pub fn flow(self) -> Option<Flow> {
        match self {
            Self::Expense => Some(Flow::Expense),
            Self::Income => Some(Flow::Income),
            Self::Transfer => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountKind {
    Cash,
    Bank,
    Savings,
    Debt,
}

impl AccountKind {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "cash" => Some(Self::Cash),
            "bank" => Some(Self::Bank),
            "savings" => Some(Self::Savings),
            "debt" => Some(Self::Debt),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Cash => "cash",
            Self::Bank => "bank",
            Self::Savings => "savings",
            Self::Debt => "debt",
        }
    }
}

/// Un asiento tal como llega, para validarlo entero. Que el arca, la partida y la reliquia existan
/// lo comprueba el worker (404); aquí entra lo que hace falta de ellas.
#[derive(Debug, Clone, Copy)]
pub struct EntryFields<'a> {
    pub kind: EntryKind,
    pub amount_minor: i64,
    pub local_date: NaiveDate,
    pub concept: &'a str,
    pub account_id: &'a str,
    pub counter_account_id: Option<&'a str>,
    /// Tipo de su partida, si lleva.
    pub category_flow: Option<Flow>,
    /// Arca de la reliquia a la que aporta, si aporta.
    pub goal_account_id: Option<&'a str>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InvalidEntry {
    Amount,
    Concept,
    /// Posterior a hoy (fila 82).
    FutureDate,
    GoalOutsideTransfer,
    /// El traspaso no toca el arca de la reliquia.
    GoalAccount,
    TransferWithoutTarget,
    TransferToSameAccount,
    TransferWithCategory,
    TargetOutsideTransfer,
    CategoryKind,
}

impl InvalidEntry {
    /// Sin montos ni conceptos: los mensajes de error salen en `wrangler tail` (decisión 9).
    pub fn message(self) -> &'static str {
        match self {
            Self::Amount => "el monto debe estar entre 1 y un billón de pesos",
            Self::Concept => "el concepto no puede estar vacío",
            Self::FutureDate => "la fecha del asiento no puede ser posterior a hoy",
            Self::GoalOutsideTransfer => "solo un traspaso puede aportar a una reliquia",
            Self::GoalAccount => "el aporte tiene que entrar o salir del arca de la reliquia",
            Self::TransferWithoutTarget => "un traspaso necesita un arca de destino",
            Self::TransferToSameAccount => "el traspaso no puede ir al arca de origen",
            Self::TransferWithCategory => "un traspaso no lleva partida",
            Self::TargetOutsideTransfer => "solo un traspaso lleva arca de destino",
            Self::CategoryKind => "la partida no es del mismo tipo que el asiento",
        }
    }
}

/// Las reglas de `_validate_entry` y los `Field` de la v1, más la fecha futura (fila 82).
/// Devuelve el concepto recortado, que es el que se guarda.
pub fn validate_entry<'a>(e: &EntryFields<'a>, today: NaiveDate) -> Result<&'a str, InvalidEntry> {
    use InvalidEntry::*;
    if !(1..=MAX_AMOUNT).contains(&e.amount_minor) {
        return Err(Amount);
    }
    let concept = non_blank(e.concept).ok_or(Concept)?;
    if e.local_date > today {
        return Err(FutureDate);
    }
    let Some(flow) = e.kind.flow() else {
        let target = e.counter_account_id.ok_or(TransferWithoutTarget)?;
        if target == e.account_id {
            return Err(TransferToSameAccount);
        }
        if e.category_flow.is_some() {
            return Err(TransferWithCategory);
        }
        if e.goal_account_id
            .is_some_and(|g| g != e.account_id && g != target)
        {
            return Err(GoalAccount);
        }
        return Ok(concept);
    };
    // ahorrar es mover dinero, no gastarlo: un gasto marcado inflaría la reliquia
    if e.goal_account_id.is_some() {
        return Err(GoalOutsideTransfer);
    }
    if e.counter_account_id.is_some() {
        return Err(TargetOutsideTransfer);
    }
    if e.category_flow.is_some_and(|c| c != flow) {
        return Err(CategoryKind);
    }
    Ok(concept)
}

fn non_blank(raw: &str) -> Option<&str> {
    Some(raw.trim()).filter(|s| !s.is_empty())
}

/// Lo inválido en un arca, una partida, un cerco o una reliquia.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InvalidLedgerItem {
    Name,
    Color,
    Opening,
    Target,
    Budget,
}

impl InvalidLedgerItem {
    pub fn message(self) -> &'static str {
        match self {
            Self::Name => "el nombre no puede estar vacío",
            Self::Color => "el color debe tener el formato #rrggbb",
            Self::Opening => "el saldo inicial no puede pasar de un billón de pesos",
            Self::Target => "la meta debe estar entre 1 y un billón de pesos",
            Self::Budget => "el cerco debe estar entre 0 y un billón de pesos",
        }
    }
}

/// Devuelve el nombre recortado. La apertura lleva signo: una deuda abre en negativo.
pub fn validate_account<'a>(
    name: &'a str,
    opening_minor: i64,
    color: &str,
) -> Result<&'a str, InvalidLedgerItem> {
    let name = validate_category(name, color)?;
    if !(-MAX_AMOUNT..=MAX_AMOUNT).contains(&opening_minor) {
        return Err(InvalidLedgerItem::Opening);
    }
    Ok(name)
}

/// Devuelve el nombre recortado. Que no se repita se comprueba con `category_key`.
pub fn validate_category<'a>(name: &'a str, color: &str) -> Result<&'a str, InvalidLedgerItem> {
    let name = non_blank(name).ok_or(InvalidLedgerItem::Name)?;
    if !is_hex_color(color) {
        return Err(InvalidLedgerItem::Color);
    }
    Ok(name)
}

/// Devuelve el nombre recortado.
pub fn validate_goal(name: &str, target_minor: i64) -> Result<&str, InvalidLedgerItem> {
    let name = non_blank(name).ok_or(InvalidLedgerItem::Name)?;
    if !(1..=MAX_AMOUNT).contains(&target_minor) {
        return Err(InvalidLedgerItem::Target);
    }
    Ok(name)
}

/// Un 0 vale: es «este mes, sin cerco».
pub fn validate_budget(amount_minor: i64) -> Result<(), InvalidLedgerItem> {
    if (0..=MAX_AMOUNT).contains(&amount_minor) {
        Ok(())
    } else {
        Err(InvalidLedgerItem::Budget)
    }
}

/// Clave con la que el nombre de una partida es único dentro de su tipo (fila 95). Se calcula aquí
/// y se guarda: `lower()` de SQLite solo pliega ASCII.
pub fn category_key(name: &str) -> String {
    name.trim().to_lowercase()
}

/// Lo que un asiento mueve.
#[derive(Debug, Clone, Copy)]
pub struct Movement<'a> {
    pub kind: EntryKind,
    pub account_id: &'a str,
    pub counter_account_id: Option<&'a str>,
    pub goal_id: Option<&'a str>,
    pub amount_minor: i64,
}

/// Lo que un traspaso suma (entra) o resta (sale) en un arca.
fn transferred(m: &Movement, account_id: &str) -> i64 {
    if m.counter_account_id == Some(account_id) {
        m.amount_minor
    } else if m.account_id == account_id {
        -m.amount_minor
    } else {
        0
    }
}

/// Saldo de un arca (v1: `_balances`). El worker lo suma en SQL; esta es la definición contra la
/// que se prueba esa consulta.
pub fn balance(account_id: &str, opening_minor: i64, movements: &[Movement]) -> i64 {
    movements.iter().fold(opening_minor, |total, m| {
        total
            + match m.kind {
                EntryKind::Transfer => transferred(m, account_id),
                _ if m.account_id != account_id => 0,
                EntryKind::Income => m.amount_minor,
                EntryKind::Expense => -m.amount_minor,
            }
    })
}

/// Lo ahorrado en una reliquia: los traspasos marcados que entran en su arca menos los que salen
/// (v1: `_goal_progress`). No es el saldo del arca, así que dos reliquias en la misma llevan
/// cuentas separadas. Como `balance`, es la definición contra la que se prueba el SQL.
pub fn relic_saved(goal_id: &str, goal_account_id: &str, movements: &[Movement]) -> i64 {
    movements
        .iter()
        .filter(|m| m.kind == EntryKind::Transfer && m.goal_id == Some(goal_id))
        .map(|m| transferred(m, goal_account_id))
        .sum()
}

/// XP de un asiento nuevo: el del día, si ese día del acto no estaba pagado, y 50 planos si sella
/// una reliquia. Sin multiplicador de racha (v1: `_award_ledger_day`, `_seal_reached_goal`).
pub fn entry_xp(day_already_paid: bool, relic_sealed: bool) -> i64 {
    let day = if day_already_paid { 0 } else { LEDGER_DAY_XP };
    day + if relic_sealed { RELIC_XP } else { 0 }
}
