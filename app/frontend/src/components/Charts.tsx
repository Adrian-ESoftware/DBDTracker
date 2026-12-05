import type { HeatmapResponse, KillDistributionBucket, TrendBucket } from "../types";

export function TrendLineChart({
  data,
  metric,
}: {
  data: TrendBucket[];
  metric: "winrate" | "total" | "avg_score";
}) {
  if (!data.length) {
    return <div class="muted" style={{ fontSize: "11px" }}>Sem dados suficientes para o período.</div>;
  }

  const w = 520;
  const h = 140;
  const padX = 24;
  const padY = 16;

  const vals = data.map((d) => {
    if (metric === "total") return d.total;
    if (metric === "avg_score") return d.avg_score;
    const totalWr =
      d.surv_matches + d.killer_matches > 0
        ? ((d.surv_winrate * d.surv_matches + d.killer_winrate * d.killer_matches) /
            (d.surv_matches + d.killer_matches))
        : 0;
    return Math.round(totalWr);
  });

  const maxV = Math.max(1, ...vals);
  const stepX = data.length > 1 ? (w - padX * 2) / (data.length - 1) : 0;

  const points = vals.map((v, i) => {
    const x = padX + i * stepX;
    const y = h - padY - ((v / maxV) * (h - padY * 2));
    return { x, y, v, label: data[i].bucket };
  });

  const pathD = points.map((p, i) => `${i === 0 ? "M" : "L"}${p.x.toFixed(1)},${p.y.toFixed(1)}`).join(" ");
  const areaD =
    points.length > 1
      ? `${pathD} L${points[points.length - 1].x.toFixed(1)},${h - padY} L${points[0].x.toFixed(1)},${h - padY} Z`
      : "";

  return (
    <svg viewBox={`0 0 ${w} ${h}`} style={{ width: "100%", height: "135px", display: "block" }}>
      <line x1={padX} y1={h - padY} x2={w - padX} y2={h - padY} stroke="#2d3644" stroke-width="1" />
      <line x1={padX} y1={padY} x2={w - padX} y2={padY} stroke="#2d3644" stroke-dasharray="3 3" stroke-width="1" />
      {areaD && <path d={areaD} fill="var(--accent-soft)" opacity="0.45" />}
      {points.length > 1 && <path d={pathD} fill="none" stroke="var(--red)" stroke-width="2.2" />}
      {points.map((p, idx) => (
        <circle key={idx} cx={p.x} cy={p.y} r="3" fill="var(--text)" stroke="var(--red)" stroke-width="1.5">
          <title>{`${p.label}: ${p.v}${metric === "winrate" ? "%" : ""}`}</title>
        </circle>
      ))}
      <text x={padX} y={11} fill="#a9b4c4" font-size="9">
        Máx: {metric === "avg_score" ? maxV.toLocaleString("pt-BR") : `${maxV}${metric === "winrate" ? "%" : ""}`}
      </text>
      <text x={padX} y={h - 3} fill="#a9b4c4" font-size="9">
        {data[0]?.bucket}
      </text>
      <text x={w - padX} y={h - 3} fill="#a9b4c4" font-size="9" text-anchor="end">
        {data[data.length - 1]?.bucket}
      </text>
    </svg>
  );
}

export function KillDistributionChart({ buckets }: { buckets: KillDistributionBucket[] }) {
  const maxVal = Math.max(1, ...buckets.map((b) => Math.max(b.killer_matches, b.survivor_matches)));
  return (
    <div style={{ display: "flex", flexDirection: "column", gap: "6px" }}>
      {buckets.map((b) => (
        <div key={b.kills} style={{ display: "grid", gridTemplateColumns: "36px 1fr 75px", gap: "8px", alignItems: "center", fontSize: "11px" }}>
          <b>{b.kills}K</b>
          <div style={{ display: "flex", flexDirection: "column", gap: "3px" }}>
            <div style={{ height: "6px", background: "#1a222e", borderRadius: "4px", overflow: "hidden" }}>
              <div
                style={{
                  width: `${(b.survivor_matches / maxVal) * 100}%`,
                  height: "100%",
                  background: "var(--green)",
                }}
              />
            </div>
            <div style={{ height: "6px", background: "#1a222e", borderRadius: "4px", overflow: "hidden" }}>
              <div
                style={{
                  width: `${(b.killer_matches / maxVal) * 100}%`,
                  height: "100%",
                  background: "var(--red)",
                }}
              />
            </div>
          </div>
          <span class="muted" style={{ fontSize: "10px", textAlign: "right" }}>
            S:{b.survivor_matches} / K:{b.killer_matches}
          </span>
        </div>
      ))}
    </div>
  );
}

export function ActivityHeatmap({ heatmap }: { heatmap: HeatmapResponse | null }) {
  if (!heatmap) return null;
  const days = ["Dom", "Seg", "Ter", "Qua", "Qui", "Sex", "Sáb"];
  const cellMap = new Map<string, { count: number; winrate: number }>();
  let maxCount = 1;
  for (const c of heatmap.by_hour) {
    cellMap.set(`${c.weekday}-${c.hour}`, { count: c.count, winrate: c.winrate });
    if (c.count > maxCount) maxCount = c.count;
  }

  return (
    <div>
      <div class="heatmap-grid" style={{ marginBottom: "4px" }}>
        <span />
        {Array.from({ length: 24 }, (_, h) => (
          <span key={h} style={{ fontSize: "8px", color: "var(--muted)", textAlign: "center" }}>
            {h % 6 === 0 ? `${h}h` : ""}
          </span>
        ))}
      </div>
      {days.map((label, wd) => (
        <div key={wd} class="heatmap-grid" style={{ marginBottom: "2px" }}>
          <span style={{ fontSize: "9.5px", color: "var(--muted)", fontWeight: 700 }}>{label}</span>
          {Array.from({ length: 24 }, (_, hr) => {
            const cell = cellMap.get(`${wd}-${hr}`);
            const ratio = cell ? cell.count / maxCount : 0;
            const bg = !cell
              ? "#131821"
              : ratio > 0.65
                ? "var(--red)"
                : ratio > 0.3
                  ? "#b83232"
                  : "#5a2227";
            return (
              <div
                key={hr}
                class="heatmap-cell"
                style={{ background: bg }}
                title={
                  cell
                    ? `${label} ${hr}h: ${cell.count} partida(s) (${cell.winrate}% WR)`
                    : `${label} ${hr}h: 0 partidas`
                }
              />
            );
          })}
        </div>
      ))}
    </div>
  );
}
