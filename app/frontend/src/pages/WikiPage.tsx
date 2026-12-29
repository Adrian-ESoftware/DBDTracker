import { useEffect, useMemo, useState } from "preact/hooks";
import { api } from "../api";
import type { WikiCatalogData, WikiSearchItem } from "../types";
import { labelKind, labelRarity, labelRole, rarityClass } from "../utils/wiki";

interface Props {
  wikiLang: "pt-br" | "en";
  onWikiLangChange: (lang: "pt-br" | "en") => void;
  onOpenWiki: (kind: string, id: string) => void;
}

type CategoryId = "perk" | "addon" | "item" | "power" | "offering" | "character";

const CATEGORIES: Array<{
  id: CategoryId;
  titlePt: string;
  titleEn: string;
  descPt: string;
  descEn: string;
  icon: string;
  accent: string;
}> = [
  {
    id: "perk",
    titlePt: "Perks",
    titleEn: "Perks",
    descPt: "Vantagens de Assassinos e Sobreviventes",
    descEn: "Killer & Survivor teachable perks",
    icon: "◆",
    accent: "#a855f7",
  },
  {
    id: "addon",
    titlePt: "Add-ons",
    titleEn: "Add-ons",
    descPt: "Complementos de poderes e itens, com raridade e assassino",
    descEn: "Power & item add-ons with rarity and killer owner",
    icon: "◈",
    accent: "#22c55e",
  },
  {
    id: "item",
    titlePt: "Itens",
    titleEn: "Items",
    descPt: "Lanternas, kits médicos, caixas de ferramentas, chaves e mapas",
    descEn: "Flashlights, med-kits, toolboxes, keys & maps",
    icon: "▣",
    accent: "#3b82f6",
  },
  {
    id: "power",
    titlePt: "Poderes",
    titleEn: "Killer Powers",
    descPt: "Poderes exclusivos de cada Assassino do jogo",
    descEn: "Unique Killer powers",
    icon: "⚡",
    accent: "#f43f5e",
  },
  {
    id: "offering",
    titlePt: "Oferendas",
    titleEn: "Offerings",
    descPt: "Bônus de Bloodpoints, mapas, Mori e modificadores da partida",
    descEn: "Bloodpoints, realms, Moris & trial modifiers",
    icon: "⬡",
    accent: "#f59e0b",
  },
  {
    id: "character",
    titlePt: "Personagens",
    titleEn: "Characters",
    descPt: "Todos os Assassinos e Sobreviventes do jogo",
    descEn: "All Killers and Survivors in the game",
    icon: "★",
    accent: "#ec3c3c",
  },
];

export function WikiPage({ wikiLang, onWikiLangChange, onOpenWiki }: Props) {
  const [selectedCat, setSelectedCat] = useState<CategoryId | null>(null);
  const [query, setQuery] = useState("");
  const [role, setRole] = useState("all");
  const [ownerFilter, setOwnerFilter] = useState("all");
  const [items, setItems] = useState<WikiSearchItem[]>([]);
  const [visibleLimit, setVisibleLimit] = useState(80);
  const [counts, setCounts] = useState<Record<CategoryId, number>>({
    perk: 0,
    addon: 0,
    item: 0,
    power: 0,
    offering: 0,
    character: 0,
  });

  const loadCounts = (force = false) => {
    api
      .getWikiCatalog(force)
      .then((cat: WikiCatalogData) => {
        const uniqueChars = new Set(
          Object.values(cat.characters ?? {})
            .map((c: any) => String(c?.name ?? "").trim().toLowerCase())
            .filter(Boolean),
        ).size;
        const allItems = Object.values(cat.items ?? {}) as any[];
        const powerCount = allItems.filter(
          (i) =>
            String(i?.role ?? "").toLowerCase() === "killer" ||
            String(i?.item_type ?? i?.type ?? "").toLowerCase() === "power",
        ).length;
        const survItemCount = allItems.length - powerCount;
        setCounts({
          perk: Object.keys(cat.perks ?? {}).length,
          addon: Object.keys(cat.addons ?? {}).length,
          item: survItemCount,
          power: powerCount,
          offering: Object.keys(cat.offerings ?? {}).length,
          character: uniqueChars,
        });
      })
      .catch(() => {});
  };

  useEffect(() => {
    loadCounts(false);
  }, []);

  const isBrowsing = selectedCat !== null || query.trim().length > 0;

  useEffect(() => {
    if (!isBrowsing) {
      setItems([]);
      return;
    }
    const t = setTimeout(() => {
      api
        .searchWiki(
          query,
          selectedCat ?? undefined,
          role === "all" ? undefined : role,
          2000,
        )
        .then((res) => {
          setItems(res);
          setVisibleLimit(80);
        })
        .catch(() => {});
    }, 90);
    return () => clearTimeout(t);
  }, [query, selectedCat, role, isBrowsing]);

  const ownerOptions = useMemo(() => {
    if (selectedCat !== "addon") return [];
    const map = new Map<string, string>();
    for (const it of items) {
      if (it.owner) {
        const label =
          wikiLang === "pt-br" && it.owner_pt ? it.owner_pt : it.owner;
        map.set(it.owner, label);
      }
    }
    return Array.from(map.entries()).sort((a, b) => a[1].localeCompare(b[1]));
  }, [items, selectedCat, wikiLang]);

  const filteredItems = useMemo(() => {
    if (ownerFilter === "all") return items;
    return items.filter((it) => it.owner === ownerFilter);
  }, [items, ownerFilter]);

  const visibleItems = filteredItems.slice(0, visibleLimit);
  const activeCatMeta = CATEGORIES.find((c) => c.id === selectedCat) ?? null;

  return (
    <div>
      <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", flexWrap: "wrap", gap: "8px", marginBottom: "10px" }}>
        <div style={{ display: "flex", alignItems: "center", gap: "8px" }}>
          {selectedCat && (
            <button
              onClick={() => {
                setSelectedCat(null);
                setOwnerFilter("all");
                setRole("all");
                setQuery("");
              }}
            >
              ← Categorias
            </button>
          )}
          <h2 style={{ margin: 0 }}>
            {activeCatMeta
              ? wikiLang === "pt-br"
                ? activeCatMeta.titlePt
                : activeCatMeta.titleEn
              : "Enciclopédia DBD"}
          </h2>
          {isBrowsing && (
            <span class="bar-badge">{filteredItems.length} itens</span>
          )}
        </div>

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
          <button
            onClick={() => {
              loadCounts(true);
              if (isBrowsing) {
                api
                  .searchWiki(
                    query,
                    selectedCat ?? undefined,
                    role === "all" ? undefined : role,
                    2000,
                  )
                  .then(setItems);
              }
            }}
          >
            Atualizar Wiki
          </button>
        </div>
      </div>

      <div class="card" style={{ marginBottom: "12px", display: "flex", gap: "8px", flexWrap: "wrap" }}>
        <input
          style={{ flex: 2, minWidth: "180px" }}
          placeholder={
            activeCatMeta
              ? `Buscar em ${wikiLang === "pt-br" ? activeCatMeta.titlePt : activeCatMeta.titleEn} (PT-BR ou EN)...`
              : "Buscar em toda a Wiki em português ou inglês (perk, add-on, item, oferenda, killer)..."
          }
          value={query}
          onInput={(e) => setQuery((e.target as HTMLInputElement).value)}
        />
        {isBrowsing && (
          <>
            <select value={role} onChange={(e) => setRole((e.target as HTMLSelectElement).value)}>
              <option value="all">Ambos papéis</option>
              <option value="survivor">{wikiLang === "pt-br" ? "Sobrevivente" : "Survivor"}</option>
              <option value="killer">{wikiLang === "pt-br" ? "Assassino" : "Killer"}</option>
            </select>
            {selectedCat === "addon" && ownerOptions.length > 0 && (
              <select
                value={ownerFilter}
                onChange={(e) => setOwnerFilter((e.target as HTMLSelectElement).value)}
              >
                <option value="all">Todos os Assassinos</option>
                {ownerOptions.map(([val, label]) => (
                  <option key={val} value={val}>
                    {label}
                  </option>
                ))}
              </select>
            )}
          </>
        )}
      </div>

      {!isBrowsing ? (
        <div class="wiki-cat-grid">
          {CATEGORIES.map((cat) => (
            <button
              key={cat.id}
              class="wiki-cat-box"
              style={{ "--cat-accent": cat.accent } as any}
              onClick={() => {
                setSelectedCat(cat.id);
                setOwnerFilter("all");
                setRole("all");
              }}
            >
              <div class="wiki-cat-top">
                <span class="wiki-cat-icon">{cat.icon}</span>
                <span class="wiki-cat-count">{counts[cat.id] || "…"}</span>
              </div>
              <div class="wiki-cat-title">
                {wikiLang === "pt-br" ? cat.titlePt : cat.titleEn}
              </div>
              <div class="wiki-cat-desc">
                {wikiLang === "pt-br" ? cat.descPt : cat.descEn}
              </div>
            </button>
          ))}
        </div>
      ) : (
        <>
          <div class="grid-2">
            {visibleItems.map((it) => {
              const rClass = rarityClass(it.rarity);
              return (
                <div
                  key={`${it.kind}-${it.id}`}
                  class="card"
                  style={{ cursor: "pointer", display: "flex", gap: "10px", alignItems: "center" }}
                  onClick={() => onOpenWiki(it.kind === "power" ? "item" : it.kind, it.id)}
                >
                  {it.image ? (
                    <img class={`thumb ${rClass}`} loading="lazy" src={it.image} alt={it.name} />
                  ) : (
                    <div class={`thumb-fallback ${rClass}`}>{it.name.slice(0, 3).toUpperCase()}</div>
                  )}
                  <div style={{ minWidth: 0, flex: 1 }}>
                    <div style={{ fontWeight: 750, fontSize: "12.5px", whiteSpace: "nowrap", overflow: "hidden", textOverflow: "ellipsis" }}>
                      {wikiLang === "pt-br" && it.name_pt && it.name_pt.toLowerCase() !== it.name.toLowerCase()
                        ? it.name_pt
                        : it.name}
                    </div>
                    {wikiLang === "pt-br" && it.name_pt && it.name_pt.toLowerCase() !== it.name.toLowerCase() && (
                      <div class="muted" style={{ fontSize: "10.5px", whiteSpace: "nowrap", overflow: "hidden", textOverflow: "ellipsis" }}>
                        {it.name}
                      </div>
                    )}
                    <div style={{ display: "flex", gap: "4px", marginTop: "3px", flexWrap: "wrap" }}>
                      <span class="bar-badge">{labelKind(it.kind, wikiLang)}</span>
                      {it.role && it.role !== "shared" && (
                        <span class="bar-badge">{labelRole(it.role, wikiLang)}</span>
                      )}
                      {it.owner && (
                        <span class="bar-badge">
                          {wikiLang === "pt-br" && it.owner_pt ? it.owner_pt : it.owner}
                        </span>
                      )}
                      {it.rarity && it.rarity !== "none" && (
                        <span class={`bar-badge ${rClass}`}>{labelRarity(it.rarity, wikiLang)}</span>
                      )}
                    </div>
                  </div>
                </div>
              );
            })}
          </div>

          {visibleLimit < filteredItems.length && (
            <div style={{ display: "flex", justifyContent: "center", gap: "8px", marginTop: "14px" }}>
              <button onClick={() => setVisibleLimit((v) => v + 80)}>
                Carregar mais ({visibleLimit} / {filteredItems.length})
              </button>
              <button onClick={() => setVisibleLimit(filteredItems.length)}>
                Mostrar todos ({filteredItems.length})
              </button>
            </div>
          )}
        </>
      )}
    </div>
  );
}
