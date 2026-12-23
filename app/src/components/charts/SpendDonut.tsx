import { formatMoney } from "../../utils";

/**
 * El reparto del gasto del mes, en anillo.
 *
 * Va en los colores de las partidas y **ningún dorado**: es la regla del
 * módulo. El dinero que sale no es mérito, y un anillo con un sector de oro
 * habría premiado gastar mucho en algo.
 *
 * Anillo y no tarta porque el hueco del centro sirve: ahí va el total, que es
 * la cifra que se busca antes que cualquier porcentaje.
 *
 * De la v1 (`pages/Erario.tsx`), movido aquí. Recibe solo gastos.
 */
export function SpendDonut({ rows, total }: {
  rows: { key: string; name: string; color: string; total_minor: number }[];
  total: number;
}) {
  const spent = rows.filter((r) => r.total_minor > 0);
  if (spent.length === 0 || total <= 0) return null;

  const R = 46;
  const W = 14;
  const C = 2 * Math.PI * R;
  let offset = 0;
  const label = formatMoney(total);
  // el hueco mide 78: desde el millón, a 15 el total pisaba el anillo
  const size = Math.min(15, 116 / label.length);

  return (
    <div className="flex items-center gap-4">
      <svg width="124" height="124" viewBox="0 0 124 124" fill="none" className="shrink-0"
           role="img" aria-label={`Gasto del mes por partida: ${label}`}>
        {spent.map((r) => {
          const dash = (r.total_minor / total) * C;
          const el = (
            <circle
              key={r.key}
              cx="62" cy="62" r={R}
              stroke={r.color} strokeWidth={W}
              strokeDasharray={`${dash} ${C - dash}`}
              strokeDashoffset={-offset}
              transform="rotate(-90 62 62)"
            />
          );
          offset += dash;
          return el;
        })}
        <circle cx="62" cy="62" r={R - W / 2} stroke="var(--gr-edge)" strokeWidth="1" />
        <circle cx="62" cy="62" r={R + W / 2} stroke="var(--gr-edge)" strokeWidth="1" />
        <text x="62" y="60" textAnchor="middle" fontFamily="Inter, sans-serif" fontSize={size}
              fontWeight="600" fill="var(--gr-ink-bright)">
          {label}
        </text>
        <text x="62" y="74" textAnchor="middle" fontFamily="Inter, sans-serif" fontSize="9"
              fontWeight="600" letterSpacing="1.2" fill="var(--gr-ink-faint)">
          GASTADO
        </text>
      </svg>
      <div className="min-w-0 space-y-1">
        {spent.slice(0, 7).map((r) => (
          <div key={r.key} className="flex items-baseline gap-2 text-xs">
            <span className="h-2 w-2 shrink-0 rounded-full" style={{ background: r.color }} />
            <span className="truncate text-[var(--text-muted)]">{r.name}</span>
            <span className="ml-auto tabular text-[var(--text-body)]">
              {Math.round((r.total_minor / total) * 100)}%
            </span>
          </div>
        ))}
      </div>
    </div>
  );
}
