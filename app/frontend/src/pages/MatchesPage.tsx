import { useEffect, useState } from "preact/hooks";
import { api } from "../api";
import { MatchCard } from "../components/MatchCard";
import type { AssetCatalog, FilterFacets, MatchPage, MatchQuery } from "../types";
import { fmtDur, fmtNum, type WikiIndex } from "../utils/wiki";

interface Props {
  wikiIndex: WikiIndex;
  assets: AssetCatalog | null;
  externalSearch: string | null;
  onClearExternalSearch: () => void;
  onOpenWiki: (kind: string, id: string) => void;
  refreshTick: number;
}

function isoDaysAgo(days: number): string {
  const d = new Date();
  d.setDate(d.getDate() - days);
  return d.toISOString().slice(0, 10);
}

export function MatchesPage({
  wikiIndex,
  assets,
  externalSearch,
  onClearExternalSearch,
  onOpenWiki,
  refreshTick,
}: Props) {
  const [query, setQuery] = useState<MatchQuery>({
    limit: 30,
    offset: 0,
    sort_by: "played_at_desc",
    game_type: "all",
  });
  const [searchInput, setSearchInput] = useState("");
  const [page, setPage] = useState<MatchPage | null>(null);
  const [facets, setFacets] = useState<FilterFacets | null>(null);
  const [showAdvanced, setShowAdvanced] = useState(false);

  useEffect(() => {
    api.getFilterFacets().then(setFacets).catch(() => {});
  }, [refreshTick]);

  useEffect(() => {
    if (externalSearch != null && externalSearch !== "") {
      setSearchInput(externalSearch);
      setQuery((prev) => ({ ...prev, search: externalSearch, offset: 0 }));
      onClearExternalSearch();
    }
  }, [externalSearch]);

  useEffect(() => {
    const t = setTimeout(() => {
      setQuery((prev) => ({ ...prev, search: searchInput.trim() || null, offset: 0 }));
    }, 120);
    return () => clearTimeout(t);
  }, [searchInput]);

  useEffect(() => {
    api.queryMatches(query).then(setPage).catch(() => {});
  }, [query, refreshTick]);

  const applyPreset = (days: number | null) => {
    if (days === null) {
      setQuery({ ...query, date_from: null, date_to: null, offset: 0 });
    } else if (days === 0) {
      const today = new Date().toISOString().slice(0, 10);
      setQuery({ ...query, date_from: today, date_to: today, offset: 0 });
    } else {
      setQuery({ ...query, date_from: isoDaysAgo(days), date_to: null, offset: 0 });
    }
  };

  const resetAll = () => {
    setSearchInput("");
    setQuery({ limit: 30, offset: 0, sort_by: "played_at_desc", game_type: "all" });
  };

  const summary = page?.summary;

  return (
    <div>
      <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", flexWrap: "wrap", gap: "6px", marginBottom: "8px" }}>
        <h2 style={{ margin: 0 }}>Partidas salvas ({fmtNum(page?.total_count)})</h2>
        <div style={{ display: "flex", gap: "4px", flexWrap: "wrap" }}>
          <div class="pill-group">
            {(["all", "survivor", "killer"] as const).map((r) => (
              <button
                key={r}
                class={`pill-btn${(query.role || "all") === r ? " active" : ""}`}
                onClick={() => setQuery({ ...query, role: r === "all" ? null : r, offset: 0 })}
              >
                {r === "all" ? "Todos" : r === "survivor" ? "Survivor" : "Killer"}
              </button>
            ))}
          </div>
          <div class="pill-group">
            {[
              ["all", "Todos"],
              ["win", "Vitória"],
              ["loss", "Derrota"],
            ].map(([val, label]) => (
              <button
                key={val}
                class={`pill-btn${(query.result_filter || "all") === val ? " active" : ""}`}
                onClick={() => setQuery({ ...query, result_filter: val === "all" ? null : val, offset: 0 })}
              >
                {label}
              </button>
            ))}
          </div>
        </div>
      </div>

      <div class="card" style={{ marginBottom: "10px" }}>
        <div style={{ display: "flex", gap: "6px", flexWrap: "wrap", alignItems: "center" }}>
          <input
            style={{ flex: 2, minWidth: "170px" }}
            placeholder="Busca FTS5 instantânea (mapa, killer, perk, nota, tag)..."
            value={searchInput}
            onInput={(e) => setSearchInput((e.target as HTMLInputElement).value)}
          />
          <select
            value={query.sort_by || "played_at_desc"}
            onChange={(e) =>
              setQuery({ ...query, sort_by: (e.target as HTMLSelectElement).value as any, offset: 0 })
            }
          >
            <option value="played_at_desc">Mais recentes</option>
            <option value="played_at_asc">Mais antigas</option>
            <option value="score_desc">Maior Bloodpoints</option>
            <option value="duration_desc">Maior duração</option>
            <option value="kills_desc">Mais abates</option>
          </select>
          <button onClick={() => setShowAdvanced(!showAdvanced)}>
            {showAdvanced ? "Ocultar filtros" : "Filtros +"}
          </button>
          <button onClick={resetAll}>Limpar</button>
        </div>

        <div style={{ display: "flex", gap: "5px", flexWrap: "wrap", marginTop: "8px", alignItems: "center" }}>
          <span class="muted" style={{ fontSize: "10px", fontWeight: 700 }}>PERÍODO:</span>
          <button class="pill-btn" onClick={() => applyPreset(0)}>Hoje</button>
          <button class="pill-btn" onClick={() => applyPreset(7)}>7d</button>
          <button class="pill-btn" onClick={() => applyPreset(30)}>30d</button>
          <button class="pill-btn" onClick={() => applyPreset(null)}>Tudo</button>
          <input
            type="date"
            value={query.date_from || ""}
            onChange={(e) => setQuery({ ...query, date_from: (e.target as HTMLInputElement).value || null, offset: 0 })}
          />
          <input
            type="date"
            value={query.date_to || ""}
            onChange={(e) => setQuery({ ...query, date_to: (e.target as HTMLInputElement).value || null, offset: 0 })}
          />
        </div>

        {showAdvanced && (
          <div class="grid-3" style={{ marginTop: "8px" }}>
            <select
              value={query.game_type || "all"}
              onChange={(e) => setQuery({ ...query, game_type: (e.target as HTMLSelectElement).value, offset: 0 })}
            >
              <option value="all">Modo: Todos</option>
              <option value="Regular">Regular Trials</option>
              <option value="2v8">Modo 2v8</option>
            </select>
            <select
              value={query.killer || ""}
              onChange={(e) => setQuery({ ...query, killer: (e.target as HTMLSelectElement).value || null, offset: 0 })}
            >
              <option value="">Todos Killers</option>
              {(facets?.killers || []).map((k) => (
                <option key={k} value={k}>{k}</option>
              ))}
            </select>
            <select
              value={query.map || ""}
              onChange={(e) => setQuery({ ...query, map: (e.target as HTMLSelectElement).value || null, offset: 0 })}
            >
              <option value="">Todos Mapas</option>
              {(facets?.maps || []).map((m) => (
                <option key={m} value={m}>{m}</option>
              ))}
            </select>
            <select
              value={query.character || ""}
              onChange={(e) => setQuery({ ...query, character: (e.target as HTMLSelectElement).value || null, offset: 0 })}
            >
              <option value="">Todos Personagens</option>
              {(facets?.characters || []).map((c) => (
                <option key={c} value={c}>{c}</option>
              ))}
            </select>
            <select
              value={query.perk || ""}
              onChange={(e) => setQuery({ ...query, perk: (e.target as HTMLSelectElement).value || null, offset: 0 })}
            >
              <option value="">Todas Perks</option>
              {(facets?.perks || []).map((p) => (
                <option key={p} value={p}>{p}</option>
              ))}
            </select>
            <select
              value={query.tag || ""}
              onChange={(e) => setQuery({ ...query, tag: (e.target as HTMLSelectElement).value || null, offset: 0 })}
            >
              <option value="">Todas Tags</option>
              {(facets?.tags || []).map((t) => (
                <option key={t} value={t}>#{t}</option>
              ))}
            </select>
          </div>
        )}
      </div>

      {summary && (
        <div class="grid-4" style={{ marginBottom: "10px" }}>
          <div class="card" style={{ padding: "7px", textAlign: "center" }}>
            <div class="card-label">Recorte</div>
            <b>{fmtNum(summary.total)}</b>
          </div>
          <div class="card" style={{ padding: "7px", textAlign: "center" }}>
            <div class="card-label">Fuga Surv</div>
            <b class="good">
              {summary.surv_count
                ? `${Math.round((summary.surv_escapes * 100) / summary.surv_count)}% (${summary.surv_escapes}/${summary.surv_count})`
                : "-"}
            </b>
          </div>
          <div class="card" style={{ padding: "7px", textAlign: "center" }}>
            <div class="card-label">WR Killer</div>
            <b>
              {summary.killer_count
                ? `${Math.round((summary.killer_wins * 100) / summary.killer_count)}% (${summary.avg_kills}K)`
                : "-"}
            </b>
          </div>
          <div class="card" style={{ padding: "7px", textAlign: "center" }}>
            <div class="card-label">Média BP / Dur</div>
            <b>{fmtNum(summary.avg_score)} • {fmtDur(summary.avg_duration_sec)}</b>
          </div>
        </div>
      )}

      <div>
        {(page?.items || []).map((m) => (
          <MatchCard
            key={m.id}
            match={m}
            wikiIndex={wikiIndex}
            assets={assets}
            onOpenWiki={onOpenWiki}
            onNoteSaved={(id, note, tags) => {
              if (!page) return;
              setPage({
                ...page,
                items: page.items.map((it) => (it.id === id ? { ...it, note, tags } : it)),
              });
            }}
          />
        ))}
        {page && page.items.length === 0 && (
          <div class="muted" style={{ textAlign: "center", padding: "24px" }}>
            Nenhuma partida encontrada para este filtro.
          </div>
        )}
      </div>

      {page && page.total_count > (query.limit || 30) && (
        <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", marginTop: "10px" }}>
          <button
            disabled={(query.offset || 0) === 0}
            onClick={() =>
              setQuery({ ...query, offset: Math.max(0, (query.offset || 0) - (query.limit || 30)) })
            }
          >
            ← Anterior
          </button>
          <span class="muted" style={{ fontSize: "11px" }}>
            Exibindo {(query.offset || 0) + 1}–{Math.min(page.total_count, (query.offset || 0) + page.items.length)} de{" "}
            {page.total_count}
          </span>
          <button
            disabled={(query.offset || 0) + page.items.length >= page.total_count}
            onClick={() => setQuery({ ...query, offset: (query.offset || 0) + (query.limit || 30) })}
          >
            Próxima →
          </button>
        </div>
      )}
    </div>
  );
}
