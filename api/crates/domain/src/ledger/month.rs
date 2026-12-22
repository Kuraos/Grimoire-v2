//! El mes del erario: cercos, resumen y cierre (v1: `effective_budgets`, `month_summary` y
//! `close_month` de `routers/ledger.py`).

use std::collections::{BTreeSet, HashMap};

use chrono::{Datelike, Days, Months, NaiveDate};

use super::{EntryKind, Flow};

/// Mes calendario ya validado.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Month {
    first: NaiveDate,
}

impl Month {
    pub fn of(date: NaiveDate) -> Self {
        Self {
            first: date - Days::new(u64::from(date.day0())),
        }
    }

    /// Exactamente `AAAA-MM`: la v1 aceptaba `2026-8`, que como texto va después de `2026-12`
    /// (fila 83). Un mes futuro es válido: se puede mirar y asignar.
    pub fn parse(raw: &str) -> Option<Self> {
        let b = raw.as_bytes();
        let shape = b.len() == 7
            && b[..4].iter().all(u8::is_ascii_digit)
            && b[4] == b'-'
            && b[5..].iter().all(u8::is_ascii_digit);
        if !shape {
            return None;
        }
        NaiveDate::from_ymd_opt(raw[..4].parse().ok()?, raw[5..].parse().ok()?, 1)
            .map(|first| Self { first })
    }

    pub fn first(self) -> NaiveDate {
        self.first
    }

    pub fn last(self) -> NaiveDate {
        self.first + Months::new(1) - Days::new(1)
    }

    /// Días que quedan, hoy incluido: 0 si el mes ya pasó, todos si no ha empezado (v1:
    /// `days_left`). El margen diario divide por esto, así que la vista comprueba el 0.
    pub fn days_left(self, today: NaiveDate) -> u32 {
        let from = self.first.max(today);
        (self.last() - from).num_days().saturating_add(1).max(0) as u32
    }
}

impl std::fmt::Display for Month {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:04}-{:02}", self.first.year(), self.first.month())
    }
}

/// Cerco escrito para una partida en un mes.
#[derive(Debug, Clone, Copy)]
pub struct BudgetRow<'a> {
    pub category_id: &'a str,
    pub month: Month,
    pub amount_minor: i64,
}

/// Cerco vigente, con el mes del que viene.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Budget {
    pub amount_minor: i64,
    pub source: Month,
}

/// Cerco vigente de cada partida en `month`: su fila más reciente con mes ≤ al pedido. Así cambiar
/// el de noviembre no reescribe agosto. Un 0 es «este mes, sin cerco» y corta la herencia: esa
/// partida no sale. Lo que sobra de un mes no pasa al siguiente (decisión 4).
pub fn effective_budgets<'a>(rows: &[BudgetRow<'a>], month: Month) -> HashMap<&'a str, Budget> {
    let mut latest: HashMap<&str, Budget> = HashMap::new();
    for r in rows.iter().filter(|r| r.month <= month) {
        let b = Budget {
            amount_minor: r.amount_minor,
            source: r.month,
        };
        latest
            .entry(r.category_id)
            .and_modify(|old| {
                if old.source < b.source {
                    *old = b;
                }
            })
            .or_insert(b);
    }
    latest.retain(|_, b| b.amount_minor > 0);
    latest
}

#[derive(Debug, Clone, Copy)]
pub struct Category<'a> {
    pub id: &'a str,
    pub flow: Flow,
    pub archived: bool,
}

/// Lo que el resumen necesita de un asiento.
#[derive(Debug, Clone, Copy)]
pub struct MonthEntry<'a> {
    pub kind: EntryKind,
    pub local_date: NaiveDate,
    pub category_id: Option<&'a str>,
    pub amount_minor: i64,
}

/// Una fila del reparto. `category_id: None` es «Sin partida».
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CategoryTotal<'a> {
    pub category_id: Option<&'a str>,
    pub flow: Flow,
    pub total_minor: i64,
    pub budget_minor: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonthSummary<'a> {
    pub income_minor: i64,
    pub expense_minor: i64,
    pub net_minor: i64,
    /// Traspasos incluidos.
    pub entry_count: usize,
    /// Gastos e ingresos sin partida; un traspaso no lleva.
    pub unclassified_count: usize,
    pub days_with_entries: usize,
    pub budget_total_minor: i64,
    /// Gasto dentro de los cercos.
    pub budgeted_spent_minor: i64,
    /// El resto del gasto: va aparte para que no se coma el disponible ni quede escondido.
    pub unbudgeted_spent_minor: i64,
    /// Negativo si se pasó. No penaliza.
    pub available_minor: i64,
    pub days_left: u32,
    /// De mayor a menor; en empate, el orden de `categories` y al final «Sin partida».
    pub by_category: Vec<CategoryTotal<'a>>,
}

/// Resumen de un mes (v1: `month_summary`). `entries` son los de ese mes y `categories` todas, con
/// las archivadas: conservan su gasto. Solo las de gasto sin archivar tienen cerco.
pub fn month_summary<'a>(
    entries: &[MonthEntry<'a>],
    categories: &[Category<'a>],
    budget_rows: &[BudgetRow<'a>],
    month: Month,
    today: NaiveDate,
) -> MonthSummary<'a> {
    let budgets = effective_budgets(budget_rows, month);
    let (mut income, mut expense, mut unclassified) = (0, 0, 0);
    let mut totals: HashMap<Option<&str>, i64> = HashMap::new();
    // «Sin partida» se separa por tipo: la v1 sumaba los ingresos como gasto (fila 79)
    let (mut loose_income, mut loose_expense) = (0, 0);
    for e in entries {
        let Some(flow) = e.kind.flow() else { continue };
        let (all, loose) = match flow {
            Flow::Income => (&mut income, &mut loose_income),
            Flow::Expense => (&mut expense, &mut loose_expense),
        };
        *all += e.amount_minor;
        if e.category_id.is_none() {
            *loose += e.amount_minor;
            unclassified += 1;
        } else {
            *totals.entry(e.category_id).or_insert(0) += e.amount_minor;
        }
    }

    let mut by_category: Vec<CategoryTotal> = categories
        .iter()
        .filter_map(|c| {
            let budget_minor = budgets
                .get(c.id)
                .filter(|_| c.flow == Flow::Expense && !c.archived)
                .map(|b| b.amount_minor);
            let spent = totals.get(&Some(c.id)).copied();
            // con cerco y sin gasto también sale: «todavía no has tocado esto»
            (spent.is_some() || budget_minor.is_some()).then_some(CategoryTotal {
                category_id: Some(c.id),
                flow: c.flow,
                total_minor: spent.unwrap_or(0),
                budget_minor,
            })
        })
        .collect();
    for (flow, total_minor) in [(Flow::Expense, loose_expense), (Flow::Income, loose_income)] {
        if total_minor > 0 {
            by_category.push(CategoryTotal {
                category_id: None,
                flow,
                total_minor,
                budget_minor: None,
            });
        }
    }
    by_category.sort_by_key(|c| std::cmp::Reverse(c.total_minor));

    let (budget_total, budgeted_spent) = by_category
        .iter()
        .filter_map(|c| Some((c.budget_minor?, c.total_minor)))
        .fold((0, 0), |(b, s), (budget, spent)| (b + budget, s + spent));
    MonthSummary {
        income_minor: income,
        expense_minor: expense,
        net_minor: income - expense,
        entry_count: entries.len(),
        unclassified_count: unclassified,
        days_with_entries: entries
            .iter()
            .map(|e| e.local_date)
            .collect::<BTreeSet<_>>()
            .len(),
        budget_total_minor: budget_total,
        budgeted_spent_minor: budgeted_spent,
        unbudgeted_spent_minor: expense - budgeted_spent,
        available_minor: budget_total - budgeted_spent,
        days_left: month.days_left(today),
        by_category,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CannotClose {
    /// Antes de su último día.
    NotOver,
    /// Sin asientos.
    Empty,
}

impl CannotClose {
    pub fn message(self) -> &'static str {
        match self {
            Self::NotOver => "un mes se cierra desde su último día",
            Self::Empty => "un mes sin asientos no se cierra",
        }
    }
}

/// ¿Se puede cerrar por primera vez? Desde el último día del mes y con algún asiento (fila 84).
/// Corregir los textos de un cierre ya hecho no pasa por aquí: no paga ni cambia las cifras.
pub fn can_close(month: Month, entry_count: usize, today: NaiveDate) -> Result<(), CannotClose> {
    if today < month.last() {
        Err(CannotClose::NotOver)
    } else if entry_count == 0 {
        Err(CannotClose::Empty)
    } else {
        Ok(())
    }
}
