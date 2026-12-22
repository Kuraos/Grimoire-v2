// @vitest-environment happy-dom
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { QueryClientProvider } from "@tanstack/react-query";
import { afterEach, expect, test, vi } from "vitest";
import Training from "./Training";
import { queryClient } from "../api/queryClient";
import type { TrainingData } from "../types";

vi.mock("@aparajita/capacitor-secure-storage", () => ({
  SecureStorage: { get: async () => "tok", set: async () => {}, remove: async () => {} },
}));
vi.mock("../context", () => ({ useApp: () => ({ pushToast: () => {} }) }));
// los gráficos miden su contenedor, que en happy-dom no tiene tamaño
vi.mock("../components/charts/ExerciseProgress", () => ({
  ExerciseProgress: ({ points }: { points: unknown[] }) => `curva de ${points.length}`,
}));
vi.mock("../components/charts/VolumeByGroup", () => ({ VolumeByGroup: () => null }));
vi.mock("../components/charts/BodyTrend", () => ({ BodyTrend: () => null }));

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const ex = (id: string, name: string) => ({
  id, name, muscle_group: null, archived: 0, progresses_from_id: null, notes: null, mastery_reps: null, created_at: "",
});
const DATA: TrainingData = {
  rubric: { today: null, sessions_this_week: 0, days_this_week: 0, volume_this_week_g: 0 },
  sessions: [], next_cursor: null, exercises: [ex("a", "Press banca"), ex("b", "Sentadilla")], templates: [],
  suggested_habit: { strength: null, hema: null, cardio: null }, goals: [], hints: [], volume: [],
  featured: [{ exercise_id: "a", sets: 9 }, { exercise_id: "b", sets: 4 }],
};

let root: Root;
const host = document.createElement("div");
afterEach(() => { act(() => root.unmount()); queryClient.clear(); vi.unstubAllGlobals(); });

test("la curva pide el ejercicio con más series y, al tocar otra ficha, el de esa ficha", async () => {
  const asked: string[] = [];
  vi.stubGlobal("fetch", async (url: string) => {
    asked.push(url);
    return new Response(JSON.stringify({ exercise_id: "", points: url.includes("/b/") ? [1, 2] : [1] }));
  });
  queryClient.setDefaultOptions({ queries: { staleTime: Infinity, retry: false, networkMode: "always" } });
  queryClient.setQueryData(["training"], DATA);
  queryClient.setQueryData(["habits", "list", false], []);
  queryClient.setQueryData(["training", "metrics", "weight"], { kind: "weight", unit: "kg", count: 0, points: [] });
  root = createRoot(host);
  const tick = () => act(async () => { await new Promise((r) => setTimeout(r, 20)); });
  await act(async () => root.render(<QueryClientProvider client={queryClient}><Training /></QueryClientProvider>));
  await tick();
  expect(asked).toEqual(["/training/exercises/a/progress"]);
  expect(host.textContent).toContain("curva de 1");

  const chip = [...host.querySelectorAll("button")].find((b) => b.textContent === "Sentadilla")!;
  await act(async () => chip.click());
  await tick();
  expect(asked).toEqual(["/training/exercises/a/progress", "/training/exercises/b/progress"]);
  expect(host.textContent).toContain("curva de 2");
});
