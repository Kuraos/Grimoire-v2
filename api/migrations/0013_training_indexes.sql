-- Índices de las lecturas de Entrenamiento (docs/tasks/fase-5-entrenamiento.md, 5.7.4), medidos
-- con el seed de 3 años: `GET /training` leía 21 423 filas.

-- Mejor peso de una meta: `ORDER BY weight_g DESC LIMIT 1` se detiene en la primera serie con
-- repeticiones suficientes, en vez de recorrer todas las que califican. Su prefijo `exercise_id`
-- cubre lo que hacía `training_sets_exercise` (la curva, los sucesores entrenados, las claves
-- foráneas de `exercises`), así que ese índice sobra: cada índice es una escritura más por serie.
CREATE INDEX training_sets_exercise_weight ON training_sets (exercise_id, weight_g);
DROP INDEX training_sets_exercise;

-- Hábito sugerido por modalidad: la última sesión que eligió uno, sin recorrer las que no.
CREATE INDEX training_sessions_habit ON training_sessions (kind, local_date)
    WHERE habit_id IS NOT NULL;
