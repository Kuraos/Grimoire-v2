import { useMemo, useState } from "react";
import {
  IconAdjustments, IconAlertTriangle, IconArrowsExchange, IconCheck, IconChevronLeft, IconChevronRight, IconLock,
  IconPencil, IconPlus, IconSearch, IconTag, IconTrash, IconWallet,
} from "@tabler/icons-react";
import {
  NO_CATEGORY, canClose, dailySpend, filterEntries, isUnclassified, ledgerActions, ledgerRequests, monthLabel, planEntry,
  shiftMonth, trendRows, useLedger, useLedgerDirect, useLedgerMonth, type EntryDraft, type EntryFilter,
} from "../api/ledger";
import { useToday } from "../api/home";
import { CategoryTrend } from "../components/charts/CategoryTrend";
import { SpendDaily } from "../components/charts/SpendDaily";
import { SpendDonut } from "../components/charts/SpendDonut";
import { BudgetRail } from "../components/ui/BudgetRail";
import { Card } from "../components/ui/Card";
import { Figure } from "../components/ui/Figure";
import { Modal, Field } from "../components/ui/Modal";
import { RelicRail } from "../components/ui/RelicRail";
import { SectionBand } from "../components/ui/SectionBand";
import { UndoCountdown } from "../components/ui/UndoCountdown";
import { PageHeader } from "../components/layout/PageHeader";
import { confirm } from "../confirm";
import { useIsDesktop } from "../hooks/useMediaQuery";
import { entrySign, formatMoney, toRoman } from "../utils";
import { AccountModal, BudgetModal, CategoriesModal, CloseMonthModal, ContributeModal, GoalModal } from "./ErarioModals";
import type {
  Account, CategoryTotal, EntryKind, LedgerCategory, LedgerEntry, LedgerOverview, LedgerSummary, SavingsGoal,
} from "../types";

/*
 * El Erario de la v1 (`pages/Erario.tsx`), fase-5-erario.md, 5.8.5 y 5.8.6. Los diálogos, salvo el del
 * asiento, están en `ErarioModals.tsx`.
 *
 * El libro es el del servidor con la cola encima; las cifras, las del servidor, y dicen cuántos
 * asientos les faltan (decisión 7).
 *
 * Teléfono: una columna y el libro en filas apiladas, recortado para que lo de abajo quede a mano. En `lg:`, la rejilla y la tabla de la v1.
 */

const FILTERS: { key: EntryFilter; label: string }[] = [
  { key: "all", label: "Todo" },
  { key: "expense", label: "Gastos" },
  { key: "income", label: "Ingresos" },
  { key: "transfer", label: "Traspasos" },
  { key: "unclassified", label: "Sin partida" },
];

const byId = <T extends { id: string }>(rows: T[] | undefined) => new Map((rows ?? []).map((r) => [r.id, r]));

/** El diálogo abierto, si no es el del asiento. */
type Dialog =
  | { kind: "budgets" | "catalog" | "goal" | "close" }
  | { kind: "account"; account: Account | null }
  | { kind: "contribute"; goal: SavingsGoal };

export default function Erario() {
  const today = useToday();
  const thisMonth = today.slice(0, 7);
  // `null` es el mes en curso: a medianoche del último día cambia solo
  const [picked, setPicked] = useState<string | null>(null);
  const month = picked ?? thisMonth;
  const { data: ledger, unsynced: unsyncedTotal } = useLedger();
  const { query, data, entries, review, unsynced } = useLedgerMonth(month);
  const [filter, setFilter] = useState<EntryFilter>("all");
  const [search, setSearch] = useState("");
  const [editing, setEditing] = useState<LedgerEntry | "new" | null>(null);
  const [dialog, setDialog] = useState<Dialog | null>(null);
  const close = () => setDialog(null);
  const daily = useMemo(() => dailySpend(entries), [entries]);
  const trend = useMemo(() => trendRows(ledger?.trend ?? [], ledger?.categories ?? []), [ledger]);
  const openBudgets = ledger && data ? () => setDialog({ kind: "budgets" }) : undefined;

  const go = (delta: number) => {
    const next = shiftMonth(month, delta);
    setPicked(next === thisMonth ? null : next);
  };

  const offline = !data && query.fetchStatus === "paused";
  const count = `${entries.length} asiento${entries.length === 1 ? "" : "s"} este mes`;

  return (
    <div className="grid grid-cols-1 gap-3 lg:grid-cols-3">
      {/* La línea de contexto cuenta asientos, no dinero: el dinero no es oro ni
          mérito, y un titular con el saldo convertiría la cabecera en marcador. */}
      <PageHeader title="Erario" className="lg:col-span-3" context={data ? count : undefined}>
        <div className="flex items-center gap-2">
          <button className="btn min-h-11 min-w-11 lg:min-h-0 lg:min-w-0" onClick={() => go(-1)} aria-label="Mes anterior" title="Mes anterior">
            <IconChevronLeft size={14} />
          </button>
          <span className="gr-rubrica min-w-[140px] text-center text-[var(--text-primary)] lg:min-w-[168px]">
            {monthLabel(month)}
          </span>
          <button className="btn min-h-11 min-w-11 lg:min-h-0 lg:min-w-0" onClick={() => go(1)} aria-label="Mes siguiente" title="Mes siguiente">
            <IconChevronRight size={14} />
          </button>
        </div>
        <button className="btn btn-primary min-h-11 lg:min-h-0" disabled={!ledger} onClick={() => setEditing("new")}>
          <IconPlus size={13} /> Nuevo asiento
        </button>
      </PageHeader>

      <div className="lg:col-span-3">
        <Card rank="rubric" title={monthLabel(month)}>
          {data ? (
            <MonthRubric
              summary={data.summary}
              empty={entries.length === 0}
              current={month === thisMonth}
              categories={ledger?.categories ?? []}
              onNew={ledger ? () => setEditing("new") : undefined}
              onBudgets={openBudgets}
            />
          ) : offline ? (
            <p className="font-prose text-[var(--text-body)]">
              Sin conexión, y este mes no está guardado en el dispositivo.
            </p>
          ) : query.isError ? (
            /* Un libro que no se pudo leer no es un libro vacío (v1). */
            <div>
              <p className="font-prose text-[var(--danger)]">No se pudo leer el erario.</p>
              <button className="btn mt-3 min-h-11 lg:min-h-0" onClick={() => query.refetch()}>Reintentar</button>
            </div>
          ) : (
            <p className="text-xs text-[var(--text-muted)]">Cargando…</p>
          )}
          <RubricNotices
            unsynced={unsynced}
            unclassified={entries.filter(isUnclassified).length}
            onUnclassified={() => setFilter("unclassified")}
            closed={review !== null}
            onReview={data && (review || canClose(month, entries.length, today)) ? () => setDialog({ kind: "close" }) : undefined}
          />
        </Card>
      </div>

      <div className="lg:col-span-2">
        <Ledger
          entries={filterEntries(entries, filter, search)}
          ledger={ledger}
          status={entries.length > 0 || data ? "ready" : offline ? "offline" : query.isError ? "failed" : "loading"}
          filtered={filter !== "all" || search.trim() !== ""}
          filter={filter} onFilter={setFilter}
          search={search} onSearch={setSearch}
          onEdit={setEditing}
        />
      </div>

      {ledger && (
        <div className="space-y-3">
          <Accounts
            accounts={ledger.accounts}
            unsynced={unsyncedTotal}
            onNew={() => setDialog({ kind: "account", account: null })}
            onEdit={(account) => setDialog({ kind: "account", account })}
          />
          <Card
            named
            title="Partidas"
            right={
              <div className="flex gap-1.5">
                {/* El catálogo, no el mes: esta card lista lo que tuvo movimiento. Sin rótulo a
                    propósito: con dos, el título de la card se parte en dos líneas (v1). Por lo mismo
                    el título ya no dice «del mes», que está en la cabecera. */}
                <button className={`${CARD_BTN} min-w-11 lg:min-w-0`} onClick={() => setDialog({ kind: "catalog" })}
                        title="Crear, renombrar y retirar partidas" aria-label="Gestionar las partidas">
                  <IconTag size={13} />
                </button>
                <button className={CARD_BTN} disabled={!openBudgets} onClick={openBudgets} title="Fijar el cerco mensual de cada partida">
                  <IconAdjustments size={12} /> Asignar
                </button>
              </div>
            }
          >
            {data && data.summary.by_category.length > 0 ? (
              <CategoryTotals rows={data.summary.by_category} categories={ledger.categories} />
            ) : (
              <p className="text-xs text-[var(--text-muted)]">
                {data ? "Nada anotado este mes, y ninguna partida con asignación." : "Sin las cifras de este mes."}
              </p>
            )}
            <Unsynced n={unsynced} />
          </Card>
          <Relics
            goals={ledger.goals.filter((g) => !g.archived)}
            unsynced={unsyncedTotal}
            canCreate={ledger.accounts.some((a) => !a.archived)}
            onNew={() => setDialog({ kind: "goal" })}
            onContribute={(goal) => setDialog({ kind: "contribute", goal })}
          />
        </div>
      )}

      {/* La mirada larga. Va al fondo a propósito: primero el mes, después la tendencia — se decide
          sobre lo que está pasando, no sobre el histórico (v1). */}
      {(daily.length > 0 || trend.series.length > 0) && (
        <div className="grid grid-cols-1 gap-3 lg:col-span-3 lg:grid-cols-2">
          <Card title="Gasto día a día" rank="pozo">
            <SpendDaily data={daily} month={month} />
            <p className="mt-2 text-2xs italic text-[var(--text-faint)]">
              El día más caro del mes va en rojo. No porque gastar esté mal:
              porque merece una mirada.
            </p>
          </Card>
          <Card title="Por partida, mes a mes" rank="pozo">
            <CategoryTrend {...trend} />
            <Unsynced n={unsyncedTotal} />
          </Card>
        </div>
      )}

      {ledger && dialog?.kind === "account" && <AccountModal account={dialog.account} onClose={close} />}
      {ledger && dialog?.kind === "catalog" && <CategoriesModal categories={ledger.categories} onClose={close} />}
      {ledger && dialog?.kind === "goal" && <GoalModal accounts={ledger.accounts.filter((a) => !a.archived)} onClose={close} />}
      {ledger && dialog?.kind === "contribute" && (
        <ContributeModal goal={dialog.goal} accounts={ledger.accounts} today={today} onClose={close} />
      )}
      {ledger && data && dialog?.kind === "budgets" && (
        <BudgetModal
          month={month}
          categories={ledger.categories.filter((c) => !c.archived && c.kind === "expense")}
          budgets={data.budgets}
          onClose={close}
        />
      )}
      {data && dialog?.kind === "close" && (
        <CloseMonthModal month={month} summary={data.summary} categories={ledger?.categories ?? []} review={review} unsynced={unsynced} onClose={close} />
      )}

      {editing && ledger && (
        <EntryModal
          entry={editing === "new" ? null : editing}
          ledger={ledger}
          today={today}
          onClose={() => setEditing(null)}
        />
      )}
    </div>
  );
}

/* ------------------------------------------------------------------ rúbrica */

function MonthRubric({ summary: s, empty, current, categories, onNew, onBudgets }: {
  summary: LedgerSummary;
  empty: boolean;
  current: boolean;
  categories: LedgerCategory[];
  onNew?: () => void;
  onBudgets?: () => void;
}) {
  const spent = useMemo(() => {
    const cats = byId(categories);
    return s.by_category.filter((r) => r.kind === "expense").map((r) => {
      const cat = r.category_id === null ? NO_CATEGORY : cats.get(r.category_id);
      return { key: r.category_id ?? "", name: cat?.name ?? "Partida", color: cat?.color ?? NO_CATEGORY.color, total_minor: r.total_minor };
    });
  }, [s, categories]);

  /* Un mes vacío no se anuncia con cuatro ceros de 34px: leen como una vista rota, no como un mes
     sin empezar. Y un estado vacío que solo describe el vacío es un callejón: lleva la acción. */
  if (empty) {
    return (
      <div>
        <p className="font-prose text-[var(--text-body)]">
          {current ? "Todavía no has asentado nada este mes." : "Este mes quedó sin asentar."}
        </p>
        <div className="mt-3 flex flex-wrap gap-2">
          <button className="btn btn-primary min-h-11 lg:min-h-0" disabled={!onNew} onClick={onNew}>
            <IconPlus size={13} /> Anota el primero
          </button>
          {s.budget_total_minor === 0 && (
            <button className="btn min-h-11 lg:min-h-0" disabled={!onBudgets} onClick={onBudgets}>
              <IconAdjustments size={12} /> Asignar el mes
            </button>
          )}
        </div>
      </div>
    );
  }

  return (
    <div className="flex flex-wrap items-start gap-x-10 gap-y-5">
      <div className="min-w-0 flex-1 basis-[280px]">
        {s.budget_total_minor > 0 ? (
          /* Con asignaciones, la rúbrica responde la pregunta que se hace alguien al abrir esto:
             cuánto queda y para cuántos días. Solo esas dos van en cifra: con las cuatro al mismo
             tamaño, «gastado» ganaba la vista por tener más dígitos (v1). */
          <div>
            <div className="flex flex-wrap gap-x-12 gap-y-4">
              <Figure
                label={s.available_minor < 0 ? "pasado del cerco" : "disponible"}
                value={formatMoney(s.available_minor)}
                tone={s.available_minor < 0 ? "danger" : undefined}
              />
              {s.days_left > 0 && s.available_minor > 0 && (
                <Figure label={`por día · quedan ${s.days_left}`} value={formatMoney(Math.floor(s.available_minor / s.days_left))} muted />
              )}
            </div>
            <div className="mt-3 flex flex-wrap gap-x-5 gap-y-1 text-xs text-[var(--text-muted)]">
              <span>
                Gastado <Money minor={s.budgeted_spent_minor} /> de <Money minor={s.budget_total_minor} /> asignados
              </span>
              {/* El gasto sin cerco no se resta del disponible —comería del presupuesto ajeno— pero
                  tampoco se calla: es por donde se escapa el dinero sin que ninguna barra se entere. */}
              {s.unbudgeted_spent_minor > 0 && (
                <span><Money minor={s.unbudgeted_spent_minor} /> fuera de asignación</span>
              )}
            </div>
          </div>
        ) : (
          <div className="flex flex-wrap gap-x-12 gap-y-4">
            <Figure label="gastado" value={formatMoney(s.expense_minor)} />
            <Figure label="ingresado" value={formatMoney(s.income_minor)} muted />
            <Figure
              label={s.net_minor < 0 ? "en rojo" : "diferencia"}
              value={formatMoney(s.net_minor)}
              tone={s.net_minor < 0 ? "danger" : undefined}
            />
            <Figure
              label={s.days_with_entries > 0 ? `asientos en ${s.days_with_entries} ${s.days_with_entries === 1 ? "día" : "días"}` : "asientos"}
              value={String(s.entry_count)}
              muted
            />
          </div>
        )}
      </div>
      <SpendDonut rows={spent} total={s.expense_minor} />
    </div>
  );
}

const Money = ({ minor }: { minor: number }) => (
  <span className="tabular text-[var(--text-body)]">{formatMoney(minor)}</span>
);

function RubricNotices({ unsynced, unclassified, onUnclassified, closed, onReview }: {
  unsynced: number;
  unclassified: number;
  onUnclassified: () => void;
  closed: boolean;
  /** sin él, el mes todavía no se puede cerrar */
  onReview?: () => void;
}) {
  if (unsynced === 0 && unclassified === 0 && !onReview) return null;
  return (
    <div className="mt-4 flex flex-wrap items-center gap-x-4 gap-y-2 text-xs">
      {unsynced > 0 && (
        <span className="text-[var(--text-muted)]">Cifras sin contar {unsynced} por sincronizar</span>
      )}
      {unclassified > 0 && (
        <button className="flex min-h-11 items-center gap-1.5 text-left text-[var(--gr-amber)] hover:underline lg:min-h-0" onClick={onUnclassified}>
          <IconAlertTriangle size={13} className="shrink-0" />
          {unclassified} sin partida — clasifícalos antes de cerrar el mes
        </button>
      )}
      {/* El cierre es de lo poco dorado del módulo, y con razón: es una meta que el usuario se fijó
          y cumplió, no un saldo que tenía (v1). */}
      {onReview && (
        <button
          className={`ml-auto flex min-h-11 items-center gap-1.5 hover:underline lg:min-h-0 ${closed ? "text-[var(--gr-gilded)]" : "text-[var(--purple-main)]"}`}
          onClick={onReview}
        >
          {closed ? <IconCheck size={13} /> : <IconLock size={13} />}
          {closed ? "Mes cerrado — ver la revisión" : "Cerrar el mes"}
        </button>
      )}
    </div>
  );
}

/* ------------------------------------------------- arcas, partidas, reliquias */

const CARD_BTN = "btn min-h-11 lg:min-h-0";

const Unsynced = ({ n }: { n: number }) =>
  n > 0 ? <p className="mt-2 text-2xs text-[var(--text-muted)]">Sin contar {n} por sincronizar</p> : null;

function Accounts({ accounts, unsynced, onNew, onEdit }: {
  accounts: Account[];
  unsynced: number;
  onNew: () => void;
  onEdit: (a: Account) => void;
}) {
  const direct = useLedgerDirect();
  const active = accounts.filter((a) => !a.archived);
  const retired = accounts.filter((a) => a.archived);
  return (
    <Card named title="Arcas" right={
      <button className={CARD_BTN} onClick={onNew} title="Abrir un arca nueva"><IconPlus size={12} /> Abrir</button>
    }>
      {active.length === 0 && <p className="text-xs text-[var(--text-muted)]">Ninguna arca todavía.</p>}
      {active.map((a) => (
        <button
          key={a.id}
          onClick={() => onEdit(a)}
          title={`Editar «${a.name}»`}
          className="flex min-h-11 w-full items-center justify-between gap-3 border-b border-[var(--gr-edge)] py-1.5 text-left text-sm last:border-none hover:text-[var(--purple-main)]"
        >
          <span className="flex min-w-0 items-center gap-2 text-[var(--text-body)]">
            {/* La billetera dice «arca» antes que el nombre; el color va en su trazo (v1). */}
            <IconWallet size={15} className="shrink-0" style={{ color: a.color }} />
            <span className="min-w-0 break-words">{a.name}</span>
          </span>
          <span className={`tabular shrink-0 font-semibold ${a.balance_minor < 0 ? "text-[var(--danger)]" : "text-[var(--text-primary)]"}`}>
            {formatMoney(a.balance_minor)}
          </span>
        </button>
      ))}
      <Unsynced n={unsynced} />
      {/* Las retiradas, al pie y en tinta tenue: sin esto, archivar era una puerta de un solo sentido (v1). */}
      {retired.length > 0 && (
        <div className="mt-3 border-t border-[var(--gr-edge)] pt-2">
          <p className="mb-1.5 font-label text-2xs text-[var(--text-faint)]">Retiradas</p>
          {retired.map((a) => (
            <div key={a.id} className="flex items-center justify-between gap-3 py-1 text-xs text-[var(--text-faint)]">
              <span className="flex min-w-0 items-center gap-2">
                <IconWallet size={13} className="shrink-0" style={{ color: a.color }} />
                <span className="min-w-0 break-words">{a.name}</span>
              </span>
              <button
                className="min-h-11 shrink-0 text-[var(--purple-main)] hover:underline lg:min-h-0"
                aria-label={`Restaurar «${a.name}»`}
                disabled={direct.pending}
                onClick={() => direct.run(ledgerRequests.updateAccount(a, { archived: false }, "Restaurar"))}
              >
                Restaurar
              </button>
            </div>
          ))}
        </div>
      )}
    </Card>
  );
}

/** Totales por partida: carriles para lo que tiene cerco, filas para lo demás.
 *
 *  En una sola lista ordenada por monto, el ingreso del mes encabeza el bloque y se lee como el
 *  mayor gasto. La separación es estructural y no de color, y las etiquetas solo aparecen cuando hay
 *  más de un bloque (v1). */
function CategoryTotals({ rows, categories }: { rows: CategoryTotal[]; categories: LedgerCategory[] }) {
  const cats = byId(categories);
  const named = rows.map((r) => {
    const c = r.category_id === null ? NO_CATEGORY : cats.get(r.category_id);
    return { ...r, budget: r.budget_minor ?? 0, name: c?.name ?? "Partida", color: c?.color ?? NO_CATEGORY.color };
  });
  const expense = named.filter((r) => r.kind === "expense");
  // Ordenados por lo cerca que están de reventar, no por monto: el que va a pasarse primero es el
  // que hay que ver primero (v1).
  const withBudget = expense.filter((r) => r.budget > 0).sort((a, b) => b.total_minor / b.budget - a.total_minor / a.budget);
  const blocks = [
    { title: "Con asignación", rows: withBudget, rail: true },
    { title: "Sin asignación", rows: expense.filter((r) => r.budget <= 0), rail: false },
    { title: "Entró", rows: named.filter((r) => r.kind === "income"), rail: false },
  ].filter((b) => b.rows.length > 0);

  return (
    <div className="space-y-3">
      {blocks.map((b, i) => (
        <div key={b.title} className={`${b.rail ? "space-y-3" : "space-y-2"} ${i > 0 ? "border-t border-[var(--gr-edge)] pt-3" : ""}`}>
          {blocks.length > 1 && <div className="font-label text-2xs text-[var(--text-muted)]">{b.title}</div>}
          {b.rows.map((r) => b.rail ? (
            <BudgetRail key={r.category_id} name={r.name} color={r.color} spent={r.total_minor} budget={r.budget} />
          ) : (
            <div key={r.category_id ?? "none"} className="flex items-baseline justify-between gap-3 text-xs">
              <span className="flex min-w-0 items-center gap-1.5 text-[var(--text-body)]">
                <span className="inline-block h-2 w-2 shrink-0 rounded-xs" style={{ background: r.color }} />
                {r.name}
              </span>
              <span className="tabular text-[var(--text-primary)]">{formatMoney(r.total_minor)}</span>
            </div>
          ))}
        </div>
      ))}
    </div>
  );
}

function Relics({ goals, unsynced, canCreate, onNew, onContribute }: {
  goals: SavingsGoal[];
  unsynced: number;
  canCreate: boolean;
  onNew: () => void;
  onContribute: (g: SavingsGoal) => void;
}) {
  const direct = useLedgerDirect();
  // no hay «Restaurar» para una reliquia: se dice antes (fila 86)
  const retire = async (g: SavingsGoal) => {
    if (await confirm({
      title: `Retirar «${g.name}»`,
      message: "Deja de salir aquí y no se puede restaurar. Si tiene aportes o ya la obtuviste, se archiva: "
        + "los traspasos se quedan en el libro y lo ganado no se pierde. Si no, se borra.",
      confirmLabel: "Retirar",
      danger: true,
    })) await direct.run(ledgerRequests.retireGoal(g));
  };
  return (
    /* Las reliquias bajan al pozo: son lo único del erario que se aspira a alcanzar. Y se llevan la
       única cadena de la vista, que es orfebrería (v1). */
    <Card rank="pozo">
      <SectionBand sigil="hexagono" label="Reliquias" count={goals.length || undefined} fill="cadena" right={
        <button className={CARD_BTN} disabled={!canCreate} onClick={onNew} title="Nueva meta de ahorro"><IconPlus size={12} /> Nueva</button>
      }>
        {goals.length === 0 ? (
          <p className="text-xs text-[var(--text-muted)]">
            Ninguna meta de ahorro. Una reliquia es lo único del erario que se gana.
          </p>
        ) : (
          <div className="space-y-3">
            {goals.map((g) => <RelicRail key={g.id} goal={g} onContribute={onContribute} onRetire={retire} />)}
          </div>
        )}
        <Unsynced n={unsynced} />
      </SectionBand>
    </Card>
  );
}

/* -------------------------------------------------------------------- libro */

/** Las filas que se ven de entrada en el teléfono: con todas, arcas y reliquias quedaban a diez pantallas. */
const PHONE_ROWS = 15;

const EMPTY_TEXT = {
  loading: "Cargando…",
  offline: "Sin conexión: el libro de este mes no está guardado aquí.",
  failed: "El libro no se pudo leer.",
};

function Ledger({ entries, ledger, status, filtered, filter, onFilter, search, onSearch, onEdit }: {
  entries: LedgerEntry[];
  ledger: LedgerOverview | undefined;
  status: "ready" | keyof typeof EMPTY_TEXT;
  filtered: boolean;
  filter: EntryFilter;
  onFilter: (f: EntryFilter) => void;
  search: string;
  onSearch: (s: string) => void;
  onEdit: (e: LedgerEntry) => void;
}) {
  const desktop = useIsDesktop();
  const [all, setAll] = useState(false);
  // con las archivadas: un asiento viejo conserva el nombre de su arca y de su partida
  const accounts = useMemo(() => byId(ledger?.accounts), [ledger]);
  const categories = useMemo(() => byId(ledger?.categories), [ledger]);

  /* Borrar un asiento no pide confirmación: se tacha, quedan cinco segundos para deshacer
     (UndoCountdown) y solo entonces se encola. Es el borrado más frecuente del erario (v1). */
  const [undoing, setUndoing] = useState<ReadonlySet<string>>(new Set());
  const mark = (id: string, on: boolean) =>
    setUndoing((old) => {
      const next = new Set(old);
      if (on) next.add(id);
      else next.delete(id);
      return next;
    });

  const row = (e: LedgerEntry): RowProps => ({
    entry: e,
    account: [accounts.get(e.account_id)?.name ?? "—", ...(e.kind === "transfer" ? [accounts.get(e.counter_account_id ?? "")?.name ?? "—"] : [])].join(" → "),
    category: e.category_id === null ? undefined : categories.get(e.category_id),
    deleting: undoing.has(e.id),
    actions: undoing.has(e.id) ? (
      <UndoCountdown
        onUndo={() => mark(e.id, false)}
        onCommit={() => { ledgerActions.remove(e); mark(e.id, false); }}
      />
    ) : (
      <RowActions concept={e.concept} onEdit={() => onEdit(e)} onDelete={() => mark(e.id, true)} />
    ),
  });

  const searchBox = (
    <div className="relative">
      <IconSearch size={12} className="pointer-events-none absolute left-2.5 top-1/2 -translate-y-1/2 text-[var(--text-muted)] lg:left-2" />
      <input
        className="input min-h-11 pl-8 text-base font-normal lg:min-h-0 lg:w-52 lg:pl-7 lg:text-xs"
        placeholder="Buscar concepto…"
        aria-label="Buscar concepto"
        value={search}
        onChange={(e) => onSearch(e.target.value)}
      />
    </div>
  );

  return (
    <Card named title="El libro de cuentas" right={desktop ? searchBox : undefined}>
      {!desktop && <div className="mb-3">{searchBox}</div>}
      <div className="mb-3 flex flex-wrap gap-1">
        {FILTERS.map((f) => (
          <button
            key={f.key}
            aria-pressed={filter === f.key}
            onClick={() => onFilter(f.key)}
            className={`min-h-11 rounded-full border px-2.5 py-0.5 text-xs transition-colors lg:min-h-0 ${
              filter === f.key
                ? "border-[var(--border-accent)] bg-[var(--gr-arcane-deep)] text-[var(--gr-arcane-bright)]"
                : "border-[var(--gr-edge)] text-[var(--text-muted)] hover:text-[var(--text-body)]"
            }`}
          >
            {f.label}
          </button>
        ))}
      </div>

      {status !== "ready" ? (
        <p className={`py-8 text-center text-xs ${status === "failed" ? "text-[var(--danger)]" : "text-[var(--text-muted)]"}`}>
          {EMPTY_TEXT[status]}
        </p>
      ) : entries.length === 0 ? (
        <p className="py-8 text-center text-xs text-[var(--text-muted)]">
          {filtered ? "Nada que coincida." : "Ningún asiento este mes. El libro empieza vacío."}
        </p>
      ) : desktop ? (
        <table className="w-full text-left text-xs">
          <thead>
            <tr className="border-b border-[var(--gr-edge-strong)] font-label uppercase tracking-[0.12em] text-[var(--text-muted)]">
              <th className="w-12 pb-2 pr-3 font-semibold">Día</th>
              {/* `w-full` en Concepto absorbe el sobrante y deja partida y monto juntos a la derecha (v1) */}
              <th className="w-full pb-2 pr-3 font-semibold">Concepto</th>
              <th className="pb-2 pr-3 font-semibold">Partida</th>
              <th className="pb-2 pr-3 text-right font-semibold">Monto</th>
              <th className="pb-2"><span className="sr-only">Acciones</span></th>
            </tr>
          </thead>
          <tbody>{entries.map((e) => <TableRow key={e.id} {...row(e)} />)}</tbody>
        </table>
      ) : (
        <div>
          {(all ? entries : entries.slice(0, PHONE_ROWS)).map((e) => <StackedRow key={e.id} {...row(e)} />)}
          {!all && entries.length > PHONE_ROWS && (
            <button className="btn mt-2 min-h-11 w-full justify-center" onClick={() => setAll(true)}>
              Ver los {entries.length} asientos
            </button>
          )}
        </div>
      )}
    </Card>
  );
}

type RowProps = {
  entry: LedgerEntry;
  account: string;
  category: LedgerCategory | undefined;
  deleting: boolean;
  actions: React.ReactNode;
};

const roman = (e: LedgerEntry) => toRoman(Number(e.local_date.slice(8, 10)));

function CategoryName({ entry, category }: Pick<RowProps, "entry" | "category">) {
  if (category) return <span style={{ color: category.color }}>{category.name}</span>;
  if (entry.kind === "transfer") return <span className="text-[var(--text-muted)]">{entry.goal_id ? "Aporte" : "Traspaso"}</span>;
  return (
    <span className="whitespace-nowrap rounded-full border border-[var(--gr-edge)] px-2 py-0.5 text-[var(--gr-amber)]">
      sin partida
    </span>
  );
}

function Amount({ entry }: { entry: LedgerEntry }) {
  return (
    <span className={`tabular whitespace-nowrap font-semibold ${entry.kind === "income" ? "text-[var(--gr-verdigris)]" : "text-[var(--text-primary)]"}`}>
      {entrySign(entry.kind)}{formatMoney(entry.amount_minor)}
    </span>
  );
}

/** Siempre visibles: la v1 las mostraba al pasar el mouse, que en táctil no existe. */
function RowActions({ concept, onEdit, onDelete }: { concept: string; onEdit: () => void; onDelete: () => void }) {
  const area = "grid h-11 w-11 place-items-center text-[var(--text-faint)]";
  return (
    <span className="flex justify-end">
      <button className={`${area} hover:text-[var(--purple-main)]`} title="Editar" aria-label={`Editar «${concept}»`} onClick={onEdit}>
        <IconPencil size={15} />
      </button>
      <button className={`${area} hover:text-[var(--danger)]`} title="Borrar" aria-label={`Borrar «${concept}»`} onClick={onDelete}>
        <IconTrash size={15} />
      </button>
    </span>
  );
}

const Concept = ({ entry }: { entry: LedgerEntry }) => (
  <>
    {entry.kind === "transfer" && <IconArrowsExchange size={12} className="mr-1.5 inline text-[var(--text-muted)]" />}
    {entry.concept}
  </>
);

function TableRow({ entry: e, account, category, deleting, actions }: RowProps) {
  return (
    <tr className={`border-b border-[var(--gr-edge)] transition-opacity last:border-none ${deleting ? "opacity-45 [&_td:not(:last-child)]:line-through" : ""}`}>
      <td className="pr-3 font-display text-[var(--text-muted)]">{roman(e)}</td>
      <td className="break-words py-1.5 pr-3 text-[var(--text-body)]">
        <div><Concept entry={e} /></div>
        <div className="text-[var(--text-muted)]">{account}</div>
      </td>
      <td className="pr-3"><CategoryName entry={e} category={category} /></td>
      <td className="pr-3 text-right"><Amount entry={e} /></td>
      <td className="text-right">{actions}</td>
    </tr>
  );
}

/** Teléfono: concepto y monto arriba; arca, partida y acciones debajo, para que el concepto respire. */
function StackedRow({ entry: e, account, category, deleting, actions }: RowProps) {
  const faded = deleting ? "opacity-45 line-through" : "";
  return (
    <div className="grid grid-cols-[34px_1fr] gap-x-2 border-t border-[var(--gr-edge)] pb-1 pt-2.5 text-xs">
      <span className={`pt-0.5 font-display text-[var(--text-muted)] ${faded}`}>{roman(e)}</span>
      <div className="min-w-0">
        <div className={`flex items-baseline justify-between gap-3 ${faded}`}>
          <span className="min-w-0 break-words text-sm text-[var(--text-body)]"><Concept entry={e} /></span>
          <Amount entry={e} />
        </div>
        <div className="flex min-h-11 items-center justify-between gap-3">
          <div className={`min-w-0 ${faded}`}>
            <div className="truncate text-[var(--text-muted)]">{account}</div>
            <div className="truncate"><CategoryName entry={e} category={category} /></div>
          </div>
          <span className="shrink-0">{actions}</span>
        </div>
      </div>
    </div>
  );
}

/* ------------------------------------------------------------------ asiento */

const KINDS: { kind: EntryKind; label: string }[] = [
  { kind: "expense", label: "Gasto" },
  { kind: "income", label: "Ingreso" },
  { kind: "transfer", label: "Traspaso" },
];

/** Lo elegible hoy, más lo que el asiento ya tenía aunque esté retirado (fila 93). */
const choices = <T extends { id: string; archived: boolean }>(rows: T[], keep: (string | null | undefined)[]) =>
  rows.filter((r) => !r.archived || keep.includes(r.id));

const optionName = (r: Account | LedgerCategory) => (r.archived ? `${r.name} (retirada)` : r.name);

function EntryModal({ entry, ledger, today, onClose }: {
  entry: LedgerEntry | null;
  ledger: LedgerOverview;
  today: string;
  onClose: () => void;
}) {
  const accounts = choices(ledger.accounts, [entry?.account_id, entry?.counter_account_id]);
  const [d, setD] = useState<EntryDraft>({
    kind: entry?.kind ?? "expense",
    amount: entry ? formatMoney(entry.amount_minor, "COP", { symbol: false }) : "",
    concept: entry?.concept ?? "",
    date: entry?.local_date ?? today,
    accountId: entry?.account_id ?? accounts[0]?.id ?? "",
    counterId: entry?.counter_account_id ?? "",
    categoryId: entry?.category_id ?? "",
    goalId: entry?.goal_id ?? null,
  });
  const [tried, setTried] = useState(false);
  const set = (patch: Partial<EntryDraft>) => setD((old) => ({ ...old, ...patch }));

  const plan = planEntry(d, { id: entry?.id ?? null, now: new Date(), goals: ledger.goals });
  const goal: SavingsGoal | undefined = d.goalId === null ? undefined : ledger.goals.find((g) => g.id === d.goalId);
  const input = "input text-base lg:text-sm";

  const submit = (ev: React.FormEvent) => {
    ev.preventDefault();
    if ("error" in plan) return setTried(true);
    ledgerActions.save(plan.request);
    onClose();
  };

  return (
    <Modal title={entry ? "Editar asiento" : "Nuevo asiento"} onClose={onClose}>
      <form onSubmit={submit} noValidate>
        <div className="mb-3 flex gap-1">
          {KINDS.map(({ kind, label }) => (
            <button
              key={kind}
              type="button"
              aria-pressed={d.kind === kind}
              // cambiar de tipo invalida la partida: una de gasto no vale para un ingreso (v1)
              onClick={() => kind !== d.kind && set({ kind, categoryId: "" })}
              className={`min-h-11 flex-1 rounded-md border px-2 py-1 text-xs transition-colors lg:min-h-0 ${
                d.kind === kind
                  ? "border-[var(--border-accent)] bg-[var(--gr-arcane-deep)] text-[var(--gr-arcane-bright)]"
                  : "border-[var(--gr-edge)] text-[var(--text-muted)] hover:text-[var(--text-body)]"
              }`}
            >
              {label}
            </button>
          ))}
        </div>

        {d.kind === "transfer" && d.goalId !== null && (
          <div className="mb-3 flex items-center justify-between gap-3 rounded-md border border-[var(--gr-edge)] px-3 py-1 text-xs text-[var(--text-body)]">
            <span className="min-w-0 break-words">Aporte a «{goal?.name ?? "una reliquia"}»</span>
            <button type="button" className="min-h-11 shrink-0 text-[var(--purple-main)] hover:underline lg:min-h-0" onClick={() => set({ goalId: null })}>
              Quitar el aporte
            </button>
          </div>
        )}

        <Field label="Monto (COP)">
          <input className={`${input} tabular`} inputMode="numeric" placeholder="18.000" autoFocus
                 value={d.amount} onChange={(e) => set({ amount: e.target.value })} />
        </Field>
        <Field label="Concepto">
          <input className={input} placeholder="Almuerzo universidad" enterKeyHint="done"
                 value={d.concept} onChange={(e) => set({ concept: e.target.value })} />
        </Field>
        <Field label="Fecha">
          <input className={`${input} tabular`} type="date" max={today}
                 value={d.date} onChange={(e) => set({ date: e.target.value })} />
        </Field>
        <Field label={d.kind === "transfer" ? "Arca de origen" : "Arca"}>
          <select className={input} value={d.accountId} onChange={(e) => set({ accountId: e.target.value })}>
            {accounts.map((a) => <option key={a.id} value={a.id}>{optionName(a)}</option>)}
          </select>
        </Field>
        {d.kind === "transfer" ? (
          <Field label="Destino">
            <select className={input} value={d.counterId} onChange={(e) => set({ counterId: e.target.value })}>
              <option value="">Elige un arca…</option>
              {accounts.filter((a) => a.id !== d.accountId || a.id === d.counterId).map((a) => (
                <option key={a.id} value={a.id}>{optionName(a)}</option>
              ))}
            </select>
          </Field>
        ) : (
          <Field label="Partida">
            {/* Sin partida es un estado válido: anotar rápido y clasificar después es lo que
                mantiene el libro al día (v1). */}
            <select className={input} value={d.categoryId} onChange={(e) => set({ categoryId: e.target.value })}>
              <option value="">Sin partida — clasificar después</option>
              {choices(ledger.categories, [entry?.category_id]).filter((c) => c.kind === d.kind).map((c) => (
                <option key={c.id} value={c.id}>{optionName(c)}</option>
              ))}
            </select>
          </Field>
        )}

        {/* El botón no se apaga: dice qué falta. Con el monto ya escrito, el error sale sin esperar. */}
        {"error" in plan && (tried || (d.amount.trim() !== "" && d.concept.trim() !== "")) && (
          <p role="alert" className="text-xs text-[var(--danger)]">{plan.error}.</p>
        )}
        <div className="mt-4 flex justify-end gap-2">
          <button type="button" className="btn min-h-11 lg:min-h-0" onClick={onClose}>Cancelar</button>
          <button type="submit" className="btn btn-primary min-h-11 lg:min-h-0">{entry ? "Guardar" : "Asentar"}</button>
        </div>
      </form>
    </Modal>
  );
}
