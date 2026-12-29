import { useEffect, useState } from "preact/hooks";
import { api } from "../api";
import type { GlobalSearchResult } from "../types";
import { fmtNum } from "../utils/wiki";

interface Props {
  open: boolean;
  onClose: () => void;
  onSelectFilter: (patch: { search?: string; map?: string; killer?: string; perk?: string; character?: string }) => void;
  onInspectEntity: (kind: string, value: string) => void;
  onOpenWiki: (kind: string, name: string) => void;
}

export function CommandPalette({ open, onClose, onSelectFilter, onInspectEntity, onOpenWiki }: Props) {
  const [query, setQuery] = useState("");
  const [res, setRes] = useState<GlobalSearchResult | null>(null);

  useEffect(() => {
    if (!open) return;
    setQuery("");
    setRes(null);
  }, [open]);

  useEffect(() => {
    if (!open || !query.trim()) {
      setRes(null);
      return;
    }
    const t = setTimeout(() => {
      api.globalSearch(query).then(setRes).catch(() => {});
    }, 100);
    return () => clearTimeout(t);
  }, [open, query]);

  if (!open) return null;

  return (
    <div
      class="modal-backdrop"
      onClick={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div class="modal-card" style={{ maxWidth: "520px" }}>
        <div style={{ display: "flex", gap: "8px", alignItems: "center", marginBottom: "10px" }}>
          <input
            autoFocus
            style={{ flex: 1, fontSize: "13px", padding: "8px 10px" }}
            placeholder="Buscar partida, mapa, killer, personagem ou perk..."
            value={query}
            onInput={(e) => setQuery((e.target as HTMLInputElement).value)}
            onKeyDown={(e) => {
              if (e.key === "Escape") onClose();
              if (e.key === "Enter" && query.trim()) {
                onSelectFilter({ search: query.trim() });
                onClose();
              }
            }}
          />
          <button onClick={onClose}>ESC</button>
        </div>

        {!query.trim() && (
          <div class="muted" style={{ fontSize: "11.5px", padding: "8px 2px" }}>
            Digite em português ou inglês (tolerante a acentos). Ex.: <i>duro na queda</i>, <i>cacadora</i>. Pressione <b>Enter</b> para filtrar partidas.
          </div>
        )}

        {res && (
          <div style={{ display: "flex", flexDirection: "column", gap: "10px" }}>
            {res.killers.length > 0 && (
              <div>
                <div class="card-label" style={{ marginBottom: "4px" }}>Killers</div>
                <div style={{ display: "flex", flexWrap: "wrap", gap: "5px" }}>
                  {res.killers.map((k) => (
                    <button
                      key={k}
                      onClick={() => {
                        onInspectEntity("killer", k);
                        onClose();
                      }}
                    >
                      Raio-X: {k}
                    </button>
                  ))}
                </div>
              </div>
            )}

            {res.maps.length > 0 && (
              <div>
                <div class="card-label" style={{ marginBottom: "4px" }}>Mapas</div>
                <div style={{ display: "flex", flexWrap: "wrap", gap: "5px" }}>
                  {res.maps.map((m) => (
                    <button
                      key={m}
                      onClick={() => {
                        onInspectEntity("map", m);
                        onClose();
                      }}
                    >
                      Mapa: {m}
                    </button>
                  ))}
                </div>
              </div>
            )}

            {res.perks.length > 0 && (
              <div>
                <div class="card-label" style={{ marginBottom: "4px" }}>Perks</div>
                <div style={{ display: "flex", flexWrap: "wrap", gap: "5px" }}>
                  {res.perks.map((p) => (
                    <button
                      key={p}
                      onClick={() => {
                        onOpenWiki("perk", p);
                        onClose();
                      }}
                    >
                      Wiki: {p}
                    </button>
                  ))}
                </div>
              </div>
            )}

            {res.matches.length > 0 && (
              <div>
                <div class="card-label" style={{ marginBottom: "4px" }}>Partidas correspondentes</div>
                {res.matches.map((m) => (
                  <div
                    key={m.id}
                    class="metric"
                    style={{ cursor: "pointer" }}
                    onClick={() => {
                      onSelectFilter({ search: query.trim() });
                      onClose();
                    }}
                  >
                    <span>
                      <b>{m.character || "?"}</b> • {m.map || "?"} ({new Date(m.played_at).toLocaleDateString("pt-BR")})
                    </span>
                    <b class={m.is_win ? "good" : "loss"}>
                      {m.result || "-"} • {fmtNum(m.score)} bp
                    </b>
                  </div>
                ))}
              </div>
            )}
          </div>
        )}
      </div>
    </div>
  );
}
