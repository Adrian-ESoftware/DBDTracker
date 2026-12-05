import { useEffect, useState } from "preact/hooks";
import { api } from "../api";
import type { WikiSearchItem } from "../types";
import { labelKind, labelRarity, labelRole, rarityClass } from "../utils/wiki";

interface Props {
  wikiLang: "pt-br" | "en";
  onWikiLangChange: (lang: "pt-br" | "en") => void;
  onOpenWiki: (kind: string, id: string) => void;
}

export function WikiPage({ wikiLang, onWikiLangChange, onOpenWiki }: Props) {
  const [query, setQuery] = useState("");
  const [kind, setKind] = useState("all");
  const [role, setRole] = useState("all");
  const [items, setItems] = useState<WikiSearchItem[]>([]);

  useEffect(() => {
    const t = setTimeout(() => {
      api
        .searchWiki(query, kind === "all" ? undefined : kind, role === "all" ? undefined : role, 120)
        .then(setItems)
        .catch(() => {});
    }, 100);
    return () => clearTimeout(t);
  }, [query, kind, role]);

  return (
    <div>
      <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", flexWrap: "wrap", gap: "6px", marginBottom: "8px" }}>
        <h2 style={{ margin: 0 }}>Enciclopédia DBD</h2>
        <div style={{ display: "flex", gap: "6px", alignItems: "center" }}>
          <div class="pill-group">
            <button
              class={`pill-btn${wikiLang === "pt-br" ? " active" : ""}`}
              onClick={() => onWikiLangChange("pt-br")}
            >
              PT-BR
            </button>
            <button
              class={`pill-btn${wikiLang === "en" ? " active" : ""}`}
              onClick={() => onWikiLangChange("en")}
            >
              EN
            </button>
          </div>
          <button onClick={() => api.getWikiCatalog(true).then(() => api.searchWiki(query).then(setItems))}>
            Atualizar Wiki
          </button>
        </div>
      </div>

      <div class="card" style={{ marginBottom: "10px", display: "flex", gap: "6px", flexWrap: "wrap" }}>
        <input
          style={{ flex: 2, minWidth: "160px" }}
          placeholder="Buscar perk, add-on, item, oferenda ou personagem..."
          value={query}
          onInput={(e) => setQuery((e.target as HTMLInputElement).value)}
        />
        <select value={kind} onChange={(e) => setKind((e.target as HTMLSelectElement).value)}>
          <option value="all">Todos os tipos</option>
          <option value="perk">Perks</option>
          <option value="addon">{wikiLang === "pt-br" ? "Complementos (Add-ons)" : "Add-ons"}</option>
          <option value="item">Itens</option>
          <option value="offering">Oferendas</option>
        </select>
        <select value={role} onChange={(e) => setRole((e.target as HTMLSelectElement).value)}>
          <option value="all">Ambos papéis</option>
          <option value="survivor">{wikiLang === "pt-br" ? "Sobrevivente" : "Survivor"}</option>
          <option value="killer">{wikiLang === "pt-br" ? "Assassino" : "Killer"}</option>
        </select>
      </div>

      <div class="grid-2">
        {items.map((it) => {
          const rClass = rarityClass(it.rarity);
          return (
            <div
              key={`${it.kind}-${it.id}`}
              class="card"
              style={{ cursor: "pointer", display: "flex", gap: "10px", alignItems: "center" }}
              onClick={() => onOpenWiki(it.kind, it.id)}
            >
              {it.image ? (
                <img class={`thumb ${rClass}`} loading="lazy" src={it.image} alt={it.name} />
              ) : (
                <div class={`thumb-fallback ${rClass}`}>{it.name.slice(0, 3).toUpperCase()}</div>
              )}
              <div style={{ minWidth: 0, flex: 1 }}>
                <div style={{ fontWeight: 750, fontSize: "12.5px", whiteSpace: "nowrap", overflow: "hidden", textOverflow: "ellipsis" }}>
                  {it.name}
                </div>
                <div style={{ display: "flex", gap: "4px", marginTop: "3px", flexWrap: "wrap" }}>
                  <span class="bar-badge">{labelKind(it.kind, wikiLang)}</span>
                  {it.role && it.role !== "shared" && (
                    <span class="bar-badge">{labelRole(it.role, wikiLang)}</span>
                  )}
                  {it.owner && <span class="bar-badge">{it.owner}</span>}
                  {it.rarity && it.rarity !== "none" && (
                    <span class={`bar-badge ${rClass}`}>{labelRarity(it.rarity, wikiLang)}</span>
                  )}
                </div>
              </div>
            </div>
          );
        })}
      </div>
    </div>
  );
}
