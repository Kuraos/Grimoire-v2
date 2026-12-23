import { useMemo } from "react";
import { Bar, BarChart, BarXAxis, ChartTooltip, Grid, YAxis } from "../bklit";
import { useIsDesktop } from "../../hooks/useMediaQuery";
import { formatMoney, MONTHS_ES } from "../../utils";
import { ChartEmpty, ChartLegend, fixedHeight, MARGIN } from "./kit";

/**
 * Gasto por partida, mes a mes. Barras apiladas: la altura total es el mes y
 * cada tramo su partida, así se ve de una vez si el mes creció y por dónde.
 *
 * Los colores vienen de cada partida (paleta de datos de theme.css). El gasto
 * sin partida es un tramo más: sin él la altura no sería el mes (fila 89).
 */
export function CategoryTrend({ months, series }: {
  /** "2026-08", en orden */
  months: string[];
  /** un total por mes */
  series: { name: string; color: string; totals: number[] }[];
}) {
  // a 44 px, seis meses no caben en el teléfono y las barras se tocan
  const desktop = useIsDesktop();
  const rows = useMemo(
    () => months.map((m, k) => ({
      month: MONTHS_ES[Number(m.slice(5)) - 1].slice(0, 3),
      ...Object.fromEntries(series.map((s, i) => [`c${i}`, s.totals[k]])),
    })),
    [months, series],
  );

  if (!series.length) return <ChartEmpty>Todavía no hay gasto que comparar.</ChartEmpty>;

  return (
    <>
      <BarChart data={rows} xDataKey="month" stacked margin={{ ...MARGIN, left: 54 }} barWidth={desktop ? 44 : 26} {...fixedHeight(230)}>
        <Grid horizontal numTicksRows={4} />
        {series.map((s, i) => <Bar key={i} dataKey={`c${i}`} fill={s.color} lineCap="butt" />)}
        <YAxis numTicks={4} formatValue={(v) => (v >= 1_000_000 ? `${v / 1_000_000}M` : v >= 1000 ? `${Math.round(v / 1000)}k` : String(v))} />
        <BarXAxis showAllLabels />
        <ChartTooltip
          rows={(p: Record<string, unknown>) =>
            series
              .map((s, i) => ({ color: s.color, label: s.name, minor: p[`c${i}`] as number }))
              .filter((r) => r.minor > 0)
              .map(({ minor, ...r }) => ({ ...r, value: formatMoney(minor) }))}
        />
      </BarChart>
      <ChartLegend inset={54} items={series.map((s) => ({ label: s.name, color: s.color }))} />
    </>
  );
}
