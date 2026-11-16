// @vitest-environment happy-dom
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { QueryClientProvider } from "@tanstack/react-query";
import { MotionGlobalConfig } from "motion/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { SettingsModal } from "./SettingsModal";
import { AppProvider } from "../../context";
import { queryClient } from "../../api/queryClient";
import { MOTION_KEY } from "../../motion-pref";
import type { ApiRequest } from "../../api/client";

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
// la cola no sale a la red en el test: basta con ver qué se encoló
vi.mock("../../api/client", async (orig) => ({
  ...(await orig<typeof import("../../api/client")>()),
  send: () => new Promise(() => {}),
}));

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
// happy-dom cancela las animaciones del modal al desmontar y Motion lo reporta como AbortError
MotionGlobalConfig.skipAnimations = true;

let root: Root;
let host: HTMLDivElement;
const onClose = vi.fn();
beforeEach(async () => {
  queryClient.clear();
  queryClient.setQueryData(["user"], { name: "Grimoirista", events: [] });
  host = document.createElement("div");
  document.body.append(host);
  root = createRoot(host);
  await act(async () => {
    root.render(
      <QueryClientProvider client={queryClient}>
        <AppProvider><SettingsModal onClose={onClose} /></AppProvider>
      </QueryClientProvider>,
    );
  });
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  onClose.mockReset();
});

const input = () => host.ownerDocument.querySelector<HTMLInputElement>("input")!;
const button = (text: string) => [...host.ownerDocument.querySelectorAll("button")].find((b) => b.textContent?.includes(text))!;
const queued = () => queryClient.getMutationCache().getAll().map((m) => m.state.variables as ApiRequest);

async function type(value: string) {
  const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!;
  await act(async () => {
    setter.call(input(), value);
    input().dispatchEvent(new Event("input", { bubbles: true }));
  });
}

test("guardar el nombre encola un PATCH /user recortado y cierra", async () => {
  expect(input().value).toBe("Grimoirista");
  await type("  Escriba Errante  ");
  await act(async () => button("Guardar nombre").click());
  expect(queued()).toEqual([expect.objectContaining({ method: "PATCH", path: "/user", body: { name: "Escriba Errante" } })]);
  expect(onClose).toHaveBeenCalled();
});

test("un nombre vacío o largo no se guarda", async () => {
  await type("   ");
  expect(button("Guardar nombre").disabled).toBe(true);
  expect(host.ownerDocument.body.textContent).toContain("El nombre no puede estar vacío.");
  await type("Ñ".repeat(41));
  expect(button("Guardar nombre").disabled).toBe(true);
  expect(queued()).toEqual([]);
});

test("el movimiento se guarda como preferencia del dispositivo", async () => {
  const select = host.ownerDocument.querySelector<HTMLSelectElement>('select[aria-label="Movimiento"]')!;
  await act(async () => {
    select.value = "reduced";
    select.dispatchEvent(new Event("change", { bubbles: true }));
  });
  expect(window.localStorage.getItem(MOTION_KEY)).toBe("reduced");
});
