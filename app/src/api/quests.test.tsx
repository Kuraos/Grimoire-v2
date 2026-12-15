// @vitest-environment happy-dom
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { onlineManager, QueryClientProvider } from "@tanstack/react-query";
import { MotionGlobalConfig } from "motion/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { QuestsCard } from "../components/ui/QuestsCard";
import { questActions, useQuests } from "./quests";
import { queryClient } from "./queryClient";
import { summarizeResults, syncedSummary } from "./user";
import type { ApiRequest } from "./client";
import type { Quest } from "../types";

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
// los anillos animan: happy-dom cancela la animación al desmontar y deja un rechazo suelto
MotionGlobalConfig.skipAnimations = true;

const quest = (template_key: string, scope: Quest["scope"], title: string, progress: number, target: number,
  extra: Partial<Quest> = {}): Quest => ({
  template_key, scope, period_key: scope === "daily" ? "2026-12-15" : "2026-W51", target, title, icon: "checks",
  xp_reward: scope === "daily" ? 25 : 60, progress, completed: progress >= target, claimed: false, ...extra,
});

const server: Quest[] = [
  quest("daily_habits_3", "daily", "Triple rito del día", 3, 3),
  quest("daily_focus_50", "daily", "50 minutos de foco", 20, 50),
  quest("daily_task_2", "daily", "Despacha 2 tareas", 2, 2, { claimed: true }),
  quest("weekly_focus_120", "weekly", "2 horas de foco", 120, 120),
  quest("weekly_habits_15", "weekly", "15 hábitos en la semana", 7, 15),
  quest("weekly_diary_3", "weekly", "3 entradas de diario", 0, 3),
];

function Harness() {
  const { quests } = useQuests();
  return quests ? <QuestsCard quests={quests} claim={questActions.claim} /> : null;
}

let root: Root;
let host: HTMLDivElement;
beforeEach(() => {
  onlineManager.setOnline(false); // la cola espera: lo encolado se queda a la vista
  queryClient.setQueryData(["quests"], server);
  host = document.createElement("div");
  document.body.append(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
  queryClient.clear();
});

const render = async () => {
  await act(async () => {
    root.render(<QueryClientProvider client={queryClient}><Harness /></QueryClientProvider>);
  });
};

/** El renglón de una misión: el `li` de los anillos o el `div` de las semanales. */
const row = (title: string) => {
  const span = [...host.querySelectorAll("span")].find((s) => s.textContent === title);
  if (!span) throw new Error(`sin «${title}»`);
  return span;
};
const rewardButtons = () => [...host.querySelectorAll("button")].map((b) => b.textContent);

test("pinta el progreso de cada misión", async () => {
  await render();
  const text = host.textContent ?? "";
  expect(text).toContain("Diarias");
  expect(text).toContain("Semanales");
  // las semanales van en barras con la cifra en texto plano
  expect(text).toContain("7/15");
  expect(text).toContain("0/3");
  expect(host.querySelector('[aria-label="2 de 3 misiones diarias cumplidas"]')).not.toBeNull();
});

test("el botón +N solo aparece en una misión cumplida y sin reclamar", async () => {
  await render();
  // cumplidas sin reclamar: la de hábitos (+25) y la semanal de foco (+60); la de tareas ya está reclamada
  expect(rewardButtons()).toEqual(["+25", "+60"]);
});

test("una misión reclamada se ve tachada", async () => {
  await render();
  expect(row("Despacha 2 tareas").className).toContain("line-through");
  expect(row("Triple rito del día").className).not.toContain("line-through");
});

test("reclamar encola un POST con el periodo que se mostraba y la marca reclamada", async () => {
  await render();
  const button = [...host.querySelectorAll("button")].find((b) => b.textContent === "+60")!;
  await act(async () => button.click());
  const queued = queryClient.getMutationCache().getAll().map((m) => m.state.variables as ApiRequest);
  expect(queued).toEqual([{
    method: "POST",
    path: "/quests/weekly_focus_120/claim",
    body: { period_key: "2026-W51" },
    label: "Misión «2 horas de foco»",
  }]);
  // sin conexión todavía: ya se ve reclamada y el botón desaparece
  expect(row("2 horas de foco").className).toContain("line-through");
  expect(rewardButtons()).toEqual(["+25"]);
});

test("un reclamo sincronizado tarde cuenta como misión, no como marca; el reintento no cuenta", () => {
  const res = (xp: number) => ({
    request: { method: "POST", path: "/quests/daily_task_2/claim", body: {}, label: "" } as ApiRequest,
    data: { xp_earned: xp, new_xp: 0, new_level: 1, title: "", leveled_up: false, achievements_unlocked: [] },
    ageMs: 60_000,
  });
  expect(syncedSummary(summarizeResults([res(20)]))).toBe("1 misión · +20 XP");
  expect(syncedSummary(summarizeResults([res(0)]))).toBeNull();
});
