import { useEffect, useState } from "react";
import { Route, Routes, useLocation } from "react-router-dom";
import { motion } from "motion/react";
import { App as CapApp } from "@capacitor/app";
import { Sidebar } from "./components/layout/Sidebar";
import { BottomNav } from "./components/layout/BottomNav";
import { TopBar } from "./components/layout/TopBar";
import { CommandPalette } from "./components/layout/CommandPalette";
import { PomodoroIsland } from "./components/layout/PomodoroIsland";
import { ErrorBoundary } from "./components/layout/ErrorBoundary";
import { PageHeader } from "./components/layout/PageHeader";
import { useIsDesktop } from "./hooks/useMediaQuery";
import { motionTokens } from "./theme-tokens";
import Habits from "./pages/Habits";
import Tasks from "./pages/Tasks";
import Pomodoro from "./pages/Pomodoro";
import Diary from "./pages/Diary";
import Achievements from "./pages/Achievements";
import Stats from "./pages/Stats";
import WeeklyReview from "./pages/WeeklyReview";
import Calendar from "./pages/Calendar";
import Training from "./pages/Training";
import { SettingsModal } from "./components/layout/SettingsModal";
import { userActions } from "./api/user";
import Home from "./pages/Home";
import { SyncNoticeHost } from "./syncNotice";
import { usePomodoroClock, usePomodoroCtx, type PomodoroState } from "./pomodoro-context";
import { TaskReminders } from "./reminders";
import { useApp } from "./context";
import { ConfirmHost } from "./confirm";
import { ToastAchievement } from "./components/layout/ToastAchievement";
import { LevelUpOverlay } from "./components/layout/LevelUpOverlay";

/* Entrada de cada vista, como en la v1: solo opacidad, sin transform (ver Modal.tsx). */
function viewEnter() {
  const t = motionTokens();
  return {
    hidden: { opacity: 0 },
    show: { opacity: 1, transition: { duration: t.state, staggerChildren: 0.04 } },
  };
}

/** Vista que todavía no se porta: deja la ruta navegable. */
function Pendiente({ titulo }: { titulo: string }) {
  return (
    <PageHeader title={titulo} context="se porta en una fase siguiente" />
  );
}

const PENDIENTES: [string, string][] = [
  ["/erario", "Erario"],
];

/** La isla muestra el tiempo: lee el reloj aquí dentro, para que el segundo redibuje la isla y no
 *  `App` con todas sus rutas. */
function ClockedIsland({ pomo }: { pomo: PomodoroState }) {
  const clock = usePomodoroClock();
  return clock && <PomodoroIsland pomo={{ ...pomo, ...clock }} />;
}

export default function App() {
  const location = useLocation();
  const desktop = useIsDesktop();
  const { user, toasts, dismissToast, levelUp, dismissLevelUp } = useApp();
  const pomo = usePomodoroCtx();
  const [ajustes, setAjustes] = useState(false);
  const abrirAjustes = () => setAjustes(true);

  // Atrás de Android: primero cierra la hoja o el modal abierto, después navega.
  useEffect(() => {
    const handle = CapApp.addListener("backButton", ({ canGoBack }) => {
      // el fondo de todo diálogo (Overlay) cierra al tocarlo: se reutiliza ese camino
      const overlay = document.querySelector<HTMLElement>("[data-overlay]");
      if (overlay) overlay.click();
      else if (canGoBack) window.history.back();
      else CapApp.exitApp();
    });
    return () => { handle.then((h) => h.remove()); };
  }, []);

  /* Espacio arranca y detiene el Pomodoro (v1), salvo que el foco esté en algo que Espacio ya
     activa —un campo, un botón— o haya un diálogo abierto (`data-overlay`). */
  useEffect(() => {
    if (!pomo) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.code !== "Space" || e.repeat) return;
      const el = e.target as HTMLElement | null;
      if (!el) return;
      const typing = ["INPUT", "TEXTAREA", "SELECT"].includes(el.tagName) || el.isContentEditable;
      const activable = el.closest?.("button, a[href], summary, [role='button'], [role='checkbox'], [role='switch']");
      if (typing || activable || document.querySelector("[data-overlay]")) return;
      e.preventDefault();
      if (pomo.running) pomo.pause();
      else pomo.start();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [pomo]);

  return (
    <div className="gr-cielo flex h-dvh overflow-hidden">
      <div className="hidden lg:flex"><Sidebar /></div>
      <div className="flex flex-1 flex-col overflow-hidden">
        {/* El borde superior (barra de estado, cámara) se pinta del color del cromo */}
        <div style={{ paddingTop: "env(safe-area-inset-top)", background: "var(--gr-chrome)" }}>
          <TopBar user={user} onRename={async (name) => userActions.rename(name)} onOpenSettings={abrirAjustes} />
          <SyncNoticeHost />
        </div>
        <main className="flex-1 overflow-y-auto p-4 pb-[calc(4.5rem+env(safe-area-inset-bottom))] lg:pb-4">
          <ErrorBoundary key={location.pathname} scope={location.pathname}>
            <motion.div key={location.pathname} initial="hidden" animate="show" variants={viewEnter()}>
              <Routes>
                {PENDIENTES.map(([path, titulo]) => (
                  <Route key={path} path={path} element={<Pendiente titulo={titulo} />} />
                ))}
                <Route path="/" element={<Home />} />
                <Route path="/habitos" element={<Habits />} />
                <Route path="/tareas" element={<Tasks />} />
                <Route path="/pomodoro" element={<Pomodoro />} />
                <Route path="/diario" element={<Diary />} />
                <Route path="/calendario" element={<Calendar />} />
                <Route path="/entrenamiento" element={<Training />} />
                <Route path="/logros" element={<Achievements />} />
                <Route path="/estadisticas" element={<Stats />} />
                <Route path="/revision" element={<WeeklyReview />} />
              </Routes>
            </motion.div>
          </ErrorBoundary>
        </main>
      </div>
      <BottomNav onOpenSettings={abrirAjustes} />
      <TaskReminders />
      {/* Solo con teclado físico: en teléfono no se muestra ni se reemplaza */}
      {pomo && <ClockedIsland pomo={pomo} />}
      {desktop && pomo && <CommandPalette pomo={pomo} />}
      <ToastAchievement toasts={toasts} dismissToast={dismissToast} />
      <LevelUpOverlay levelUp={levelUp} dismissLevelUp={dismissLevelUp} />
      {ajustes && <SettingsModal onClose={() => setAjustes(false)} />}
      <ConfirmHost />
    </div>
  );
}
