// @vitest-environment happy-dom
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { onlineManager, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import WeeklyReview from "./WeeklyReview";
import { isoWeekKey, reviewedWeeks } from "../api/reviews";
import { queryClient } from "../api/queryClient";
import { summarizeResults, syncedSummary } from "../api/user";
import type { ApiRequest } from "../api/client";
import type { WeeklyReview as Review, WeekSummary } from "../types";

vi.mock("@capacitor/preferences", () => ({
  Preferences: { get: async () => ({ value: null }), set: async () => {} },
}));
vi.mock("@capacitor/network", () => ({
  Network: { getStatus: async () => ({ connected: false }), addListener: async () => ({ remove: async () => {} }) },
}));
vi.mock("@aparajita/capacitor-secure-storage", () => ({
  SecureStorage: { get: async () => "tok", set: async () => {}, remove: async () => {} },
}));
vi.mock("@capacitor/core", () => ({ Capacitor: { isNativePlatform: () => false } }));

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

test("isoWeekKey coincide con isocalendar de Python, también al cruzar de año", () => {
  expect(isoWeekKey("2025-12-29")).toBe("2026-W01");
  expect(isoWeekKey("2026-12-15")).toBe("2026-W51");
  expect(isoWeekKey("2026-12-31")).toBe("2026-W53");
  expect(isoWeekKey("2027-01-01")).toBe("2026-W53");
  expect(isoWeekKey("2027-01-03")).toBe("2026-W53");
  expect(isoWeekKey("2027-01-04")).toBe("2027-W01");
});

test("la rueda solo enciende las semanas del año ISO en curso", () => {
  const r = (week_iso: string) => ({ week_iso });
  expect([...reviewedWeeks([r("2026-W49"), r("2025-W49"), r("2026-W51"), r("2027-W01")], 2026)]).toEqual([49, 51]);
});

test("una reseña sincronizada tarde cuenta como reseña, no como marca; actualizar no cuenta", () => {
  const res = (path: string, xp: number) => ({
    request: { method: "PUT", path, body: {}, label: "" } as ApiRequest,
    data: { xp_earned: xp, new_xp: 0, new_level: 1, title: "", leveled_up: false, achievements_unlocked: [] },
    ageMs: 60_000,
  });
  expect(syncedSummary(summarizeResults([res("/reviews/2026-W51", 30)]))).toBe("1 reseña · +30 XP");
  expect(syncedSummary(summarizeResults([res("/reviews/2026-W51", 0)]))).toBeNull();
});

const summary: WeekSummary = {
  week_iso: "2026-W51", xp_total: 120, xp_prev: 100, xp_delta_pct: 20,
  habits_completed: 6, habits_possible: 8, habits_rate: 75,
  pomodoro_sessions: 2, pomodoro_minutes: 50, tasks_closed: 1, tasks_open: 4,
};
const review = (week_iso: string, id: string): Review => ({
  id, week_iso, what_worked: "Constancia", what_failed: null, next_change: null, rating: 4,
  created_at: "2026-12-01T22:00:00Z", updated_at: "2026-12-01T22:00:00Z",
});

let root: Root;
let host: HTMLDivElement;
beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(new Date("2026-12-15T10:00:00"));
  onlineManager.setOnline(false); // la cola espera: lo encolado se queda a la vista
  queryClient.setQueryData(["reviews", "summary"], summary);
  queryClient.setQueryData(["habits", "heatmap"], [{ date: "2026-12-14", count: 3 }]);
  host = document.createElement("div");
  document.body.append(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
  queryClient.clear();
  vi.useRealTimers();
});

const render = async () => {
  await act(async () => {
    root.render(<QueryClientProvider client={queryClient}><WeeklyReview /></QueryClientProvider>);
  });
};
const button = () => [...host.querySelectorAll("button")].find((b) => /reseña/.test(b.textContent ?? ""))!;
const puts = () =>
  queryClient.getMutationCache().getAll().map((m) => m.state.variables as ApiRequest)
    .filter((r) => r.method === "PUT");

test("guardar encola un PUT de la semana y la segunda vez dice «Actualizar» con el mismo id", async () => {
  queryClient.setQueryData(["reviews"], [review("2026-W49", "r49")]);
  await render();
  expect(button().textContent).toBe("Guardar reseña (+30 XP)");
  expect(host.textContent).toContain("Sin completar todavía");

  await act(async () => button().click());
  expect(puts()).toHaveLength(1);
  const [first] = puts();
  expect(first.path).toBe("/reviews/2026-W51");
  const body = first.body as { id: string; rating: number };
  expect(body.rating).toBe(3);
  expect(button().textContent).toBe("Actualizar reseña");
  expect(host.textContent).toContain("Completada · sin sincronizar");

  await act(async () => button().click());
  expect(puts()).toHaveLength(2);
  expect((puts()[1].body as { id: string }).id).toBe(body.id);
});

test("con reseña de la semana, carga sus textos y actualiza la misma", async () => {
  queryClient.setQueryData(["reviews"], [review("2026-W51", "r51")]);
  await render();
  expect(button().textContent).toBe("Actualizar reseña");
  expect(host.querySelector("textarea")!.value).toBe("Constancia");
  await act(async () => button().click());
  expect((puts()[0].body as { id: string }).id).toBe("r51");
});

test("la rueda cuenta las reseñas de este año y no las de otro", async () => {
  queryClient.setQueryData(["reviews"], [review("2026-W49", "a"), review("2025-W49", "b"), review("2026-W50", "c")]);
  await render();
  const wheel = host.querySelector('svg[role="img"]')!;
  expect(wheel.getAttribute("aria-label")).toBe("Rueda del año: 2 semanas reseñadas de 50 transcurridas");
});
