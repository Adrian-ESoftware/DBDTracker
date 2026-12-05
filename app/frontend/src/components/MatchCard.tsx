import { useState } from "preact/hooks";
import { api } from "../api";
import type { AssetCatalog, MatchRecord } from "../types";
import {
  displayWikiName,
  fmtDur,
  fmtNum,
  lookupWiki,
  rarityClass,
  resolveAssetImage,
  type WikiIndex,
} from "../utils/wiki";

interface Props {
  match: MatchRecord;
  wikiIndex: WikiIndex;
  assets: AssetCatalog | null;
  onOpenWiki: (kind: string, id: string) => void;
  onNoteSaved: (matchId: string, note: string, tags: string[]) => void;
}

export function MatchCard({ match, wikiIndex, assets, onOpenWiki, onNoteSaved }: Props) {
  const [open, setOpen] = useState(false);
  const [noteText, setNoteText] = useState(match.note || "");
  const [tagsText, setTagsText] = useState((match.tags || []).join(", "));
  const [savingNote, setSavingNote] = useState(false);

  const charImg =
    match.character_image ||
    resolveAssetImage(wikiIndex, assets, "character", match.character);
  const dateStr = new Date(match.played_at).toLocaleDateString("pt-BR", {
    day: "2-digit",
    month: "2-digit",
    year: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
  });

  const renderIcon = (
    kind: "perk" | "addon" | "item" | "offering",
    rawName: string | null | undefined,
    idx?: number
  ) => {
    if (!rawName) return null;
    const label = displayWikiName(wikiIndex, kind, rawName);
    const entry = lookupWiki(wikiIndex, kind, rawName);
    const rClass = rarityClass(entry?.rarity);
    const img = resolveAssetImage(wikiIndex, assets, kind, rawName);
    return img ? (
      <img
        key={`${kind}-${rawName}-${idx ?? 0}`}
        class={`perk-icon ${rClass}`}
        src={img}
        title={`${label} — clique para detalhes`}
        onClick={(e) => {
          e.stopPropagation();
          onOpenWiki(kind, rawName);
        }}
      />
    ) : (
      <div
        key={`${kind}-${rawName}-${idx ?? 0}`}
        class={`perk-icon-fallback ${rClass}`}
        title={label}
        onClick={(e) => {
          e.stopPropagation();
          onOpenWiki(kind, rawName);
        }}
      >
        {label.slice(0, 3).toUpperCase()}
      </div>
    );
  };

  const handleSaveNote = async (e: Event) => {
    e.stopPropagation();
    setSavingNote(true);
    try {
      const tags = tagsText
        .split(",")
        .map((t) => t.trim())
        .filter(Boolean);
      await api.saveMatchNote(match.id, noteText, tags);
      onNoteSaved(match.id, noteText, tags);
    } finally {
      setSavingNote(false);
    }
  };

  return (
    <div class={`match${open ? " open" : ""}`} onClick={() => setOpen(!open)}>
      {charImg ? (
        <img class="match-char-img" loading="lazy" src={charImg} alt={match.character || ""} />
      ) : (
        <div class="match-char-img" />
      )}
      <div>
        <div style={{ display: "flex", alignItems: "center", gap: "6px", fontWeight: 750, fontSize: "13px" }}>
          <span>{match.character || "?"}</span>
          <span
            class="bar-badge"
            style={{
              color: match.role === "killer" ? "#fb923c" : "#4ade80",
              borderColor: match.role === "killer" ? "#7c2d12" : "#14532d",
              fontSize: "9px",
            }}
          >
            {match.role === "killer" ? "KILLER" : "SURV"}
          </span>
          {match.game_type && match.game_type !== "Regular" && (
            <span class="bar-badge" style={{ color: "#fbbf24", fontSize: "9px" }}>
              {match.game_type}
            </span>
          )}
          {match.tags.map((t) => (
            <span key={t} class="bar-badge" style={{ borderColor: "var(--red)", fontSize: "9px" }}>
              #{t}
            </span>
          ))}
        </div>
        <small class="muted" style={{ fontSize: "11px" }}>
          {match.map || "?"} • {dateStr} • {fmtDur(match.duration_sec)}
        </small>
      </div>
      <div style={{ gridRow: "span 2", textAlign: "right" }}>
        <div class={match.is_win ? "good" : match.is_draw ? "muted" : "loss"} style={{ fontWeight: 800, fontSize: "13.5px" }}>
          {match.result || "-"}
        </div>
        <small class="muted" style={{ fontSize: "11px" }}>
          {fmtNum(match.score)} bp
        </small>
      </div>

      {open && (
        <div class="match-detail" onClick={(e) => e.stopPropagation()}>
          <div class="grid-2" style={{ marginBottom: "8px" }}>
            <div class="detail-section">
              <h4>Meu Loadout</h4>
              <div class="perk-icons">
                {match.loadout.item && renderIcon("item", match.loadout.item)}
                {match.loadout.addons.map((a, i) => renderIcon("addon", a, i))}
                {match.loadout.offering && renderIcon("offering", match.loadout.offering)}
              </div>
              <div class="perk-icons">
                {match.loadout.perks.map((p, i) => renderIcon("perk", p, i))}
              </div>
            </div>

            {match.killer_info && (
              <div class="detail-section">
                <h4>
                  Killer: {match.killer_info.killer || "?"}{" "}
                  {match.killer_info.kills_count != null ? `(${match.killer_info.kills_count}K)` : ""}
                </h4>
                <div class="perk-icons">
                  {match.killer_info.addons.map((a, i) => renderIcon("addon", a, i))}
                  {match.killer_info.offering && renderIcon("offering", match.killer_info.offering)}
                </div>
                <div class="perk-icons">
                  {match.killer_info.perks.map((p, i) => renderIcon("perk", p, i))}
                </div>
              </div>
            )}
          </div>

          {match.participants.length > 0 && (
            <div class="detail-section" style={{ marginBottom: "8px" }}>
              <h4>Participantes ({match.participants.length})</h4>
              {match.participants.map((p, i) => (
                <div
                  key={i}
                  style={{
                    display: "flex",
                    alignItems: "center",
                    flexWrap: "wrap",
                    gap: "7px",
                    padding: "5px 0",
                    borderBottom: "1px solid rgba(255,255,255,0.06)",
                    fontSize: "11px",
                  }}
                >
                  {p.character_image && (
                    <img
                      src={p.character_image}
                      style={{ width: "24px", height: "24px", borderRadius: "4px", objectFit: "contain" }}
                    />
                  )}
                  <b>{p.character || "?"}</b>
                  <span class="bar-badge">{p.role}</span>
                  {p.result && (
                    <span class={/escape|win|fugiu/i.test(p.result) ? "good" : "loss"} style={{ fontWeight: 700 }}>
                      {p.result}
                    </span>
                  )}
                  {p.score != null && <span class="muted">{fmtNum(p.score)} bp</span>}
                  <div class="perk-icons" style={{ marginLeft: "auto", marginTop: 0 }}>
                    {p.perks.map((pk, pi) => renderIcon("perk", pk, pi))}
                  </div>
                </div>
              ))}
            </div>
          )}

          <div class="detail-section">
            <h4>Notas & Tags da Partida</h4>
            <div style={{ display: "flex", gap: "6px", flexWrap: "wrap" }}>
              <input
                style={{ flex: 2, minWidth: "150px" }}
                placeholder="Anotação sobre a partida..."
                value={noteText}
                onInput={(e) => setNoteText((e.target as HTMLInputElement).value)}
              />
              <input
                style={{ flex: 1, minWidth: "110px" }}
                placeholder="Tags (ex: swf, clutch)"
                value={tagsText}
                onInput={(e) => setTagsText((e.target as HTMLInputElement).value)}
              />
              <button class="primary" disabled={savingNote} onClick={handleSaveNote}>
                {savingNote ? "Salvando..." : "Salvar"}
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
