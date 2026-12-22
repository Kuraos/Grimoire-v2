//! Las sentencias reales, contra SQLite (D1 es SQLite). Un `batch` se aplica como transacción.
use super::*;
use grimoire_domain::ledger::{balance, relic_saved};
use rusqlite::types::Value;
use rusqlite::{Connection, Row, params};

const TODAY: &str = "2026-12-22";
const CASH: &str = "00000000-0000-7000-8000-00000000a001";
const FOOD: &str = "00000000-0000-7000-8000-00000000e001";
const FUN: &str = "00000000-0000-7000-8000-00000000e005";
const PAY: &str = "00000000-0000-7000-8000-00000000e008";

fn db() -> Connection {
    let c = Connection::open_in_memory().unwrap();
    c.pragma_update(None, "foreign_keys", true).unwrap();
    c.execute_batch(concat!(
        include_str!("../../../../migrations/0001_init.sql"),
        include_str!("../../../../migrations/0002_lives.sql"),
        include_str!("../../../../migrations/0003_achievements.sql"),
        include_str!("../../../../migrations/0004_undo_and_categories.sql"),
        include_str!("../../../../migrations/0014_ledger.sql"),
    ))
    .unwrap();
    for (id, opening) in [("banco", 500_000), ("ahorro", 0)] {
        c.execute(
            INSERT_ACCOUNT,
            params![id, id, "bank", opening, "#9b7fc4", "t"],
        )
        .unwrap();
    }
    c
}

fn d(s: &str) -> NaiveDate {
    s.parse().unwrap()
}

fn count(c: &Connection, sql: &str) -> i64 {
    c.query_row(sql, [], |r| r.get(0)).unwrap()
}

fn xp(c: &Connection) -> i64 {
    count(c, "SELECT xp FROM users")
}

fn text(v: &str) -> Option<String> {
    Some(v.to_owned())
}

fn expense(id: &str, amount: i64) -> Entry {
    Entry {
        id: id.into(),
        kind: EntryKind::Expense,
        account_id: "banco".into(),
        counter_account_id: None,
        category_id: text(FOOD),
        goal_id: None,
        amount_minor: amount,
        local_date: d(TODAY),
        concept: " Almuerzo ".into(),
    }
}

/// Aporte de banco a ahorro, marcado con la reliquia.
fn aporte(id: &str, amount: i64, goal: &str) -> Entry {
    Entry {
        kind: EntryKind::Transfer,
        counter_account_id: text("ahorro"),
        category_id: None,
        goal_id: text(goal),
        ..expense(id, amount)
    }
}

fn relic(c: &Connection, id: &str, target: i64) {
    let n = c
        .execute(
            INSERT_GOAL,
            params![id, id, target, "ahorro", None::<String>, "t"],
        )
        .unwrap();
    assert_eq!(n, 1);
}

fn status(e: AppError) -> u16 {
    match e {
        AppError::NotFound(_) => 404,
        AppError::Invalid(_) => 422,
        _ => 500,
    }
}

/// `save_entry` sin HTTP: mismas lecturas, mismo plan y mismas escrituras. Devuelve el código, el XP
/// pagado y los logros. `now` distingue dos escrituras.
fn save(
    c: &mut Connection,
    mut e: Entry,
    pay_on: Option<&str>,
    now: &str,
) -> Result<(u16, i64, Vec<&'static str>), u16> {
    let exists: i64 = c.query_row(ENTRY_EXISTS, [&e.id], |r| r.get(0)).unwrap();
    if exists > 0 && pay_on.is_some() {
        return Ok((200, 0, vec![]));
    }
    if exists == 0 && pay_on.is_none() {
        return Err(404);
    }
    let refs = c
        .query_row(
            REFS,
            params![
                e.account_id,
                e.counter_account_id,
                e.category_id,
                e.goal_id,
                e.id
            ],
            |r| {
                Ok(Refs {
                    account: r.get("account")?,
                    counter: r.get("counter")?,
                    category_kind: r.get("category_kind")?,
                    goal_account_id: r.get("goal_account_id")?,
                    goal_target: r.get("goal_target")?,
                    goal_sealed: r.get("goal_sealed")?,
                    goal_saved: r.get("goal_saved")?,
                })
            },
        )
        .unwrap();
    check_entry(&mut e, &refs, d(TODAY)).map_err(status)?;
    let day = pay_on.map(|l| pay_day(d(l), d(TODAY)).to_string());
    let day_paid: i64 = c.query_row(DAY_PAID, [&day], |r| r.get(0)).unwrap();
    let st = EntryState {
        user_xp: xp(c),
        day_paid: pay_on.is_none() || day_paid != 0,
        ledger_days: count(c, LEDGER_DAYS) as u32,
        sealed_relics: count(c, SEALED_RELICS) as u32,
        unlocked: unlocked(c),
    };
    let earned = plan_entry(&e, &refs, &st);
    let (day_xp, relic_xp) = (Uuid::now_v7().to_string(), Uuid::now_v7().to_string());
    let on = e.local_date.to_string();
    let user: String = c.query_row(USER, [], |r| r.get(0)).unwrap();
    let t = c.transaction().unwrap();
    let kind = e.kind.as_str();
    if pay_on.is_some() {
        t.execute(
            INSERT_ENTRY,
            params![
                e.id,
                kind,
                e.account_id,
                e.counter_account_id,
                e.category_id,
                e.goal_id,
                e.amount_minor,
                on,
                e.concept,
                now
            ],
        )
        .unwrap();
    } else {
        t.execute(
            UPDATE_ENTRY,
            params![
                e.id,
                kind,
                e.account_id,
                e.counter_account_id,
                e.category_id,
                e.goal_id,
                e.amount_minor,
                on,
                e.concept
            ],
        )
        .unwrap();
    }
    let sum = |sql: &str, p: &[&dyn rusqlite::ToSql]| -> i64 {
        t.prepare(sql)
            .unwrap()
            .query_map(p, |r| r.get::<_, i64>(0))
            .unwrap()
            .map(Result::unwrap)
            .sum()
    };
    let mut paid = sum(GRANT_DAY, params![day_xp, day, LEDGER_DAY_XP, now]);
    t.execute(SEAL_RELIC, params![now, e.goal_id]).unwrap();
    paid += sum(GRANT_RELIC, params![relic_xp, RELIC_XP, now, e.goal_id]);
    t.execute(
        PAY_USER,
        params![serde_json::json!([day_xp, relic_xp]).to_string(), user],
    )
    .unwrap();
    t.commit().unwrap();
    unlock(c, &earned);
    Ok((if pay_on.is_some() { 201 } else { 200 }, paid, earned))
}

fn unlocked(c: &Connection) -> BTreeSet<String> {
    c.prepare(UNLOCKED)
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

fn unlock(c: &Connection, earned: &[&str]) {
    let n = c
        .prepare(UNLOCK_ACHIEVEMENTS)
        .unwrap()
        .query_map(params!["t", serde_json::json!(earned).to_string()], |r| {
            r.get::<_, String>(0)
        })
        .unwrap()
        .count();
    assert_eq!(n, earned.len(), "todos existen en el catálogo y son nuevos");
}

fn post(c: &mut Connection, e: Entry) -> Result<(u16, i64, Vec<&'static str>), u16> {
    let now = Uuid::now_v7().to_string();
    save(c, e, Some(TODAY), &now)
}

fn put(c: &mut Connection, e: Entry) -> Result<(u16, i64, Vec<&'static str>), u16> {
    let now = Uuid::now_v7().to_string();
    save(c, e, None, &now)
}

fn paid_xp(r: Result<(u16, i64, Vec<&'static str>), u16>) -> i64 {
    r.unwrap().1
}

fn delete_entry(c: &Connection, id: &str) {
    c.execute("DELETE FROM ledger_entries WHERE id = ?1", [id])
        .unwrap();
}

fn balance_of(c: &Connection, id: &str) -> i64 {
    c.query_row(SELECT_ACCOUNT, [id], |r| r.get("balance_minor"))
        .unwrap()
}

fn saved_in(c: &Connection, id: &str) -> i64 {
    c.query_row(SELECT_GOAL, [id], |r| r.get("saved_minor"))
        .unwrap()
}

/// `archive_or_delete`: `Some(archivada)` si la fila sigue, `None` si se borró.
fn remove(c: &Connection, table: &str, id: &str, archive: &str, delete: &str) -> Option<bool> {
    c.execute(archive, [id]).unwrap();
    c.execute(delete, [id]).unwrap();
    c.query_row(
        &format!("SELECT archived FROM {table} WHERE id = ?1"),
        [id],
        |r| r.get(0),
    )
    .ok()
}

// ---------- siembra ----------

#[test]
fn seeded_names_have_the_key_of_the_domain() {
    let c = db();
    let rows: Vec<(String, String)> = c
        .prepare("SELECT name, name_key FROM ledger_categories")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(rows.len(), 8);
    for (name, key) in rows {
        assert_eq!(category_key(&name), key);
    }
}

// ---------- XP del día ----------

#[test]
fn the_day_pays_once() {
    // v1 `test_ledger_pays_once_a_day_no_matter_how_many_entries`
    let mut c = db();
    assert_eq!(
        post(&mut c, expense("a", 1000)),
        Ok((201, 5, vec!["first_entry"]))
    );
    assert_eq!(post(&mut c, expense("b", 1000)), Ok((201, 0, vec![])));
    assert_eq!(xp(&c), 5);
}

#[test]
fn old_expenses_written_today_are_one_day() {
    // v1 `test_ledger_xp_is_not_retroactive`
    let mut c = db();
    let total: i64 = (1..=15)
        .map(|day| {
            let e = Entry {
                local_date: d(&format!("2026-05-{day:02}")),
                ..expense(&format!("e{day}"), 1000)
            };
            paid_xp(post(&mut c, e))
        })
        .sum();
    assert_eq!((total, xp(&c)), (5, 5));
    assert_eq!(count(&c, LEDGER_DAYS), 1);
}

#[test]
fn the_paid_day_is_the_day_of_the_act() {
    // anotado sin conexión anteayer: paga ese día, y hoy sigue disponible
    let mut c = db();
    let two_ago = save(&mut c, expense("a", 1), Some("2026-12-20"), "t1");
    assert_eq!(paid_xp(two_ago), 5);
    assert_eq!(paid_xp(post(&mut c, expense("b", 1))), 5);
    let day: String = c
        .query_row(
            "SELECT MIN(source_id) FROM xp_log WHERE source = 'ledger_day'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(day, "2026-12-20");
    // de hace 5 días: paga hoy, que ya está pagado
    let old = save(&mut c, expense("c", 1), Some("2026-12-17"), "t2");
    assert_eq!(paid_xp(old), 0);
}

#[test]
fn deleting_and_reposting_does_not_pay_again() {
    // v1 `test_ledger_xp_cannot_be_farmed_by_deleting_and_reposting`
    let mut c = db();
    post(&mut c, expense("a", 1000)).unwrap();
    for i in 0..5 {
        delete_entry(&c, "a");
        assert_eq!(paid_xp(post(&mut c, expense("a", 1000))), 0, "vuelta {i}");
    }
    assert_eq!(xp(&c), 5);
}

#[test]
fn a_retried_post_changes_nothing() {
    let mut c = db();
    post(&mut c, expense("a", 18_000)).unwrap();
    assert_eq!(balance_of(&c, "banco"), 482_000);
    // la cola repite el id, aunque el cuerpo traiga otra cosa
    assert_eq!(post(&mut c, expense("a", 99_000)), Ok((200, 0, vec![])));
    assert_eq!(balance_of(&c, "banco"), 482_000);
    assert_eq!(xp(&c), 5);
}

// ---------- editar ----------

#[test]
fn an_edit_replaces_the_entry_and_never_pays_the_day() {
    let mut c = db();
    post(&mut c, expense("a", 18_000)).unwrap();
    c.execute("DELETE FROM xp_log", []).unwrap();
    let edited = Entry {
        amount_minor: 20_000,
        category_id: None,
        ..expense("a", 0)
    };
    for _ in 0..2 {
        assert_eq!(put(&mut c, edited.clone()), Ok((200, 0, vec![])));
        assert_eq!(balance_of(&c, "banco"), 480_000);
    }
    let (concept, category, created): (String, Option<String>, String) = c
        .query_row(SELECT_ENTRY, ["a"], |r| {
            Ok((
                r.get("concept")?,
                r.get("category_id")?,
                r.get("created_at")?,
            ))
        })
        .unwrap();
    assert_eq!((concept.as_str(), category), ("Almuerzo", None));
    assert!(!created.is_empty());
}

#[test]
fn editing_a_deleted_entry_does_not_bring_it_back() {
    let mut c = db();
    post(&mut c, expense("a", 1)).unwrap();
    delete_entry(&c, "a");
    assert_eq!(put(&mut c, expense("a", 2)), Err(404));
    assert_eq!(count(&c, "SELECT COUNT(*) FROM ledger_entries"), 0);
}

#[test]
fn a_contribution_can_become_an_expense() {
    // v1 `test_a_contribution_can_be_corrected_into_a_plain_expense`
    let mut c = db();
    relic(&c, "meta", 500_000);
    post(&mut c, aporte("a", 100_000, "meta")).unwrap();
    assert_eq!(saved_in(&c, "meta"), 100_000);
    put(&mut c, expense("a", 100_000)).unwrap();
    assert_eq!(saved_in(&c, "meta"), 0);
    assert_eq!(balance_of(&c, "ahorro"), 0);
    assert_eq!(balance_of(&c, "banco"), 400_000);
}

// ---------- rechazos ----------

#[test]
fn what_does_not_exist_is_404_and_what_does_not_fit_is_422() {
    let mut c = db();
    relic(&c, "meta", 100_000);
    let mut bad = |e: Entry| post(&mut c, e).unwrap_err();
    let nowhere = || text("no-existe");
    let e = |id| expense(id, 1000);
    assert_eq!(
        bad(Entry {
            account_id: "no-existe".into(),
            ..e("1")
        }),
        404
    );
    assert_eq!(
        bad(Entry {
            category_id: nowhere(),
            ..e("2")
        }),
        404
    );
    assert_eq!(bad(aporte("3", 1, "no-existe")), 404);
    assert_eq!(
        bad(Entry {
            counter_account_id: nowhere(),
            ..aporte("4", 1, "meta")
        }),
        404
    );
    // partida de ingreso en un gasto, gasto con reliquia y traspaso sin tocar su arca
    assert_eq!(
        bad(Entry {
            category_id: text(PAY),
            ..e("5")
        }),
        422
    );
    assert_eq!(
        bad(Entry {
            goal_id: text("meta"),
            ..e("6")
        }),
        422
    );
    assert_eq!(
        bad(Entry {
            counter_account_id: text(CASH),
            ..aporte("7", 1, "meta")
        }),
        422
    );
    assert_eq!(count(&c, "SELECT COUNT(*) FROM ledger_entries"), 0);
    assert_eq!(xp(&c), 0);
}

#[test]
fn an_archived_arca_still_takes_a_queued_entry() {
    let mut c = db();
    c.execute(
        UPDATE_ACCOUNT,
        params![
            "banco",
            Value::Null,
            Value::Null,
            Value::Null,
            Value::Null,
            1
        ],
    )
    .unwrap();
    assert_eq!(post(&mut c, expense("a", 1)).unwrap().0, 201);
}

#[test]
fn the_table_rejects_a_half_transfer() {
    // red de seguridad para la migración de la fase 4, que no pasa por el dominio
    let c = db();
    let insert = |kind: &str, counter: Option<&str>, category: Option<&str>, amount: i64| {
        c.execute(
            INSERT_ENTRY,
            params![
                Uuid::now_v7().to_string(),
                kind,
                "banco",
                counter,
                category,
                None::<String>,
                amount,
                TODAY,
                "x",
                "t"
            ],
        )
    };
    assert!(insert("transfer", None, None, 1).is_err());
    assert!(insert("transfer", Some("banco"), None, 1).is_err());
    assert!(insert("transfer", Some("ahorro"), Some(FOOD), 1).is_err());
    assert!(insert("expense", Some("ahorro"), None, 1).is_err());
    assert!(insert("expense", None, None, 0).is_err());
    assert!(insert("transfer", Some("ahorro"), None, 1).is_ok());
}

// ---------- reliquias ----------

#[test]
fn a_contribution_that_reaches_the_target_seals_once() {
    // v1 `test_relic_pays_a_flat_fifty…` y `test_relic_seals_once_and_cannot_be_recharged`
    let mut c = db();
    relic(&c, "meta", 100_000);
    assert_eq!(paid_xp(post(&mut c, aporte("a", 99_999, "meta"))), 5);
    assert_eq!(count(&c, SEALED_RELICS), 0);
    assert_eq!(
        post(&mut c, aporte("b", 1, "meta")),
        Ok((201, 50, vec!["first_relic"]))
    );
    assert_eq!(count(&c, SEALED_RELICS), 1);
    // más aportes no pagan, ni sacar el dinero la reabre
    assert_eq!(
        post(&mut c, aporte("c", 500_000, "meta")),
        Ok((201, 0, vec![]))
    );
    delete_entry(&c, "a");
    delete_entry(&c, "c");
    assert_eq!(count(&c, SEALED_RELICS), 1);
    assert_eq!(xp(&c), 55);
}

#[test]
fn the_first_entry_of_the_day_can_pay_both() {
    let mut c = db();
    relic(&c, "meta", 1000);
    assert_eq!(
        post(&mut c, aporte("a", 1000, "meta")),
        Ok((201, 55, vec!["first_entry", "first_relic"]))
    );
}

#[test]
fn an_edit_that_seals_says_so() {
    // la v1 pagaba sin decirlo (fila 87)
    let mut c = db();
    relic(&c, "meta", 100_000);
    post(&mut c, aporte("a", 60_000, "meta")).unwrap();
    // 60 000 -> 90 000: su versión vieja no se suma a la nueva
    assert_eq!(
        put(&mut c, aporte("a", 90_000, "meta")),
        Ok((200, 0, vec![]))
    );
    assert_eq!(count(&c, SEALED_RELICS), 0);
    assert_eq!(
        put(&mut c, aporte("a", 100_000, "meta")),
        Ok((200, 50, vec!["first_relic"]))
    );
}

#[test]
fn a_withdrawal_never_seals_and_counts_against() {
    let mut c = db();
    relic(&c, "meta", 100_000);
    post(&mut c, aporte("a", 80_000, "meta")).unwrap();
    let out = Entry {
        account_id: "ahorro".into(),
        counter_account_id: text("banco"),
        ..aporte("b", 50_000, "meta")
    };
    assert_eq!(paid_xp(post(&mut c, out)), 0);
    assert_eq!(saved_in(&c, "meta"), 30_000);
    assert_eq!(count(&c, SEALED_RELICS), 0);
}

#[test]
fn a_relic_sealed_elsewhere_is_not_paid_by_a_later_entry() {
    // así llegarán las de la v1 en la fase 4 aunque les falte `mark_id`
    let mut c = db();
    relic(&c, "vieja", 1000);
    c.execute(
        "UPDATE ledger_goals SET achieved_at = '2025-01-01T00:00:00Z'",
        [],
    )
    .unwrap();
    assert_eq!(paid_xp(post(&mut c, aporte("a", 5000, "vieja"))), 5);
}

#[test]
fn a_sealed_relic_cannot_be_farmed() {
    // la v1 la borraba tras quitar el aporte, y crearla otra vez pagaba de nuevo (fila 86)
    let mut c = db();
    relic(&c, "meta", 1000);
    post(&mut c, aporte("a", 1000, "meta")).unwrap();
    delete_entry(&c, "a");
    let gone = |c: &Connection, id: &str| {
        remove(c, "ledger_goals", id, ARCHIVE_USED_GOAL, DELETE_UNUSED_GOAL)
    };
    assert_eq!(gone(&c, "meta"), Some(true));
    assert_eq!(gone(&c, "meta"), Some(true), "repetirlo no la borra");
    assert_eq!(count(&c, SEALED_RELICS), 1);
    // con aportes y sin sellar se archiva; sin nada, se borra
    relic(&c, "a-medias", 1000);
    post(&mut c, aporte("b", 1, "a-medias")).unwrap();
    assert_eq!(gone(&c, "a-medias"), Some(true));
    relic(&c, "error", 1000);
    assert_eq!(gone(&c, "error"), None);
}

// ---------- dos dispositivos ----------

#[test]
fn two_devices_converge_whatever_the_order() {
    let ops = |c: &mut Connection, order: &[usize]| {
        for i in order {
            match i {
                0 => drop(post(c, expense("a", 1000))),
                1 => drop(post(c, expense("b", 2000))),
                2 => drop(post(c, aporte("c", 3000, "meta"))),
                _ => drop(post(c, expense("a", 1000))),
            }
        }
        (
            balance_of(c, "banco"),
            balance_of(c, "ahorro"),
            saved_in(c, "meta"),
            xp(c),
        )
    };
    let run = |order: &[usize]| {
        let mut c = db();
        relic(&c, "meta", 3000);
        ops(&mut c, order)
    };
    let expected = (494_000, 3000, 3000, 55);
    for order in [[0, 1, 2, 3], [2, 1, 3, 0], [1, 3, 0, 2], [3, 0, 2, 1]] {
        assert_eq!(run(&order), expected, "{order:?}");
    }
}

#[test]
fn crossed_writes_of_the_same_day_pay_once() {
    // las dos leyeron «día sin pagar» antes de que ninguna escribiera: decide el SQL
    let c = db();
    let grant = |id: &str| {
        c.prepare(GRANT_DAY)
            .unwrap()
            .query_map(params![id, TODAY, LEDGER_DAY_XP, "t"], |r| {
                r.get::<_, i64>(0)
            })
            .unwrap()
            .count()
    };
    assert_eq!((grant("x1"), grant("x2")), (1, 0));
}

// ---------- los SUM contra el dominio ----------

#[test]
fn sql_sums_match_the_domain() {
    let c = db();
    relic(&c, "g1", 1_000_000);
    relic(&c, "g2", 1_000_000);
    let accounts = [CASH, "banco", "ahorro"];
    // generador lineal congruente: al azar, pero siempre los mismos
    let mut seed = 20_261_222_u64;
    let mut next = |n: u64| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        (seed >> 33) % n
    };
    let mut entries = Vec::new();
    for i in 0..400 {
        let from = accounts[next(3) as usize];
        let kind = [EntryKind::Expense, EntryKind::Income, EntryKind::Transfer][next(3) as usize];
        let (to, goal) = if kind == EntryKind::Transfer {
            let to = accounts
                .into_iter()
                .filter(|a| *a != from)
                .nth(next(2) as usize);
            let touches = from == "ahorro" || to == Some("ahorro");
            (
                to,
                [None, Some("g1"), Some("g2")][next(3) as usize].filter(|_| touches),
            )
        } else {
            (None, None)
        };
        let amount = 1 + next(500_000) as i64;
        c.execute(
            INSERT_ENTRY,
            params![
                format!("e{i}"),
                kind.as_str(),
                from,
                to,
                None::<String>,
                goal,
                amount,
                TODAY,
                "x",
                "t"
            ],
        )
        .unwrap();
        entries.push(Movement {
            kind,
            account_id: from,
            counter_account_id: to,
            goal_id: goal,
            amount_minor: amount,
        });
    }
    for (id, opening) in [(CASH, 0), ("banco", 500_000), ("ahorro", 0)] {
        assert_eq!(balance_of(&c, id), balance(id, opening, &entries), "{id}");
    }
    for g in ["g1", "g2"] {
        let expected = relic_saved(g, "ahorro", &entries);
        assert_ne!(expected, 0);
        assert_eq!(saved_in(&c, g), expected, "{g}");
    }
}

// ---------- cierre ----------

fn entry_row(r: &Row) -> rusqlite::Result<EntryRow> {
    Ok(EntryRow {
        id: r.get(0)?,
        kind: r.get(1)?,
        account_id: r.get(2)?,
        counter_account_id: r.get(3)?,
        category_id: r.get(4)?,
        goal_id: r.get(5)?,
        amount_minor: r.get(6)?,
        local_date: r.get(7)?,
        concept: r.get(8)?,
        created_at: r.get(9)?,
    })
}

fn category_row(r: &Row) -> rusqlite::Result<CategoryRow> {
    Ok(CategoryRow {
        id: r.get(0)?,
        name: r.get(1)?,
        kind: r.get(2)?,
        color: r.get(3)?,
        archived: r.get(4)?,
        created_at: r.get(5)?,
    })
}

fn rows<T>(
    c: &Connection,
    sql: &str,
    p: &[&dyn rusqlite::ToSql],
    f: fn(&Row) -> rusqlite::Result<T>,
) -> Vec<T> {
    c.prepare(sql)
        .unwrap()
        .query_map(p, f)
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

fn budget_db_rows(c: &Connection, m: Month) -> Vec<BudgetDbRow> {
    rows(c, BUDGETS, params![m.to_string()], |r| {
        Ok(BudgetDbRow {
            category_id: r.get(0)?,
            month: r.get(1)?,
            amount_minor: r.get(2)?,
        })
    })
}

/// `save_review` sin HTTP. Devuelve el XP pagado y los logros, o el código del rechazo.
fn close(
    c: &mut Connection,
    id: &str,
    raw: &str,
    text: &str,
    today: &str,
) -> Result<(i64, Vec<&'static str>), u16> {
    let m = month(raw).map_err(status)?;
    let key = m.to_string();
    let entries = rows(
        c,
        MONTH_ENTRIES,
        params![m.first().to_string(), m.last().to_string()],
        entry_row,
    );
    let categories = rows(c, CATEGORIES, &[], category_row);
    let budgets = budget_db_rows(c, m);
    let sum = summarize(&entries, &categories, &budgets, m, d(today)).unwrap();
    let closing = !c.prepare(REVIEW).unwrap().exists([&key]).unwrap();
    let earned = if closing {
        can_close(m, sum.entry_count, d(today)).map_err(|_| 422u16)?;
        let others = c
            .query_row(OTHER_REVIEWS, [&key], |r| {
                Ok(OtherReviews {
                    closed: r.get("closed")?,
                    clean: r.get("clean")?,
                })
            })
            .unwrap();
        plan_close(xp(c), &others, sum.unclassified_count, &unlocked(c))
    } else {
        vec![]
    };
    let user: String = c.query_row(USER, [], |r| r.get(0)).unwrap();
    let xp_id = Uuid::now_v7().to_string();
    let now = Uuid::now_v7().to_string();
    let t = c.transaction().unwrap();
    t.execute(
        UPSERT_REVIEW,
        params![
            id,
            key,
            None::<String>,
            text,
            None::<String>,
            3,
            sum.budget_total_minor,
            sum.expense_minor,
            sum.unclassified_count as i64,
            now
        ],
    )
    .unwrap();
    let paid = t
        .prepare(GRANT_REVIEW)
        .unwrap()
        .query_map(params![xp_id, MONTH_CLOSE_XP, key, now], |r| {
            r.get::<_, i64>(0)
        })
        .unwrap()
        .map(Result::unwrap)
        .sum();
    t.execute(
        PAY_USER,
        params![serde_json::json!([xp_id]).to_string(), user],
    )
    .unwrap();
    t.commit().unwrap();
    unlock(c, &earned);
    Ok((paid, earned))
}

fn insert_expense(c: &Connection, id: &str, day: &str, category: Option<&str>, amount: i64) {
    c.execute(
        INSERT_ENTRY,
        params![
            id,
            "expense",
            "banco",
            None::<String>,
            category,
            None::<String>,
            amount,
            day,
            "x",
            "t"
        ],
    )
    .unwrap();
}

fn set_budget(c: &Connection, month: &str, category: &str, amount: i64) {
    let items = serde_json::json!([{ "category_id": category, "amount_minor": amount }]);
    c.execute(UPSERT_BUDGETS, params![items.to_string(), month])
        .unwrap();
}

#[test]
fn closing_pays_once_and_freezes_the_figures() {
    // v1 `test_closing_a_month_pays_once_and_freezes_its_figures`
    let mut c = db();
    set_budget(&c, "2026-06", FOOD, 200_000);
    insert_expense(&c, "a", "2026-06-10", Some(FOOD), 50_000);
    insert_expense(&c, "b", "2026-06-30", None, 1_000);
    insert_expense(&c, "fuera", "2026-07-01", None, 7_000);
    assert_eq!(
        close(&mut c, "r1", "2026-06", "El ocio", TODAY),
        Ok((30, vec![]))
    );
    // otro gasto llega tarde, el cerco cambia y otro dispositivo edita con otro id
    insert_expense(&c, "tarde", "2026-06-11", Some(FOOD), 9_000);
    set_budget(&c, "2026-06", FOOD, 1);
    assert_eq!(
        close(&mut c, "r2", "2026-06", "Otra cosa", TODAY),
        Ok((0, vec![]))
    );
    assert_eq!(xp(&c), 30);
    let row: (String, String, i64, i64, i64) = c
        .query_row(REVIEW, ["2026-06"], |r| {
            Ok((
                r.get("id")?,
                r.get("what_leaked")?,
                r.get("budget_total_minor")?,
                r.get("spent_minor")?,
                r.get("unclassified_count")?,
            ))
        })
        .unwrap();
    assert_eq!(row, ("r1".into(), "Otra cosa".into(), 200_000, 51_000, 1));
}

#[test]
fn editing_a_close_without_its_mark_does_not_pay() {
    // así llegarán los de la v1 en la fase 4 si les falta `mark_id`
    let mut c = db();
    insert_expense(&c, "a", "2026-06-10", None, 1);
    close(&mut c, "r", "2026-06", "", TODAY).unwrap();
    c.execute("DELETE FROM xp_log", []).unwrap();
    assert_eq!(close(&mut c, "r", "2026-06", "y", TODAY), Ok((0, vec![])));
}

#[test]
fn a_month_that_cannot_close_writes_nothing() {
    let mut c = db();
    insert_expense(&c, "a", "2026-12-01", None, 1);
    // en curso, vacío, futuro y mal escrito
    for bad in ["2026-12", "2026-11", "2099-01", "2026-6"] {
        assert_eq!(close(&mut c, "r", bad, "", TODAY), Err(422), "{bad}");
    }
    assert_eq!(count(&c, "SELECT COUNT(*) FROM ledger_month_reviews"), 0);
    assert_eq!(xp(&c), 0);
    // el último día ya vale
    assert_eq!(
        close(&mut c, "r", "2026-12", "", "2026-12-31").unwrap().0,
        30
    );
}

#[test]
fn closing_unlocks_by_count_and_by_a_clean_month() {
    let mut c = db();
    insert_expense(&c, "a", "2026-08-01", None, 1);
    insert_expense(&c, "b", "2026-09-01", Some(FUN), 1);
    insert_expense(&c, "c", "2026-10-01", None, 1);
    assert_eq!(close(&mut c, "r8", "2026-08", "", TODAY), Ok((30, vec![])));
    assert_eq!(
        close(&mut c, "r9", "2026-09", "", TODAY),
        Ok((30, vec!["full_ledger"]))
    );
    assert_eq!(
        close(&mut c, "r10", "2026-10", "", TODAY),
        Ok((30, vec!["closed_books"]))
    );
}

// ---------- arcas, partidas y cercos ----------

#[test]
fn an_arca_with_history_or_relics_is_archived() {
    // v1 `test_retiring_an_arca_archives_it_if_used_and_deletes_it_if_not`
    let mut c = db();
    let gone = |c: &Connection, id: &str| {
        remove(
            c,
            "ledger_accounts",
            id,
            ARCHIVE_USED_ACCOUNT,
            DELETE_UNUSED_ACCOUNT,
        )
    };
    assert_eq!(gone(&c, CASH), None);
    // solo recibe un traspaso, sin asientos propios
    post(
        &mut c,
        Entry {
            goal_id: None,
            ..aporte("a", 1, "")
        },
    )
    .unwrap();
    assert_eq!(gone(&c, "ahorro"), Some(true));
    assert_eq!(gone(&c, "banco"), Some(true));
    // sin asientos pero con una reliquia: la v1 la dejaba huérfana (fila 85)
    c.execute(
        INSERT_ACCOUNT,
        params!["hucha", "Hucha", "savings", 0, "#9b7fc4", "t"],
    )
    .unwrap();
    c.execute(
        INSERT_GOAL,
        params!["g", "g", 1, "hucha", None::<String>, "t"],
    )
    .unwrap();
    assert_eq!(gone(&c, "hucha"), Some(true));
}

#[test]
fn a_deleted_category_takes_its_budgets_with_it() {
    let c = db();
    let gone = |c: &Connection, id: &str| {
        remove(
            c,
            "ledger_categories",
            id,
            ARCHIVE_USED_CATEGORY,
            DELETE_UNUSED_CATEGORY,
        )
    };
    set_budget(&c, "2026-08", FUN, 300_000);
    set_budget(&c, "2026-08", FOOD, 1);
    assert_eq!(gone(&c, FUN), None);
    assert_eq!(count(&c, "SELECT COUNT(*) FROM ledger_budgets"), 1);
    // con asientos se archiva, y el asiento la conserva
    insert_expense(&c, "a", TODAY, Some(FOOD), 1);
    assert_eq!(gone(&c, FOOD), Some(true));
    assert_eq!(
        count(
            &c,
            "SELECT COUNT(*) FROM ledger_entries WHERE category_id IS NOT NULL"
        ),
        1
    );
}

#[test]
fn a_patch_only_touches_what_it_brings() {
    let c = db();
    let nul = Value::Null;
    c.execute(
        UPDATE_ACCOUNT,
        params!["banco", "Nequi", nul, nul, nul, nul],
    )
    .unwrap();
    let got: (String, String, i64, String, i64) = c
        .query_row(SELECT_ACCOUNT, ["banco"], |r| {
            Ok((r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?))
        })
        .unwrap();
    assert_eq!(
        got,
        ("Nequi".into(), "bank".into(), 500_000, "#9b7fc4".into(), 0)
    );
    c.execute(UPDATE_CATEGORY, params![FUN, nul, nul, nul, 1])
        .unwrap();
    c.execute(
        UPDATE_CATEGORY,
        params![FUN, "Salidas", category_key("Salidas"), nul, nul],
    )
    .unwrap();
    let got: (String, String, i64) = c
        .query_row(
            "SELECT name, name_key, archived FROM ledger_categories WHERE id = ?1",
            [FUN],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!(got, ("Salidas".into(), "salidas".into(), 1));
}

#[test]
fn a_category_name_is_unique_within_its_kind() {
    let c = db();
    let add = |id: &str, name: &str, kind: &str| {
        c.execute(
            INSERT_CATEGORY,
            params![id, name, category_key(name), kind, "#9b7fc4", "t"],
        )
        .unwrap()
    };
    // `lower()` de SQLite no habría visto que son la misma
    assert_eq!(add("x", "ALIMENTACIÓN", "expense"), 0);
    assert_eq!(add("x", "Alimentación", "income"), 1);
    let other = |id: &str, name: &str| {
        c.prepare(OTHER_SAME_NAME)
            .unwrap()
            .exists(params![id, category_key(name)])
            .unwrap()
    };
    assert!(other(FUN, "hogar"));
    assert!(!other(FUN, "OCIO"), "cambiarle las mayúsculas a la propia");
    assert!(!other(FUN, "Ingreso"), "es de otro tipo");
}

#[test]
fn budgets_carry_forward_and_never_rewrite_the_past() {
    // v1 `test_setting_a_budget_twice…`, `…_carries_forward` y `…_cuts_the_inheritance…`
    let c = db();
    set_budget(&c, "2026-08", FOOD, 100_000);
    set_budget(&c, "2026-08", FOOD, 500_000);
    set_budget(&c, "2026-11", FOOD, 200_000);
    set_budget(&c, "2027-01", FOOD, 0);
    let at = |raw: &str| {
        let m = Month::parse(raw).unwrap();
        budgets_out(&budget_db_rows(&c, m), m)
            .unwrap()
            .into_iter()
            .map(|b| (b.amount_minor, b.source_month))
            .collect::<Vec<_>>()
    };
    assert_eq!(at("2026-07"), []);
    assert_eq!(at("2026-10"), [(500_000, "2026-08".to_owned())]);
    assert_eq!(at("2026-12"), [(200_000, "2026-11".to_owned())]);
    assert_eq!(at("2027-02"), []);
    assert_eq!(count(&c, "SELECT COUNT(*) FROM ledger_budgets"), 3);
}

#[test]
fn only_an_existing_expense_category_takes_a_budget() {
    let c = db();
    let bad = |ids: &[&str]| -> Vec<Option<String>> {
        let items: Vec<_> = ids
            .iter()
            .map(|id| serde_json::json!({ "category_id": id, "amount_minor": 1 }))
            .collect();
        rows(
            &c,
            BAD_BUDGETS,
            params![serde_json::Value::Array(items).to_string()],
            |r| r.get(0),
        )
    };
    assert!(bad(&[FOOD, FUN]).is_empty());
    assert_eq!(bad(&[FOOD, PAY]), [text("income")]);
    assert_eq!(bad(&["no-existe"]), [None]);
}

// ---------- lecturas ----------

fn trend(c: &Connection, today: &str) -> Vec<(String, Option<String>, i64)> {
    rows(c, TREND, params![trend_start(d(today)).to_string()], |r| {
        Ok((
            r.get("month")?,
            r.get("category_id")?,
            r.get("total_minor")?,
        ))
    })
}

/// El resumen de `GET /ledger/months/{month}` como JSON, con cuántos asientos trae.
fn month_json(c: &Connection, raw: &str) -> (usize, serde_json::Value) {
    let m = Month::parse(raw).unwrap();
    let entries = rows(
        c,
        MONTH_ENTRIES,
        params![m.first().to_string(), m.last().to_string()],
        entry_row,
    );
    let categories = rows(c, CATEGORIES, &[], category_row);
    let budgets = budget_db_rows(c, m);
    let sum = summarize(&entries, &categories, &budgets, m, d(TODAY)).unwrap();
    let out = serde_json::to_value(SummaryOut::from(&sum)).unwrap();
    (entries.len(), out)
}

fn insert_transfer(c: &Connection, id: &str, day: &str, amount: i64) {
    c.execute(
        INSERT_ENTRY,
        params![
            id,
            "transfer",
            "banco",
            "ahorro",
            None::<String>,
            None::<String>,
            amount,
            day,
            "x",
            "t"
        ],
    )
    .unwrap();
}

#[test]
fn a_month_comes_whole() {
    // la v1 cortaba en 200 sin avisar (fila 80)
    let c = db();
    for i in 0..205 {
        insert_expense(&c, &format!("e{i:03}"), "2026-11-15", Some(FOOD), 10);
    }
    let (n, sum) = month_json(&c, "2026-11");
    assert_eq!((n, &sum["entry_count"]), (205, &205.into()));
    assert_eq!(sum["expense_minor"], 2050);
}

#[test]
fn entries_come_by_day_and_the_last_written_first() {
    let c = db();
    insert_expense(&c, "a", "2026-11-15", None, 1);
    insert_expense(&c, "b", "2026-11-15", None, 1);
    insert_expense(&c, "c", "2026-11-30", None, 1);
    let ids: Vec<String> = rows(
        &c,
        MONTH_ENTRIES,
        params!["2026-11-01", "2026-11-30"],
        |r| r.get(0),
    );
    assert_eq!(ids, ["c", "b", "a"]);
}

#[test]
fn a_transfer_is_not_spending() {
    let c = db();
    insert_expense(&c, "a", "2026-11-15", Some(FOOD), 700);
    insert_transfer(&c, "b", "2026-11-15", 9_000);
    let (n, sum) = month_json(&c, "2026-11");
    assert_eq!(n, 2);
    assert_eq!(sum["expense_minor"], 700);
    assert_eq!(sum["unclassified_count"], 0);
    assert_eq!(trend(&c, TODAY), [("2026-11".to_owned(), text(FOOD), 700)]);
}

#[test]
fn the_trend_covers_six_months_with_the_unclassified_apart() {
    // la v1 omitía el gasto sin partida y la barra no era el mes (fila 89)
    let c = db();
    insert_expense(&c, "fuera", "2026-06-30", Some(FOOD), 1);
    insert_expense(&c, "a", "2026-07-01", Some(FOOD), 10);
    insert_expense(&c, "b", "2026-07-31", Some(FOOD), 20);
    insert_expense(&c, "c", "2026-07-31", None, 5);
    insert_expense(&c, "d", TODAY, Some(FUN), 40);
    let e = Entry {
        kind: EntryKind::Income,
        category_id: text(PAY),
        ..expense("sueldo", 999)
    };
    let mut c = c;
    post(&mut c, e).unwrap();
    assert_eq!(
        trend(&c, TODAY),
        [
            ("2026-07".to_owned(), None, 5),
            ("2026-07".to_owned(), text(FOOD), 30),
            ("2026-12".to_owned(), text(FUN), 40),
        ]
    );
    // cruza el año
    assert_eq!(trend_start(d("2027-02-28")), d("2026-09-01"));
}

#[test]
fn a_retired_arca_still_shows_its_balance() {
    let c = db();
    insert_expense(&c, "a", TODAY, None, 1_000);
    c.execute(ARCHIVE_USED_ACCOUNT, ["banco"]).unwrap();
    let got: Vec<(String, i64, i64)> = rows(&c, ACCOUNTS, &[], |r| {
        Ok((r.get("id")?, r.get("archived")?, r.get("balance_minor")?))
    });
    assert!(got.contains(&("banco".into(), 1, 499_000)));
    assert_eq!(got.len(), 3);
}

#[test]
fn an_empty_month_shows_the_inherited_budgets() {
    let c = db();
    set_budget(&c, "2026-08", FOOD, 500_000);
    let (n, sum) = month_json(&c, "2026-10");
    assert_eq!(n, 0);
    assert_eq!(sum["available_minor"], 500_000);
    assert_eq!(
        sum["by_category"],
        serde_json::json!([{
            "category_id": FOOD, "kind": "expense", "total_minor": 0, "budget_minor": 500_000
        }])
    );
}

#[test]
fn usage_counts_the_entries_of_each_category() {
    let c = db();
    insert_expense(&c, "a", "2020-01-01", Some(FOOD), 1);
    insert_expense(&c, "b", TODAY, Some(FOOD), 1);
    insert_expense(&c, "c", TODAY, None, 1);
    let got: Vec<(String, i64)> = rows(&c, USAGE, &[], |r| {
        Ok((r.get("category_id")?, r.get("entry_count")?))
    });
    assert_eq!(got, [(FOOD.to_owned(), 2)]);
}

// ---------- planes de consulta ----------

#[test]
fn every_statement_goes_by_index() {
    let c = db();
    for (what, sql) in [
        ("REFS", REFS),
        ("SEAL_RELIC", SEAL_RELIC),
        ("GRANT_DAY", GRANT_DAY),
        ("GRANT_RELIC", GRANT_RELIC),
        ("MONTH_ENTRIES", MONTH_ENTRIES),
        ("SELECT_ACCOUNT", SELECT_ACCOUNT),
        ("SELECT_GOAL", SELECT_GOAL),
        ("ARCHIVE_USED_ACCOUNT", ARCHIVE_USED_ACCOUNT),
        ("DELETE_UNUSED_CATEGORY", DELETE_UNUSED_CATEGORY),
        ("DELETE_UNUSED_GOAL", DELETE_UNUSED_GOAL),
        ("LEDGER_DAYS", LEDGER_DAYS),
        ("BUDGETS", BUDGETS),
        ("ACCOUNTS", ACCOUNTS),
        ("GOALS", GOALS),
        ("TREND", TREND),
        ("CLOSE", REVIEW),
    ] {
        let mut st = c.prepare(&format!("EXPLAIN QUERY PLAN {sql}")).unwrap();
        let args = vec![Value::Null; st.parameter_count()];
        let plan: Vec<String> = st
            .query_map(rusqlite::params_from_iter(args), |r| r.get(3))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        println!("{what}: {plan:#?}");
        // las tablas que crecen; arcas, partidas y reliquias son unas pocas filas
        for step in plan.iter().filter(|p| p.starts_with("SCAN")) {
            for table in [
                "SCAN e",
                "SCAN ledger_entries",
                "SCAN xp_log",
                "SCAN b",
                "SCAN x",
            ] {
                assert!(!step.starts_with(table), "{what}: {step}");
            }
        }
    }
}
