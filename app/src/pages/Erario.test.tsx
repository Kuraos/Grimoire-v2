// @vitest-environment happy-dom
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { QueryClientProvider, onlineManager } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import Erario from "./Erario";
import { shiftMonth } from "../api/ledger";
import { localDate } from "../api/habits";
import { API_MUTATION, enqueue, onApiError, queryClient } from "../api/queryClient";
import type { ApiRequest } from "../api/client";
import type { Account, LedgerEntry, LedgerMonth, LedgerOverview, LedgerSummary } from "../types";

vi.mock("@aparajita/capacitor-secure-storage", () => ({ SecureStorage: {} }));
// los gráficos miden su contenedor: aquí no hay layout
vi.mock("../components/charts/SpendDaily", () => ({ SpendDaily: () => null }));
vi.mock("../components/charts/CategoryTrend", () => ({ CategoryTrend: () => null }));
(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
// Al cancelar, el navegador da por atendida la promesa `finished`; happy-dom la deja suelta y Vitest falla.
const cancel = Animation.prototype.cancel;
Animation.prototype.cancel = function () {
  this.finished.catch(() => {});
  cancel.call(this);
};

// fase-5-erario.md, 5.8.5. Montos inventados.
const TODAY = localDate(new Date());
const MONTH = TODAY.slice(0, 7);
const arca = (id: string, name: string, archived = false): Account => ({
  id, name, kind: "bank", opening_minor: 0, color: "#6f93e0", archived, created_at: "", balance_minor: 0,
});
const OVERVIEW: LedgerOverview = {
  accounts: [arca("banco", "Banco"), arca("vieja", "Hucha rota", true), arca("ahorro", "Ahorro")],
  categories: [{ id: "comida", name: "Alimentación", kind: "expense", color: "#5aa885", archived: false, created_at: "" }],
  goals: [{ id: "sable", name: "Sable", target_minor: 9000, account_id: "ahorro", deadline: null, achieved_at: null, archived: false, created_at: "", saved_minor: 0 }],
  trend: [],
};
const entry = (id: string, extra: Partial<LedgerEntry> = {}): LedgerEntry => ({
  id, kind: "expense", account_id: "banco", counter_account_id: null, category_id: "comida", goal_id: null,
  amount_minor: 1000, local_date: TODAY, concept: "Almuerzo", created_at: "", ...extra,
});
const summary = (extra: Partial<LedgerSummary> = {}): LedgerSummary => ({
  income_minor: 0, expense_minor: 1000, net_minor: -1000, entry_count: 1, unclassified_count: 0, days_with_entries: 1,
  budget_total_minor: 0, budgeted_spent_minor: 0, unbudgeted_spent_minor: 1000, available_minor: 0, days_left: 3,
  by_category: [{ category_id: "comida", kind: "expense", total_minor: 1000, budget_minor: null }], ...extra,
});

let root: Root;
let host: HTMLDivElement;
const show = async (
  entries: LedgerEntry[], sum = summary(), queue: ApiRequest[] = [], overview = OVERVIEW, budgets: LedgerMonth["budgets"] = [],
) => {
  queryClient.setDefaultOptions({ queries: { staleTime: Infinity, retry: false } });
  queryClient.setQueryData(["ledger"], overview);
  queryClient.setQueryData(["ledger", "month", MONTH], { month: MONTH, entries, summary: sum, budgets, review: null } satisfies LedgerMonth);
  queue.forEach(enqueue);
  await act(async () => root.render(<QueryClientProvider client={queryClient}><Erario /></QueryClientProvider>));
};
const button = (text: string) =>
  [...document.querySelectorAll("button")].find((b) => b.textContent?.trim() === text || b.getAttribute("aria-label") === text)!;
const click = (text: string) => act(async () => button(text).click());
const select = (label: string) =>
  [...document.querySelectorAll("label")].find((l) => l.textContent?.startsWith(label))!.querySelector("select")!;
const queued = () =>
  queryClient.getMutationCache().findAll({ mutationKey: API_MUTATION }).map((m) => m.state.variables as unknown as ApiRequest);

beforeEach(() => {
  onlineManager.setOnline(false);
  // teléfono: sin `lg:`
  vi.stubGlobal("matchMedia", () => ({ matches: false, addEventListener: () => {}, removeEventListener: () => {} }));
  host = document.body.appendChild(document.createElement("div"));
  root = createRoot(host);
});
afterEach(async () => {
  await act(async () => root.unmount());
  host.remove();
  queryClient.clear();
  vi.unstubAllGlobals();
});

test("un asiento en cola sale en el libro; las cifras no se mueven y dicen que les falta uno", async () => {
  const body = { ...entry("n"), logged_on: TODAY, concept: "Bus" };
  await show([entry("a")], summary(), [{ method: "POST", path: "/ledger/entries", body }]);
  expect(host.textContent).toContain("Bus");
  expect(host.textContent).toContain("2 asientos este mes");
  expect(host.textContent).toContain("sin contar 1 por sincronizar");
  expect(host.querySelector(".gr-figure")!.textContent).toBe("$1.000");
});

test("un asiento de un arca retirada la conserva al editar (fila 93)", async () => {
  await show([entry("a", { account_id: "vieja" })]);
  await click("Editar «Almuerzo»");
  expect(select("Arca").value).toBe("vieja");
  expect([...select("Arca").options].map((o) => o.textContent)).toEqual(["Banco", "Hucha rota (retirada)", "Ahorro"]);
  await click("Guardar");
  expect(queued()).toMatchObject([{ method: "PUT", path: "/ledger/entries/a", body: { account_id: "vieja" } }]);
});

test("en uno nuevo, el arca retirada no se ofrece", async () => {
  await show([]);
  await click("Anota el primero");
  expect([...select("Arca").options].map((o) => o.textContent)).toEqual(["Banco", "Ahorro"]);
});

test("un aporte se ve como aporte, y se le puede quitar la reliquia (fila 93)", async () => {
  await show([entry("a", { kind: "transfer", category_id: null, counter_account_id: "ahorro", goal_id: "sable" })]);
  await click("Editar «Almuerzo»");
  expect(document.body.textContent).toContain("Aporte a «Sable»");
  await click("Quitar el aporte");
  await click("Guardar");
  expect(queued()).toMatchObject([{ body: { kind: "transfer", goal_id: null } }]);
});

test("borrar da tiempo de deshacer y no encola hasta que se acaba", async () => {
  await show([entry("a")]);
  await click("Borrar «Almuerzo»");
  expect(queued()).toEqual([]);
  await act(async () => host.querySelector<HTMLButtonElement>('[aria-label*="Deshacer"]')!.click());
  expect(button("Borrar «Almuerzo»")).toBeTruthy();
  await click("Borrar «Almuerzo»");
  // cambiar de mes a mitad consuma el borrado
  await click("Mes anterior");
  await act(async () => { await new Promise((r) => setTimeout(r, 10)); });
  expect(queued()).toMatchObject([{ method: "DELETE", path: "/ledger/entries/a" }]);
});

test("«sin partida» filtra el libro, y buscar ignora las tildes", async () => {
  await show([entry("a"), entry("b", { concept: "Café", category_id: null })]);
  await act(async () => [...document.querySelectorAll("button")].find((b) => b.textContent?.includes("1 sin partida"))!.click());
  expect(host.textContent).toContain("Café");
  expect(host.textContent).not.toContain("Almuerzo");
  await click("Todo");
  const input = host.querySelector<HTMLInputElement>("input")!;
  await act(async () => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(input, "CAFE");
    input.dispatchEvent(new Event("input", { bubbles: true }));
  });
  expect(host.textContent).toContain("Café");
  expect(host.textContent).not.toContain("Almuerzo");
});

test("con cercos, la rúbrica dice lo disponible y lo que toca por día", async () => {
  await show([entry("a")], summary({ budget_total_minor: 10_000, budgeted_spent_minor: 1000, available_minor: 9000, unbudgeted_spent_minor: 0 }));
  expect([...host.querySelectorAll(".gr-figure")].map((f) => f.textContent)).toEqual(["$9.000", "$3.000"]);
  expect(host.textContent).toContain("por día · quedan 3");
});

test("un mes sin lectura y sin conexión no se confunde con uno vacío", async () => {
  await show([entry("a")]);
  await click("Mes anterior");
  expect(host.textContent).toContain("Sin conexión");
  expect(host.textContent).not.toContain("quedó sin asentar");
});

const type = (label: string, value: string) => act(async () => {
  const input = [...document.querySelectorAll("label")].find((l) => l.textContent?.startsWith(label))!.querySelector("input")!;
  Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(input, value);
  input.dispatchEvent(new Event("input", { bubbles: true }));
});

// `meter` vuelve presentacionales a sus hijos: TalkBack no leía los botones (visto en la tablet, 5.8.7)
test("los botones de una reliquia no quedan dentro del medidor", async () => {
  await show([entry("a")]);
  expect(button("Aportar a «Sable»").closest("[role=meter]")).toBeNull();
  expect(host.querySelector('[role=meter][aria-label^="Sable"]')).toBeTruthy();
});

test("aportar encola un traspaso con la reliquia", async () => {
  await show([entry("a")]);
  await click("Aportar a «Sable»");
  await type("Cuánto", "2.000");
  await act(async () => document.querySelector<HTMLButtonElement>("form [type=submit]")!.click());
  expect(queued()).toMatchObject([{
    method: "POST", path: "/ledger/entries",
    body: { kind: "transfer", account_id: "banco", counter_account_id: "ahorro", goal_id: "sable", amount_minor: 2000, concept: "Aporte · Sable" },
  }]);
});

test("con una sola arca, aportar explica que falta otra", async () => {
  await show([entry("a")], summary(), [], { ...OVERVIEW, accounts: OVERVIEW.accounts.filter((a) => a.id === "ahorro") });
  await click("Aportar a «Sable»");
  expect(document.body.textContent).toContain("Crea una segunda arca");
});

test("un cerco heredado dice de qué mes viene", async () => {
  await show([entry("a")], summary(), [], OVERVIEW, [{ category_id: "comida", amount_minor: 5000, source_month: "2020-08" }]);
  await click("Asignar");
  expect(document.body.textContent).toContain("viene de Agosto 2020");
  expect(document.body.textContent).toContain("Asignado en total$5.000");
});

test("«Cerrar el mes» no aparece antes del último día", async () => {
  vi.useFakeTimers({ toFake: ["Date"], now: new Date(`${MONTH}-10T17:00:00Z`) });
  try {
    await show([entry("a")]);
    expect(button("Cerrar el mes")).toBeUndefined();
    // el mes anterior ya terminó
    const last = shiftMonth(MONTH, -1);
    queryClient.setQueryData(["ledger", "month", last], {
      month: last, entries: [entry("b", { local_date: `${last}-03` })], summary: summary(), budgets: [], review: null,
    } satisfies LedgerMonth);
    await click("Mes anterior");
    expect(button("Cerrar el mes")).toBeTruthy();
  } finally {
    vi.useRealTimers();
  }
});

test("sin conexión, crear una partida avisa y no se encola", async () => {
  const errors: string[] = [];
  const off = onApiError((m) => errors.push(m));
  vi.stubGlobal("fetch", () => Promise.reject(new TypeError("sin red")));
  await show([entry("a")]);
  await click("Gestionar las partidas");
  await type("Nueva partida", "Suscripciones");
  await click("Añadir");
  await act(async () => { await new Promise((r) => setTimeout(r, 20)); });
  off();
  expect(errors.some((e) => e.startsWith("Crear «Suscripciones»"))).toBe(true);
  expect(queued()).toEqual([]);
});

test("en el teléfono el libro largo se recorta, y lo dice", async () => {
  await show(Array.from({ length: 20 }, (_, i) => entry(`e${i}`, { concept: `Gasto ${i}` })));
  expect(host.querySelectorAll('[aria-label^="Editar «Gasto"]')).toHaveLength(15);
  await click("Ver los 20 asientos");
  expect(host.querySelectorAll('[aria-label^="Editar «Gasto"]')).toHaveLength(20);
});
