// @vitest-environment happy-dom
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import Achievements, { byTier } from "./Achievements";
import type { Achievement } from "../types";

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

const a = (key: string, tier: Achievement["tier"], unlocked: boolean, progress: number): Achievement => ({
  key, name: `Logro ${key}`, description: "", icon: "trophy", tier, unlocked,
  unlocked_at: unlocked ? "2026-11-01T17:00:00Z" : null, progress,
});
const ITEMS = [
  a("uno", "common", true, 1),
  a("dos", "common", false, 0.2),
  a("tres", "rare", false, 0.75),
  a("cuatro", "legendary", false, 0),
];

test("byTier agrupa de la más rara a la común y filtra", () => {
  expect(byTier(ITEMS, "all").map(([t, l]) => [t, l.length])).toEqual([["legendary", 1], ["rare", 1], ["common", 2]]);
  expect(byTier(ITEMS, "unlocked").map(([t, l]) => [t, l.map((x) => x.key)])).toEqual([["common", ["uno"]]]);
  expect(byTier(ITEMS, "rare").map(([t]) => t)).toEqual(["rare"]);
});

let root: Root;
let host: HTMLDivElement;
beforeEach(async () => {
  const qc = new QueryClient({ defaultOptions: { queries: { staleTime: Infinity, retry: false } } });
  qc.setQueryData(["achievements"], ITEMS);
  host = document.createElement("div");
  document.body.append(host);
  root = createRoot(host);
  await act(async () => {
    root.render(<QueryClientProvider client={qc}><Achievements /></QueryClientProvider>);
  });
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

test("muestra el recuento, el más cercano y filtra por rareza", async () => {
  expect(host.textContent).toContain("1 / 4 desbloqueados");
  // el más cercano es el bloqueado con más progreso, no el desbloqueado ni el de 0
  expect(host.querySelector('[aria-label="Logro tres: 75% completado"]')).not.toBeNull();

  const raro = [...host.querySelectorAll("button")].find((b) => b.textContent === "Raro")!;
  await act(async () => raro.click());
  expect(raro.getAttribute("aria-pressed")).toBe("true");
  expect(host.textContent).not.toContain("Logro dos");
  expect(host.textContent).toContain("Logro tres");
});
