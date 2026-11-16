// @vitest-environment happy-dom
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import Stats, { liveStreaks } from "./Stats";
import type { Stats as StatsData } from "../types";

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
// la animación de dígitos necesita el custom element real, que happy-dom no actualiza
vi.mock("@number-flow/react", () => ({ default: ({ value }: { value: number }) => value.toLocaleString() }));

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const h = (id: string, streak: number, active = true) => ({
  id, name: `Hábito ${id}`, color: "#9b7fc4", frequency: id === "sem" ? "weekly" : "daily", streak, active,
});

test("liveStreaks deja solo las vivas de los activos, de la más larga a la más corta, cuatro como mucho", () => {
  const got = liveStreaks([h("a", 3), h("b", 0), h("c", 9), h("arch", 50, false), h("d", 1), h("e", 2), h("sem", 4)]);
  expect(got.map((x) => x.id)).toEqual(["c", "sem", "a", "e"]);
});

const stats = (period: StatsData["period"], xp: number): StatsData => ({
  period,
  xp_total: xp,
  xp_by_day: [{ date: "2026-11-16", xp }],
  habits_completed: 12,
  habits_possible: 16,
  habits_rate: 75,
  pomodoro_sessions: 2,
  pomodoro_minutes_total: 50,
  tasks_closed: 3,
  xp_by_category: [{ category: "Físico", xp }],
  hours_by_project: [],
});

let root: Root;
let host: HTMLDivElement;
beforeEach(async () => {
  const qc = new QueryClient({ defaultOptions: { queries: { staleTime: Infinity, retry: false } } });
  qc.setQueryData(["stats", "week"], stats("week", 240));
  qc.setQueryData(["stats", "month"], stats("month", 1350));
  qc.setQueryData(["habits", "list", false], [
    { ...h("a", 5), category: "Físico" },
    { ...h("b", 0), category: "Físico" },
  ]);
  qc.setQueryData(["habits", "heatmap"], [{ date: "2026-11-15", count: 3 }, { date: "2026-11-16", count: 4 }]);
  qc.setQueryData(["habit-categories"], []);
  host = document.createElement("div");
  document.body.append(host);
  root = createRoot(host);
  await act(async () => {
    root.render(<QueryClientProvider client={qc}><Stats /></QueryClientProvider>);
  });
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

test("muestra las cifras del periodo, cambia de periodo y lista solo las rachas vivas", async () => {
  expect(host.textContent).toContain("semana · 240 XP · 75% de hábitos cumplidos");
  expect(host.textContent).toContain("12 · 75%");
  expect(host.textContent).toContain("50m");
  // marcas del heatmap, no del periodo
  expect(host.textContent).toContain("7");
  expect(host.textContent).toContain("Hábito a");
  expect(host.textContent).not.toContain("Hábito b");
  expect(host.textContent).toContain("Energía y ánimo llegan con los check-ins.");

  const mes = [...host.querySelectorAll("button")].find((b) => b.textContent === "Mes")!;
  await act(async () => mes.click());
  expect(host.textContent).toContain(`mes · ${(1350).toLocaleString()} XP`);
});
