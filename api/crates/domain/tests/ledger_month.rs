//! Casos de la 5.8.2 (fase-5-erario.md): el mes, los cercos, el resumen y el cierre.
//!
//! Salen de los tests de la v1 (`test_api.py`, 573–1390). Donde la v2 difiere (filas 79, 83 y 84
//! de `caracterizacion-v1.md`) el test dice qué daba la v1.

use chrono::NaiveDate;
use grimoire_domain::ledger::month::{
    Budget, BudgetRow, CannotClose, Category, CategoryTotal, Month, MonthEntry, MonthSummary,
    can_close, effective_budgets, month_summary,
};
use grimoire_domain::ledger::{EntryKind, Flow};

fn d(s: &str) -> NaiveDate {
    s.parse().unwrap()
}

fn m(s: &str) -> Month {
    Month::parse(s).unwrap()
}

const TODAY: &str = "2026-12-22";

fn row(category_id: &'static str, month: &str, amount_minor: i64) -> BudgetRow<'static> {
    BudgetRow {
        category_id,
        month: m(month),
        amount_minor,
    }
}

fn category(id: &'static str, flow: Flow) -> Category<'static> {
    Category {
        id,
        flow,
        archived: false,
    }
}

fn entry(
    kind: EntryKind,
    day: &str,
    category_id: Option<&'static str>,
    amount_minor: i64,
) -> MonthEntry<'static> {
    MonthEntry {
        kind,
        local_date: d(day),
        category_id,
        amount_minor,
    }
}

fn total(
    category_id: Option<&'static str>,
    flow: Flow,
    total_minor: i64,
    budget_minor: Option<i64>,
) -> CategoryTotal<'static> {
    CategoryTotal {
        category_id,
        flow,
        total_minor,
        budget_minor,
    }
}

fn catalog() -> [Category<'static>; 3] {
    [
        category("comida", Flow::Expense),
        category("ocio", Flow::Expense),
        category("sueldo", Flow::Income),
    ]
}

fn summary(
    month: &str,
    entries: &[MonthEntry<'static>],
    rows: &[BudgetRow<'static>],
) -> MonthSummary<'static> {
    month_summary(entries, &catalog(), rows, m(month), d(TODAY))
}

// ---------------------------------------------------------------- el mes

#[test]
fn a_month_is_exactly_four_digits_dash_two() {
    assert_eq!(m("2026-08").to_string(), "2026-08");
    assert_eq!(Month::of(d(TODAY)), m("2026-12"));
    // «2026-8» pasaba en la v1 y se ordenaba mal como texto (fila 83)
    for bad in [
        "2026-8",
        "2026-13",
        "2026-00",
        "noviembre",
        "",
        "2026-08 ",
        "2026-08-01",
        "2026/08",
        "+026-08",
        "20é6-08",
    ] {
        assert_eq!(Month::parse(bad), None, "{bad:?}");
    }
}

#[test]
fn the_bounds_follow_the_calendar() {
    let bounds = |s| (m(s).first(), m(s).last());
    assert_eq!(bounds("2026-08"), (d("2026-08-01"), d("2026-08-31")));
    assert_eq!(bounds("2026-12"), (d("2026-12-01"), d("2026-12-31")));
    assert_eq!(bounds("2027-02").1, d("2027-02-28"));
    assert_eq!(bounds("2028-02").1, d("2028-02-29"));
}

#[test]
fn days_left_counts_today_and_never_goes_below_zero() {
    // v1 `test_days_left_never_divides_by_zero`
    let left = |s| m(s).days_left(d(TODAY));
    assert_eq!(left("2020-01"), 0);
    assert_eq!(left("2026-11"), 0);
    assert_eq!(left("2026-12"), 10);
    assert_eq!(left("2099-01"), 31);
    assert_eq!(m("2026-12").days_left(d("2026-12-31")), 1);
    assert_eq!(m("2026-12").days_left(d("2026-12-01")), 31);
}

// ---------------------------------------------------------------- cercos

#[test]
fn a_budget_carries_forward_until_the_next_one() {
    // v1 `test_a_budget_belongs_to_a_month_and_carries_forward` y
    // `test_changing_a_budget_later_never_rewrites_the_past`; las filas, sin ordenar
    let rows = [row("c", "2028-11", 200_000), row("c", "2028-08", 500_000)];
    let at = |s| effective_budgets(&rows, m(s)).get("c").copied();
    let budget = |amount_minor, source: &str| {
        Some(Budget {
            amount_minor,
            source: m(source),
        })
    };
    assert_eq!(at("2028-07"), None);
    assert_eq!(at("2028-08"), budget(500_000, "2028-08"));
    assert_eq!(at("2028-09"), budget(500_000, "2028-08"));
    assert_eq!(at("2028-11"), budget(200_000, "2028-11"));
    assert_eq!(at("2029-01"), budget(200_000, "2028-11"));
}

#[test]
fn a_zero_cuts_the_inheritance() {
    // v1 `test_a_zero_budget_cuts_the_inheritance_on_purpose`
    let rows = [row("c", "2029-01", 300_000), row("c", "2029-02", 0)];
    let at = |s| effective_budgets(&rows, m(s)).contains_key("c");
    assert!(at("2029-01"));
    assert!(!at("2029-02"));
    assert!(!at("2029-03"));
}

// ---------------------------------------------------------------- resumen

#[test]
fn assignments_drive_available_and_leave_the_leak_visible() {
    // v1, el test del mismo nombre
    let rows = [row("comida", "2027-03", 500_000)];
    let s = summary(
        "2027-03",
        &[
            entry(EntryKind::Expense, "2027-03-04", Some("comida"), 180_000),
            entry(EntryKind::Expense, "2027-03-04", Some("ocio"), 90_000),
            entry(EntryKind::Expense, "2027-03-05", None, 10_000),
        ],
        &rows,
    );
    assert_eq!(s.budget_total_minor, 500_000);
    assert_eq!(s.budgeted_spent_minor, 180_000);
    assert_eq!(s.available_minor, 320_000);
    assert_eq!(s.unbudgeted_spent_minor, 100_000);
    assert_eq!(s.expense_minor, 280_000);
    assert_eq!(s.net_minor, -280_000);
    assert_eq!(s.entry_count, 3);
    assert_eq!(s.unclassified_count, 1);
    assert_eq!(s.days_with_entries, 2);
    assert_eq!(s.days_left, 31);
    assert_eq!(
        s.by_category,
        [
            total(Some("comida"), Flow::Expense, 180_000, Some(500_000)),
            total(Some("ocio"), Flow::Expense, 90_000, None),
            total(None, Flow::Expense, 10_000, None),
        ]
    );
}

#[test]
fn a_budgeted_category_shows_before_the_first_expense() {
    let s = summary("2027-04", &[], &[row("comida", "2027-03", 500_000)]);
    assert_eq!(s.available_minor, 500_000);
    assert_eq!(
        s.by_category,
        [total(Some("comida"), Flow::Expense, 0, Some(500_000))]
    );
}

#[test]
fn available_goes_negative_when_overspent() {
    let s = summary(
        "2026-08",
        &[entry(
            EntryKind::Expense,
            "2026-08-11",
            Some("ocio"),
            990_000,
        )],
        &[row("ocio", "2026-08", 10_000)],
    );
    assert_eq!(s.available_minor, -980_000);
}

#[test]
fn a_transfer_is_neither_spending_nor_unclassified() {
    let s = summary(
        "2026-09",
        &[entry(EntryKind::Transfer, "2026-09-10", None, 300_000)],
        &[],
    );
    assert_eq!((s.income_minor, s.expense_minor), (0, 0));
    assert_eq!(s.unclassified_count, 0);
    assert!(s.by_category.is_empty());
    // pero es un asiento, y un día con libro
    assert_eq!((s.entry_count, s.days_with_entries), (1, 1));
}

#[test]
fn unclassified_income_is_not_shown_as_spending() {
    // la v1 daba una sola fila «Sin partida» de gasto por 52 000 (fila 79)
    let s = summary(
        "2026-08",
        &[
            entry(EntryKind::Income, "2026-08-01", None, 50_000),
            entry(EntryKind::Expense, "2026-08-02", None, 2_000),
            entry(EntryKind::Income, "2026-08-03", Some("sueldo"), 900_000),
        ],
        &[],
    );
    assert_eq!(
        s.by_category,
        [
            total(Some("sueldo"), Flow::Income, 900_000, None),
            total(None, Flow::Income, 50_000, None),
            total(None, Flow::Expense, 2_000, None),
        ]
    );
    assert_eq!((s.income_minor, s.expense_minor), (950_000, 2_000));
    assert_eq!(s.net_minor, 948_000);
    // los dos siguen por clasificar
    assert_eq!(s.unclassified_count, 2);
}

#[test]
fn an_archived_category_keeps_its_spending_but_not_its_budget() {
    // v1 `test_archived_category_budget_does_not_inflate_the_total`
    let retired = [
        Category {
            archived: true,
            ..category("viejo", Flow::Expense)
        },
        category("ocio", Flow::Expense),
    ];
    let rows = [
        row("viejo", "2029-09", 700_000),
        row("ocio", "2029-09", 1_000),
    ];
    let spent = [entry(
        EntryKind::Expense,
        "2029-09-02",
        Some("viejo"),
        30_000,
    )];
    let s = month_summary(&spent, &retired, &rows, m("2029-09"), d(TODAY));
    assert_eq!(s.budget_total_minor, 1_000);
    assert_eq!(s.available_minor, 1_000);
    assert_eq!(s.unbudgeted_spent_minor, 30_000);
    assert_eq!(
        s.by_category,
        [
            // la v1 le dejaba el cerco en su fila aunque no contaba en el total (fila 79)
            total(Some("viejo"), Flow::Expense, 30_000, None),
            total(Some("ocio"), Flow::Expense, 0, Some(1_000)),
        ]
    );
    // sin gasto, una archivada no aparece
    let s = month_summary(&[], &retired, &rows, m("2029-09"), d(TODAY));
    assert_eq!(s.by_category.len(), 1);
}

// ---------------------------------------------------------------- cierre

#[test]
fn a_month_closes_from_its_last_day_and_only_with_entries() {
    // la v1 cerraba cualquier mes ya empezado, también vacío (fila 84)
    let dec = m("2026-12");
    assert_eq!(
        can_close(dec, 3, d("2026-12-30")),
        Err(CannotClose::NotOver)
    );
    assert_eq!(can_close(dec, 3, d("2026-12-31")), Ok(()));
    assert_eq!(can_close(dec, 1, d("2027-03-15")), Ok(()));
    assert_eq!(can_close(dec, 0, d("2026-12-31")), Err(CannotClose::Empty));
    assert_eq!(
        can_close(m("2099-01"), 0, d(TODAY)),
        Err(CannotClose::NotOver)
    );
}
