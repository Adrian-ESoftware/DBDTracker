import { useState } from "preact/hooks";
import { api } from "../api";
import { TrendLineChart } from "../components/Charts";
import type {
  CollectorStatus,
  OfficialSectionRow,
  OverviewStats,
  SessionStats,
  TopCharacterRow,
  TrendBucket,
} from "../types";
import { fmtDur, fmtNum } from "../utils/wiki";

interface Props {
  overview: OverviewStats | null;
  session: SessionStats | null;
  sections: OfficialSectionRow[];
  topChars: TopCharacterRow[];
  trends: TrendBucket[];
  period: "all-time" | "30-days";
  collector: CollectorStatus;
  onPeriodChange: (p: "all-time" | "30-days") => void;
}

const SECTION_LABELS: Record<string, string> = {
  totalMatchesPlayed: "Partidas",
  totalHoursPlayed: "Horas",
  escapeRate: "Taxa de Fuga",
  matchesEscaped: "Fugas",
  avgKillRate: "Taxa de Kill",
  totalKills: "Abates",
  totalHooks: "Ganchos",
  avgHooks: "Média Ganchos",
  survivorChasesWon: "Perseguições",
  totalChasesWon: "Perseguições",
  survivorSuccessfullyHealed: "Curas",
  avgBPEarnedPerMatch: "Média BP",
  bpEarnedThroughMatch: "Total BP",
};

export function StatusPage({
  overview,
  session,
  sections,
  topChars,
  trends,
  period,
  collector,
  onPeriodChange,
}: Props) {
  const [loginBusy, setLoginBusy] = useState(false);
  const [loginErr, setLoginErr] = useState<string | null>(null);

  const handleShowLogin = async () => {
    setLoginBusy(true);
    setLoginErr(null);
    try {
      await api.showLogin();
    } catch (e: any) {
      setLoginErr(String(e));
    } finally {
      setLoginBusy(false);
    }
  };
  const findSection = (role: string) =>
    sections.find((s) => s.section === "regular-trials" && s.period === period && s.role === role) ||
    sections.find((s) => s.section === "overview" && s.period === period && s.role === role) ||
    sections.find((s) => s.role === role);

  const findTopChar = (role: string) =>
    topChars.find((t) => t.section === "regular-trials" && t.period === period && t.role === role) ||
    topChars.find((t) => t.role === role);

  const renderSection = (title: string, role: string) => {
    const row = findSection(role);
    const values = row?.values || {};
    const keys =
      role === "survivors"
        ? ["totalMatchesPlayed", "totalHoursPlayed", "escapeRate", "matchesEscaped", "survivorChasesWon", "survivorSuccessfullyHealed"]
        : role === "killers"
          ? ["totalMatchesPlayed", "totalHoursPlayed", "avgKillRate", "totalKills", "totalHooks", "totalChasesWon"]
          : ["totalMatchesPlayed", "totalHoursPlayed", "bpEarnedThroughMatch", "avgBPEarnedPerMatch"];

    const entries = keys.filter((k) => typeof values[k] === "number");
    return (
      <div class="card">
        <h3>{title}</h3>
        {entries.length ? (
          entries.map((k) => {
            const v = values[k];
            const fmtV =
              k === "escapeRate" || k === "avgKillRate"
                ? `${Math.round(v * 100)}%`
                : k === "totalHoursPlayed"
                  ? `${Math.round(v * 10) / 10}h`
                  : Number.isInteger(v)
                    ? fmtNum(v)
                    : Math.round(v * 100) / 100;
            return (
              <div class="metric" key={k}>
                <span class="muted">{SECTION_LABELS[k] || k}</span>
                <b>{fmtV}</b>
              </div>
            );
          })
        ) : (
          <small class="muted">Sem dados.</small>
        )}
      </div>
    );
  };

  const renderTopChar = (role: "survivor" | "killer") => {
    const row = findTopChar(role);
    const label = role === "survivor" ? "Survivor" : "Killer";
    const entries = Object.entries(row?.values || {});
    return (
      <div class="card">
        <h3>{row ? `Top ${label} / ${row.character}` : `Top ${label}`}</h3>
        <div style={{ position: "relative", zIndex: 1 }}>
          {entries.length ? (
            entries.map(([k, v]) => (
              <div class="metric" key={k}>
                <span class="muted">{k}</span>
                <b>{String(v)}</b>
              </div>
            ))
          ) : (
            <small class="muted">Sem dados.</small>
          )}
        </div>
        {row?.image && <img class="character-art" src={row.image} alt={row.character} />}
      </div>
    );
  };

  const streakBadge =
    session && session.current_streak_count > 0
      ? session.current_streak_type === "win"
        ? `🔥 ${session.current_streak_count}V seguidas`
        : session.current_streak_type === "loss"
          ? `❄️ ${session.current_streak_count}D seguidas`
          : `${session.current_streak_count}E`
      : "Sem sequência";

  return (
    <div>
      <div class="grid-2">
        <div class="card">
          <span class="card-label">Partidas salvas</span>
          <strong class="card-val">{fmtNum(overview?.total_matches)}</strong>
        </div>
        <div class="card">
          <span class="card-label">Winrate Survivor</span>
          <strong class="card-val good">
            {overview?.survivor_winrate ?? 0}%{" "}
            <span class="muted" style={{ fontSize: "11px", fontWeight: 500 }}>
              ({overview?.survivor_stats || "0V-0E-0D"})
            </span>
          </strong>
        </div>
        <div class="card">
          <span class="card-label">Winrate Killer</span>
          <strong class="card-val">
            {overview?.killer_winrate ?? 0}%{" "}
            <span class="muted" style={{ fontSize: "11px", fontWeight: 500 }}>
              ({overview?.killer_stats || "0V-0E-0D"})
            </span>
          </strong>
        </div>
        <div class="card">
          <span class="card-label">Score médio / Tempo total</span>
          <strong class="card-val" style={{ fontSize: "18px" }}>
            {fmtNum(overview?.average_score)}{" "}
            <span class="muted" style={{ fontSize: "11px", fontWeight: 500 }}>
              • {fmtDur(overview?.total_duration_sec)}
            </span>
          </strong>
        </div>
      </div>

      {session && (
        <div class="card" style={{ marginTop: "10px", borderColor: "var(--accent-soft)" }}>
          <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", marginBottom: "6px" }}>
            <h3 style={{ margin: 0 }}>Sessão Recente (Últimas 24h)</h3>
            <span class="bar-badge" style={{ borderColor: "var(--red)", color: "#fff" }}>
              {streakBadge} • Recorde: {session.best_win_streak}V
            </span>
          </div>
          <div class="grid-4">
            <div>
              <div class="card-label">Partidas</div>
              <b>{session.total_matches}</b>
            </div>
            <div>
              <div class="card-label">Placar</div>
              <b>{`${session.wins}V-${session.draws}E-${session.losses}D`}</b>
            </div>
            <div>
              <div class="card-label">BP Hoje</div>
              <b>{fmtNum(session.total_bp)}</b>
            </div>
            <div>
              <div class="card-label">Tempo</div>
              <b>{fmtDur(session.total_duration_sec)}</b>
            </div>
          </div>
        </div>
      )}

      <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", margin: "14px 2px 8px" }}>
        <h2 style={{ margin: 0 }}>Overview Global (Oficial)</h2>
        <div class="pill-group">
          <button class={`pill-btn${period === "all-time" ? " active" : ""}`} onClick={() => onPeriodChange("all-time")}>
            Geral
          </button>
          <button class={`pill-btn${period === "30-days" ? " active" : ""}`} onClick={() => onPeriodChange("30-days")}>
            30 Dias
          </button>
        </div>
      </div>

      <div class="grid-3">
        {renderSection("Geral", "general")}
        {renderSection("Survivor", "survivors")}
        {renderSection("Killer", "killers")}
      </div>

      <h2>Regular Trials / Destaques</h2>
      <div class="grid-2">
        {renderTopChar("survivor")}
        {renderTopChar("killer")}
      </div>

      <h2>Tendência Recente (Winrate)</h2>
      <div class="card">
        <TrendLineChart data={trends.slice(-14)} metric="winrate" />
      </div>

      <div style={{ display: "flex", gap: "8px", marginTop: "12px", flexWrap: "wrap" }}>
        {!collector.loggedIn ? (
          <>
            <button class="primary" style={{ flex: 1 }} disabled={loginBusy} onClick={handleShowLogin}>
              {loginBusy ? "Abrindo login..." : "Fazer login BHVR"}
            </button>
            <button style={{ flex: 1 }} onClick={() => api.finishLogin()}>
              Concluir login
            </button>
          </>
        ) : (
          <button class="primary" style={{ flex: 1 }} onClick={() => api.collectNow()}>
            Atualizar agora
          </button>
        )}
      </div>
      {loginErr && (
        <div class="loss" style={{ fontSize: "11px", marginTop: "6px" }}>
          Erro ao abrir login: {loginErr}
        </div>
      )}
    </div>
  );
}
