import { useEffect, useState } from "preact/hooks";
import { api } from "../api";
import type { AssetCatalog, EntityInspection } from "../types";
import {
  cleanFallbackName,
  fmtDur,
  fmtNum,
  labelKind,
  labelRarity,
  labelRole,
  lookupWiki,
  rarityClass,
  resolveAssetImage,
  resolveEntryOwner,
  type WikiIndex,
} from "../utils/wiki";

interface Props {
  target: { kind: string; id: string } | null;
  wikiIndex: WikiIndex;
  assets: AssetCatalog | null;
  wikiLang: "pt-br" | "en";
  onWikiLangChange: (lang: "pt-br" | "en") => void;
  onClose: () => void;
  onJumpToMatches: (query: string) => void;
}

export function WikiModal({
  target,
  wikiIndex,
  assets,
  wikiLang,
  onWikiLangChange,
  onClose,
  onJumpToMatches,
}: Props) {
  const [inspection, setInspection] = useState<EntityInspection | null>(null);
  const [translated, setTranslated] = useState<{ name: string; description: string } | null>(null);
  const [translating, setTranslating] = useState(false);
  const [translateError, setTranslateError] = useState<string | null>(null);

  const entry = target ? lookupWiki(wikiIndex, target.kind, target.id) : null;
  const resolvedKind = (entry?.kind || target?.kind || "perk") as any;
  const titleEn = target ? entry?.name || cleanFallbackName(target.id) : "";
  const titlePtOfficial = entry?.name_pt || "";
  const descEn = entry?.description || entry?.bio || "";
  const descPtSaved = entry?.description_pt || "";
  const itemId = entry?.id || target?.id || "";

  useEffect(() => {
    if (!target) {
      setInspection(null);
      setTranslated(null);
      return;
    }
    api
      .inspectEntity(target.kind, titleEn)
      .then(setInspection)
      .catch(() => setInspection(null));
  }, [target]);

  useEffect(() => {
    if (!target || wikiLang !== "pt-br" || !descEn) {
      setTranslated(null);
      setTranslating(false);
      setTranslateError(null);
      return;
    }
    if (descPtSaved) {
      setTranslated({ name: titlePtOfficial || titleEn, description: descPtSaved });
      setTranslating(false);
      setTranslateError(null);
      return;
    }
    let cancelled = false;
    setTranslating(true);
    setTranslateError(null);
    api
      .translateWikiItem(resolvedKind, itemId, titleEn, descEn)
      .then((res) => {
        if (!cancelled) {
          if (res?.description) {
            setTranslated({ name: res.name, description: res.description });
          } else {
            setTranslateError("Tradução retornou vazia.");
          }
        }
      })
      .catch((err) => {
        if (!cancelled) {
          setTranslated(null);
          setTranslateError(err?.message || "Falha ao traduzir descrição.");
        }
      })
      .finally(() => {
        if (!cancelled) setTranslating(false);
      });
    return () => {
      cancelled = true;
    };
  }, [target, wikiLang, itemId, descEn, descPtSaved, titlePtOfficial, titleEn]);

  if (!target) return null;

  const img = resolveAssetImage(wikiIndex, assets, resolvedKind, target.id);
  const ownerName = resolveEntryOwner(wikiIndex, entry);
  const rClass = rarityClass(entry?.rarity);
  const resolvedPtName =
    (wikiLang === "pt-br" && (translated?.name || titlePtOfficial)) || "";
  const displayTitle =
    wikiLang === "pt-br" &&
    resolvedPtName &&
    resolvedPtName.toLowerCase() !== titleEn.toLowerCase()
      ? `${resolvedPtName} (${titleEn})`
      : titleEn;
  const displayDesc =
    wikiLang === "pt-br" && (descPtSaved || translated?.description)
      ? descPtSaved || translated?.description || ""
      : descEn ||
        `<span class="muted">Descrição detalhada não encontrada no catálogo para <b>${target.id}</b>.</span>`;

  return (
    <div
      class="modal-backdrop"
      onClick={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div class="modal-card">
        <div style={{ display: "flex", alignItems: "center", gap: "11px", paddingBottom: "10px", borderBottom: "1px solid var(--line)" }}>
          {img ? (
            <img
              src={img}
              alt={titleEn}
              class={rClass}
              style={{ width: "50px", height: "50px", borderRadius: "8px", objectFit: "contain", background: "#090c12", border: "2px solid #3b495e" }}
            />
          ) : (
            <div class={`perk-icon-fallback ${rClass}`} style={{ width: "50px", height: "50px", fontSize: "12px" }}>
              {titleEn.slice(0, 3).toUpperCase()}
            </div>
          )}
          <div style={{ flex: 1, minWidth: 0 }}>
            <div style={{ fontSize: "15px", fontWeight: 800 }}>{displayTitle}</div>
            <div style={{ display: "flex", gap: "5px", flexWrap: "wrap", marginTop: "3px" }}>
              <span class="bar-badge">{labelKind(resolvedKind, wikiLang)}</span>
              {entry?.role && entry.role !== "shared" && (
                <span class="bar-badge">{labelRole(entry.role, wikiLang)}</span>
              )}
              {ownerName && (
                <span class="bar-badge">{entry?.role === "killer" ? `Killer: ${ownerName}` : `Personagem: ${ownerName}`}</span>
              )}
              {entry?.rarity && entry.rarity !== "none" && (
                <span class={`bar-badge ${rClass}`}>{labelRarity(entry.rarity, wikiLang)}</span>
              )}
            </div>
          </div>
          <div class="pill-group" style={{ flexShrink: 0 }}>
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
          <button onClick={onClose}>✕</button>
        </div>

        <div
          style={{
            marginTop: "10px",
            fontSize: "12.5px",
            lineHeight: 1.55,
            background: "#0b0f16",
            border: "1px solid #242e3d",
            borderRadius: "8px",
            padding: "10px 12px",
          }}
        >
          {translating && (
            <div class="muted" style={{ fontSize: "10.5px", marginBottom: "6px" }}>
              Traduzindo para Português (BR)...
            </div>
          )}
          {!translating && translateError && wikiLang === "pt-br" && (
            <div style={{ fontSize: "10.5px", marginBottom: "6px", color: "#f59e0b" }}>
              Não foi possível traduzir agora ({translateError}). Exibindo texto original.
            </div>
          )}
          <div dangerouslySetInnerHTML={{ __html: displayDesc }} />
        </div>

        {inspection && (
          <div class="grid-4" style={{ marginTop: "10px", marginBottom: "10px" }}>
            <div class="card" style={{ padding: "7px", textAlign: "center" }}>
              <div class="card-label">Partidas</div>
              <b>{inspection.total_matches}</b>
            </div>
            <div class="card" style={{ padding: "7px", textAlign: "center" }}>
              <div class="card-label">Fuga Surv</div>
              <b class="good">
                {inspection.surv_matches
                  ? `${Math.round((inspection.surv_escapes * 100) / inspection.surv_matches)}%`
                  : "-"}
              </b>
            </div>
            <div class="card" style={{ padding: "7px", textAlign: "center" }}>
              <div class="card-label">WR Killer</div>
              <b>
                {inspection.killer_matches
                  ? `${Math.round((inspection.killer_wins * 100) / inspection.killer_matches)}%`
                  : "-"}
              </b>
            </div>
            <div class="card" style={{ padding: "7px", textAlign: "center" }}>
              <div class="card-label">Média BP</div>
              <b>{fmtNum(inspection.avg_bp)}</b>
            </div>
          </div>
        )}

        <div style={{ display: "flex", gap: "8px", marginTop: "10px" }}>
          <button
            class="primary"
            style={{ width: "100%" }}
            onClick={() => {
              onClose();
              onJumpToMatches(titleEn);
            }}
          >
            Filtrar partidas com {titleEn} ({fmtDur(inspection?.avg_duration_sec)}) →
          </button>
        </div>
      </div>
    </div>
  );
}
