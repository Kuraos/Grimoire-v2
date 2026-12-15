-- Misiones (docs/tasks/fase-5-misiones.md, 5.5.2). Aditiva.

-- Lo único que se guarda de una misión es su reclamo (decisión 1): las plantillas son constantes
-- del dominio (`quests::TEMPLATES`) y el progreso se calcula al leer. La clave primaria hace
-- imposible reclamar dos veces el mismo periodo. El XP es una fila de `xp_log` con
-- `mark_id` = `quest:<template_key>:<period_key>`.
CREATE TABLE quest_claims (
    template_key TEXT NOT NULL,
    period_key   TEXT NOT NULL,
    claimed_at   TEXT NOT NULL,
    PRIMARY KEY (template_key, period_key)
);
