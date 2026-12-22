//! Casos de la 5.8.1 (fase-5-erario.md): asientos, arcas, partidas y reliquias.
//!
//! Salen de los tests de la v1 (`test_api.py`, 573–1430). Donde la v2 difiere (filas 82, 91 y 95
//! de `caracterizacion-v1.md`) el test dice qué daba la v1.

use chrono::NaiveDate;
use grimoire_domain::ledger::{
    AccountKind, EntryFields, EntryKind, Flow, InvalidEntry, InvalidLedgerItem, MAX_AMOUNT,
    MONTH_CLOSE_XP, Movement, balance, category_key, entry_xp, relic_saved, validate_account,
    validate_budget, validate_category, validate_entry, validate_goal,
};

fn d(s: &str) -> NaiveDate {
    s.parse().unwrap()
}

const TODAY: &str = "2026-12-22";
const COLOR: &str = "#9b7fc4";

/// Un almuerzo de 18 000 con su partida de gasto.
fn expense() -> EntryFields<'static> {
    EntryFields {
        kind: EntryKind::Expense,
        amount_minor: 18_000,
        local_date: d(TODAY),
        concept: "Almuerzo",
        account_id: "banco",
        counter_account_id: None,
        category_flow: Some(Flow::Expense),
        goal_account_id: None,
    }
}

fn transfer() -> EntryFields<'static> {
    EntryFields {
        kind: EntryKind::Transfer,
        amount_minor: 300_000,
        concept: "Al ahorro",
        counter_account_id: Some("ahorro"),
        category_flow: None,
        ..expense()
    }
}

fn check(e: &EntryFields<'static>) -> Result<&'static str, InvalidEntry> {
    validate_entry(e, d(TODAY))
}

fn moved(
    kind: EntryKind,
    from: &'static str,
    to: Option<&'static str>,
    goal: Option<&'static str>,
    amount_minor: i64,
) -> Movement<'static> {
    Movement {
        kind,
        account_id: from,
        counter_account_id: to,
        goal_id: goal,
        amount_minor,
    }
}

// ---------------------------------------------------------------- asientos

#[test]
fn the_three_kinds_of_entry_are_accepted() {
    assert_eq!(check(&expense()), Ok("Almuerzo"));
    assert_eq!(check(&transfer()), Ok("Al ahorro"));
    let income = EntryFields {
        kind: EntryKind::Income,
        category_flow: Some(Flow::Income),
        ..expense()
    };
    assert_eq!(check(&income), Ok("Almuerzo"));
    // sin partida también vale: queda «sin partida» hasta clasificarlo
    let unclassified = EntryFields {
        category_flow: None,
        ..expense()
    };
    assert_eq!(check(&unclassified), Ok("Almuerzo"));
}

#[test]
fn the_amount_is_positive_and_capped() {
    let with = |amount_minor| {
        check(&EntryFields {
            amount_minor,
            ..expense()
        })
    };
    // el signo lo pone el tipo, no el monto
    assert_eq!(with(-18_000), Err(InvalidEntry::Amount));
    assert_eq!(with(0), Err(InvalidEntry::Amount));
    assert!(with(1).is_ok());
    // la v1 llegaba a 2^53 − 1 (fila 91)
    assert!(with(MAX_AMOUNT).is_ok());
    assert_eq!(with(MAX_AMOUNT + 1), Err(InvalidEntry::Amount));
    assert_eq!(MAX_AMOUNT, 1_000_000_000_000);
}

#[test]
fn the_concept_is_trimmed_and_cannot_be_blank() {
    let with = |concept| {
        check(&EntryFields {
            concept,
            ..expense()
        })
    };
    assert_eq!(with("  Café \n"), Ok("Café"));
    assert_eq!(with(""), Err(InvalidEntry::Concept));
    // la v1 lo aceptaba (fila 95)
    assert_eq!(with("  "), Err(InvalidEntry::Concept));
}

#[test]
fn an_entry_cannot_be_in_the_future() {
    let on = |day| {
        check(&EntryFields {
            local_date: d(day),
            ..expense()
        })
    };
    assert!(on(TODAY).is_ok());
    assert!(on("2019-03-01").is_ok());
    // la v1 daba 201 y ya movía el saldo de hoy (fila 82)
    assert_eq!(on("2026-12-23"), Err(InvalidEntry::FutureDate));
}

#[test]
fn a_transfer_needs_another_arca_and_no_category() {
    let no_target = EntryFields {
        counter_account_id: None,
        ..transfer()
    };
    assert_eq!(check(&no_target), Err(InvalidEntry::TransferWithoutTarget));
    let to_itself = EntryFields {
        counter_account_id: Some("banco"),
        ..transfer()
    };
    assert_eq!(check(&to_itself), Err(InvalidEntry::TransferToSameAccount));
    let classified = EntryFields {
        category_flow: Some(Flow::Expense),
        ..transfer()
    };
    assert_eq!(check(&classified), Err(InvalidEntry::TransferWithCategory));
}

#[test]
fn only_a_transfer_has_a_target_arca() {
    let e = EntryFields {
        counter_account_id: Some("ahorro"),
        ..expense()
    };
    assert_eq!(check(&e), Err(InvalidEntry::TargetOutsideTransfer));
}

#[test]
fn the_category_must_be_of_the_same_kind() {
    let e = EntryFields {
        category_flow: Some(Flow::Income),
        ..expense()
    };
    assert_eq!(check(&e), Err(InvalidEntry::CategoryKind));
    let e = EntryFields {
        kind: EntryKind::Income,
        ..expense()
    };
    assert_eq!(check(&e), Err(InvalidEntry::CategoryKind));
}

#[test]
fn only_a_transfer_touching_its_arca_can_feed_a_relic() {
    // v1 `test_only_a_transfer_can_feed_a_relic`
    let spent = EntryFields {
        goal_account_id: Some("banco"),
        ..expense()
    };
    assert_eq!(check(&spent), Err(InvalidEntry::GoalOutsideTransfer));
    let elsewhere = EntryFields {
        goal_account_id: Some("otra"),
        ..transfer()
    };
    assert_eq!(check(&elsewhere), Err(InvalidEntry::GoalAccount));
    // entra en el arca de la reliquia, o sale de ella
    for goal_account_id in [Some("ahorro"), Some("banco")] {
        let e = EntryFields {
            goal_account_id,
            ..transfer()
        };
        assert!(check(&e).is_ok());
    }
}

// ---------------------------------------------------------------- saldos y reliquias

#[test]
fn the_balance_comes_from_the_entries() {
    // v1 `test_balance_is_derived_from_entries_not_stored`
    let lunch = moved(EntryKind::Expense, "caja", None, None, 18_000);
    assert_eq!(balance("caja", 100_000, &[lunch]), 82_000);
    assert_eq!(balance("caja", 100_000, &[]), 100_000);
    let pay = moved(EntryKind::Income, "caja", None, None, 50_000);
    assert_eq!(balance("caja", -200_000, &[lunch, pay]), -168_000);
    // lo de otra arca no cuenta
    assert_eq!(balance("banco", 7, &[lunch, pay]), 7);
}

#[test]
fn a_transfer_leaves_one_arca_and_enters_the_other() {
    // v1 `test_transfer_moves_between_arcas_without_being_spending`
    let t = [moved(
        EntryKind::Transfer,
        "banco",
        Some("ahorro"),
        None,
        300_000,
    )];
    assert_eq!(balance("banco", 500_000, &t), 200_000);
    assert_eq!(balance("ahorro", 0, &t), 300_000);
    assert_eq!(EntryKind::Transfer.flow(), None, "ni gasto ni ingreso");
}

#[test]
fn two_relics_in_one_arca_keep_separate_accounts() {
    // v1 `test_relic_progress_is_derived_and_per_goal`
    let ts = [
        moved(
            EntryKind::Transfer,
            "corriente",
            Some("hucha"),
            Some("sable"),
            740_000,
        ),
        moved(
            EntryKind::Transfer,
            "hucha",
            Some("corriente"),
            Some("sable"),
            140_000,
        ),
        // un traspaso a la hucha sin marcar no es de ninguna reliquia
        moved(
            EntryKind::Transfer,
            "corriente",
            Some("hucha"),
            None,
            90_000,
        ),
    ];
    assert_eq!(relic_saved("sable", "hucha", &ts), 600_000);
    assert_eq!(relic_saved("colchon", "hucha", &ts), 0);
    assert_eq!(balance("hucha", 0, &ts), 690_000);
}

#[test]
fn a_contribution_corrected_into_an_expense_stops_counting() {
    // v1 `test_a_contribution_can_be_corrected_into_a_plain_expense`
    let before = moved(
        EntryKind::Transfer,
        "corriente",
        Some("hucha"),
        Some("meta"),
        100_000,
    );
    assert_eq!(relic_saved("meta", "hucha", &[before]), 100_000);
    assert!(check(&expense()).is_ok());
    let after = moved(EntryKind::Expense, "corriente", None, None, 100_000);
    assert_eq!(relic_saved("meta", "hucha", &[after]), 0);
}

#[test]
fn a_relic_pays_a_flat_fifty_on_top_of_the_day() {
    // v1 `test_relic_pays_a_flat_fifty_no_matter_the_amount`
    assert_eq!(entry_xp(false, true), 55);
    assert_eq!(entry_xp(true, true), 50);
    assert_eq!(entry_xp(false, false), 5);
    assert_eq!(entry_xp(true, false), 0);
    assert_eq!(MONTH_CLOSE_XP, 30);
}

// ---------------------------------------------------------------- arcas, partidas y reliquias

#[test]
fn an_arca_has_a_name_a_color_and_a_bounded_opening() {
    assert_eq!(validate_account(" Banco ", 0, COLOR), Ok("Banco"));
    assert_eq!(
        validate_account("  ", 0, COLOR),
        Err(InvalidLedgerItem::Name)
    );
    assert_eq!(
        validate_account("Banco", 0, "morado"),
        Err(InvalidLedgerItem::Color)
    );
    // una deuda abre en negativo; la v1 no tenía piso (fila 91)
    assert!(validate_account("Tarjeta", -MAX_AMOUNT, COLOR).is_ok());
    assert!(validate_account("Banco", MAX_AMOUNT, COLOR).is_ok());
    for opening in [-MAX_AMOUNT - 1, MAX_AMOUNT + 1, i64::MIN] {
        assert_eq!(
            validate_account("Banco", opening, COLOR),
            Err(InvalidLedgerItem::Opening)
        );
    }
}

#[test]
fn a_category_name_is_trimmed_and_compared_without_case() {
    assert_eq!(validate_category(" Ocio ", COLOR), Ok("Ocio"));
    assert_eq!(validate_category(" ", COLOR), Err(InvalidLedgerItem::Name));
    assert_eq!(
        validate_category("Ocio", "#fff"),
        Err(InvalidLedgerItem::Color)
    );
    // la v1 dejaba convivir «ocio» y «Ocio» (fila 95)
    assert_eq!(category_key(" OCIO"), category_key("Ocio"));
    // `lower()` de SQLite no pliega la Ó
    assert_eq!(category_key("EDUCACIÓN"), category_key("Educación"));
    // la tilde sí distingue
    assert_ne!(category_key("Educacion"), category_key("Educación"));
}

#[test]
fn a_relic_needs_a_name_and_a_positive_target() {
    assert_eq!(validate_goal(" Sable nuevo ", 1_200_000), Ok("Sable nuevo"));
    assert_eq!(validate_goal("", 1), Err(InvalidLedgerItem::Name));
    assert_eq!(validate_goal("Sable", 0), Err(InvalidLedgerItem::Target));
    assert!(validate_goal("Sable", MAX_AMOUNT).is_ok());
    assert_eq!(
        validate_goal("Sable", MAX_AMOUNT + 1),
        Err(InvalidLedgerItem::Target)
    );
}

#[test]
fn a_budget_goes_from_zero_to_the_cap() {
    // v1 `test_budget_rejects_a_negative_cerco`; 0 es «este mes, sin cerco»
    assert!(validate_budget(0).is_ok());
    assert!(validate_budget(MAX_AMOUNT).is_ok());
    assert_eq!(validate_budget(-1), Err(InvalidLedgerItem::Budget));
    assert_eq!(
        validate_budget(MAX_AMOUNT + 1),
        Err(InvalidLedgerItem::Budget)
    );
}

#[test]
fn kinds_round_trip_with_the_names_of_the_v1() {
    for s in ["expense", "income", "transfer"] {
        assert_eq!(EntryKind::parse(s).unwrap().as_str(), s);
    }
    for s in ["expense", "income"] {
        assert_eq!(Flow::parse(s).unwrap().as_str(), s);
    }
    for s in ["cash", "bank", "savings", "debt"] {
        assert_eq!(AccountKind::parse(s).unwrap().as_str(), s);
    }
    assert_eq!(EntryKind::parse("Expense"), None);
    assert_eq!(Flow::parse("transfer"), None);
    assert_eq!(AccountKind::parse("crypto"), None);
}
