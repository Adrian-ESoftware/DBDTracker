import { useEffect, useState } from "preact/hooks";
import { api } from "../api";
import { ActivityHeatmap, KillDistributionChart, TrendLineChart } from "../components/Charts";
import type {
  AssetCatalog,
  BuildStats,
  HeatmapResponse,
  KillDistributionBucket,
  MatchupStats,
  TrendBucket,
} from "../types";
import { displayWikiName, fmtDur, fmtNum, resolveAssetImage, type WikiIndex } from "../utils/wiki";

interface Props {
  wikiIndex: WikiIndex;
  assets: AssetCatalog | null;
  onOpenWiki: (kind: string, id: string) => void;
}

export function AnalyticsPage({ wikiIndex, assets, onOpenWiki }: Props) {
  const [granularity, setGranularity] = useState<"day" | "week" | "month">("day");
  const [days, setDays] = useState<number | undefined>(90);
  const [chartMetric, setChartMetric] = useState<"winrate" | "total" | "avg_score">("winrate");
  const [trends, setTrends] = useState<TrendBucket[]>([]);
  const [killDist, setKillDist] = useState<KillDistributionBucket[]>([]);
  const [heatmap, setHeatmap] = useState<HeatmapResponse | null>(null);
  const [buildRole, setBuildRole] = useState<"all" | "survivor" | "killer">("all");
  const [builds, setBuilds] = useState<BuildStats[]>([]);
  const [matchupMode, setMatchupMode] = useState<"killer_x_map" | "char_x_killer">("killer_x_map");
  const [matchups, setMatchups] = useState<MatchupStats[]>([]);

  useEffect(() => {
    api.getTrends(granularity, days).then(setTrends).catch(() => {});
  }, [granularity, days]);

  useEffect(() => {
    api.getKillDistribution().then(setKillDist).catch(() => {});
    api.getActivityHeatmap(180).then(setHeatmap).catch(() => {});
  }, []);

  useEffect(() => {
    api.getBuilds(buildRole, 2).then(setBuilds).catch(() => {});
  }, [buildRole]);

  useEffect(() => {
    api.getMatchups(matchupMode, 2).then(setMatchups).catch(() => {});
  }, [matchupMode]);

  return (
    <div>
      <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", flexWrap: "wrap", gap: "6px", marginBottom: "8px" }}>
        <h2 style={{ margin: 0 }}>Evolução Temporal</h2>
        <div style={{ display: "flex", gap: "5px", flexWrap: "wrap" }}>
          <div class="pill-group">
            <button class={`pill-btn${chartMetric === "winrate" ? " active" : ""}`} onClick={() => setChartMetric("winrate")}>WR%</button>
            <button class={`pill-btn${chartMetric === "total" ? " active" : ""}`} onClick={() => setChartMetric("total")}>Partidas</button>
            <button class={`pill-btn${chartMetric === "avg_score" ? " active" : ""}`} onClick={() => setChartMetric("avg_score")}>BP</button>
          </div>
          <div class="pill-group">
            <button class={`pill-btn${granularity === "day" ? " active" : ""}`} onClick={() => setGranularity("day")}>Dia</button>
            <button class={`pill-btn${granularity === "week" ? " active" : ""}`} onClick={() => setGranularity("week")}>Semana</button>
            <button class={`pill-btn${granularity === "month" ? " active" : ""}`} onClick={() => setGranularity("month")}>Mês</button>
          </div>
          <div class="pill-group">
            <button class={`pill-btn${days === 30 ? " active" : ""}`} onClick={() => setDays(30)}>30d</button>
            <button class={`pill-btn${days === 90 ? " active" : ""}`} onClick={() => setDays(90)}>90d</button>
            <button class={`pill-btn${days === undefined ? " active" : ""}`} onClick={() => setDays(undefined)}>Tudo</button>
          </div>
        </div>
      </div>
      <div class="card">
        <TrendLineChart data={trends} metric={chartMetric} />
      </div>

      <div class="grid-2" style={{ marginTop: "12px" }}>
        <div class="card">
          <h3>Distribuição de Abates (S: Verde / K: Vermelho)</h3>
          <KillDistributionChart buckets={killDist} />
        </div>
        <div class="card">
          <h3>Heatmap de Atividade (Dia × Hora)</h3>
          <ActivityHeatmap heatmap={heatmap} />
        </div>
      </div>

      <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", marginTop: "14px", marginBottom: "8px" }}>
        <h2 style={{ margin: 0 }}>Top Builds (Combos de Perks)</h2>
        <div class="pill-group">
          <button class={`pill-btn${buildRole === "all" ? " active" : ""}`} onClick={() => setBuildRole("all")}>Todos</button>
          <button class={`pill-btn${buildRole === "survivor" ? " active" : ""}`} onClick={() => setBuildRole("survivor")}>Survivor</button>
          <button class={`pill-btn${buildRole === "killer" ? " active" : ""}`} onClick={() => setBuildRole("killer")}>Killer</button>
        </div>
      </div>

      <div style={{ display: "grid", gap: "7px" }}>
        {builds.length === 0 && <div class="muted" style={{ fontSize: "11.5px" }}>Nenhuma build repetida (mín. 2 partidas).</div>}
        {builds.slice(0, 12).map((b, idx) => (
          <div key={idx} class="card" style={{ display: "flex", justifyContent: "space-between", alignItems: "center", gap: "10px", flexWrap: "wrap" }}>
            <div class="perk-icons" style={{ marginTop: 0 }}>
              {b.perks.map((p, i) => {
                const img = resolveAssetImage(wikiIndex, assets, "perk", p);
                const label = displayWikiName(wikiIndex, "perk", p);
                return img ? (
                  <img key={i} class="perk-icon" src={img} title={label} onClick={() => onOpenWiki("perk", p)} />
                ) : (
                  <div key={i} class="perk-icon-fallback" title={label} onClick={() => onOpenWiki("perk", p)}>
                    {label.slice(0, 3).toUpperCase()}
                  </div>
                );
              })}
            </div>
            <div style={{ display: "flex", gap: "6px", flexWrap: "wrap", alignItems: "center" }}>
              <span class="bar-badge">{b.role.toUpperCase()}</span>
              <span class="bar-badge">{b.count}p</span>
              <span class={`bar-badge ${b.winrate >= 50 ? "good" : ""}`}>{b.winrate}% WR</span>
              <span class="bar-badge">{fmtNum(b.avg_score)} BP</span>
            </div>
          </div>
        ))}
      </div>

      <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", marginTop: "14px", marginBottom: "8px" }}>
        <h2 style={{ margin: 0 }}>Matchups</h2>
        <div class="pill-group">
          <button class={`pill-btn${matchupMode === "killer_x_map" ? " active" : ""}`} onClick={() => setMatchupMode("killer_x_map")}>
            Killer × Mapa
          </button>
          <button class={`pill-btn${matchupMode === "char_x_killer" ? " active" : ""}`} onClick={() => setMatchupMode("char_x_killer")}>
            Seu Surv × Killer
          </button>
        </div>
      </div>

      <div class="card">
        {matchups.slice(0, 20).map((mu, i) => (
          <div key={i} class="metric">
            <span>
              <b>{mu.primary}</b> <span class="muted">×</span> {mu.secondary}
            </span>
            <span style={{ display: "flex", gap: "6px", alignItems: "center" }}>
              <span class="bar-badge">{mu.count}p</span>
              <span class="bar-badge">{mu.winrate}% WR</span>
              <span class="muted" style={{ fontSize: "10.5px" }}>{fmtDur(mu.avg_duration_sec)}</span>
            </span>
          </div>
        ))}
        {matchups.length === 0 && <div class="muted" style={{ fontSize: "11.5px" }}>Sem matchups repetidos suficientes.</div>}
      </div>
    </div>
  );
}
