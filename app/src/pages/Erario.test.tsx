// @vitest-environment happy-dom
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { QueryClientProvider, onlineManager } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import Erario from "./Erario";
import { localDate } from "../api/habits";
import { API_MUTATION, enqueue, queryClient } from "../api/queryClient";
import type { ApiRequest } from "../api/client";
import type { Account, LedgerEntry, LedgerMonth, LedgerOverview, LedgerSummary } from "../types";

vi.mock("@aparajita/capacitor-secure-storage", () => ({ SecureStorage: {} }));
(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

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
const show = async (entries: LedgerEntry[], sum = summary(), queue: ApiRequest[] = []) => {
  queryClient.setDefaultOptions({ queries: { staleTime: Infinity, retry: false } });
  queryClient.setQueryData(["ledger"], OVERVIEW);
  queryClient.setQueryData(["ledger", "month", MONTH], { month: MONTH, entries, summary: sum, budgets: [], review: null } satisfies LedgerMonth);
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
