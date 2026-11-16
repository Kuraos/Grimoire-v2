import { useState } from "react";
import { IconDeviceFloppy } from "@tabler/icons-react";
import { Modal, Field } from "../ui/Modal";
import { MAX_NAME_CHARS, userActions } from "../../api/user";
import { useApp } from "../../context";
import { setPref, useMotionPref, type MotionPref } from "../../motion-pref";

const MOTION_OPTIONS: { value: MotionPref; label: string }[] = [
  { value: "system", label: "Seguir al sistema" },
  { value: "full", label: "Siempre" },
  { value: "reduced", label: "Reducido" },
];

/**
 * Port de `SettingsModal` de la v1 (fase-5-ajustes.md). Sin ruta del vault (el diario ya no
 * exporta), sin copias locales (el respaldo vive fuera del dispositivo, decisión A) y sin
 * actualizador (la APK se instala con adb). Gana el nombre: en el teléfono la `TopBar` no lo muestra.
 */
export function SettingsModal({ onClose }: { onClose: () => void }) {
  const { user } = useApp();
  const motionPref = useMotionPref();
  const [name, setName] = useState(user?.name ?? "");
  const trimmed = name.trim();
  const valid = trimmed.length > 0 && [...trimmed].length <= MAX_NAME_CHARS;

  const save = () => {
    if (!valid) return;
    if (trimmed !== user?.name) userActions.rename(trimmed);
    onClose();
  };

  return (
    <Modal title="Ajustes" onClose={onClose}>
      <Field label="Nombre">
        <input
          className="input"
          value={name}
          maxLength={MAX_NAME_CHARS + 10}
          onChange={(e) => setName(e.target.value)}
          onKeyDown={(e) => { if (e.key === "Enter") save(); }}
        />
      </Field>
      {!valid && (
        <p className="text-xs text-[var(--danger)]">
          {trimmed ? `Máximo ${MAX_NAME_CHARS} caracteres.` : "El nombre no puede estar vacío."}
        </p>
      )}
      <div className="mt-3 flex justify-end">
        <button className="btn btn-primary" onClick={save} disabled={!valid}>
          <IconDeviceFloppy size={13} /> Guardar nombre
        </button>
      </div>

      <div className="mt-5 border-t border-[var(--gr-edge)] pt-4">
        <h3 className="gr-title-card mb-1">Movimiento</h3>
        <p className="mb-3 text-xs text-[var(--text-muted)]">
          «Seguir al sistema» obedece a «Quitar animaciones» de Android, o a Efectos de animación
          de Windows, que suelen venir apagados por rendimiento. «Siempre» anima Grimoire aunque lo estén.
        </p>
        <select
          className="input w-auto"
          aria-label="Movimiento"
          value={motionPref}
          onChange={(e) => setPref(e.target.value as MotionPref)}
        >
          {MOTION_OPTIONS.map((o) => <option key={o.value} value={o.value}>{o.label}</option>)}
        </select>
      </div>

      <div className="mt-5 border-t border-[var(--gr-edge)] pt-4">
        <h3 className="gr-title-card mb-1">Respaldo de datos</h3>
        <p className="text-xs text-[var(--text-muted)]">
          Tus datos viven en el servidor, no en este dispositivo. Se exportan cada día a un
          repositorio privado, y la base guarda además los últimos 7 días para volver a cualquier
          minuto de ellos. Aquí no hay nada que hacer.
        </p>
      </div>

      <div className="mt-4 flex justify-end">
        <button className="btn" onClick={onClose}>Cerrar</button>
      </div>
    </Modal>
  );
}
