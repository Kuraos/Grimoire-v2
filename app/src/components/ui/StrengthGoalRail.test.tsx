import { renderToStaticMarkup } from "react-dom/server";
import { expect, test } from "vitest";
import { StrengthGoalRail } from "./StrengthGoalRail";
import type { StrengthGoal } from "../../types";

// `meter` vuelve presentacionales a sus hijos: TalkBack no leía «Retirar» (5.8.7)
test("el medidor es solo el anillo, sin el botón dentro", () => {
  const goal = {
    id: "m", exercise_id: "a", target_weight_g: 80_000, target_reps: 1, deadline: null, achieved_at: null, best_weight_g: 40_000,
  } as StrengthGoal;
  const html = renderToStaticMarkup(<StrengthGoalRail goal={goal} unit="kg" exerciseName="Press" onDelete={() => {}} />);
  const meter = html.slice(html.indexOf('role="meter"'));
  expect(html).toContain("Retirar");
  expect(meter.slice(0, meter.indexOf("</div>"))).toContain("<svg");
  expect(meter.indexOf("</div>")).toBeLessThan(meter.indexOf("Press ·"));
});
