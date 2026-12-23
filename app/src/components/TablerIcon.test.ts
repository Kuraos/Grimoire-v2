import { expect, test } from "vitest";
import catalog from "../../../api/migrations/0003_achievements.sql?raw";
import quests from "../../../api/crates/domain/src/quests.rs?raw";
import { REGISTRY } from "./TablerIcon";

// Uno que falte no rompe nada: sale una estrella, y así llegaron siete (fila 96).
test("todo ícono de un logro o una misión está en el registro", () => {
  const achievements = [...catalog.matchAll(/\.', '([a-z0-9-]+)', '(?:common|rare|epic|legendary)'/g)];
  const templates = [...quests.matchAll(/"([a-z0-9-]+)",\s+\d+,\s+\)/g)];
  expect(achievements).toHaveLength(34);
  expect(templates).toHaveLength(9);
  const missing = [...achievements, ...templates].map((m) => m[1]).filter((name) => !(name in REGISTRY));
  expect([...new Set(missing)]).toEqual([]);
});
