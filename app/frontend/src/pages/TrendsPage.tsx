import { useEffect, useState } from "preact/hooks";
import { api } from "../api";
import type {
  AssetCatalog,
  CharacterStat,
  EntityInspection,
  KillerStat,
  MapStat,
  PerkStat,
} from "../types";
import { displayWikiName, fmtDur, fmtNum, resolveAssetImage, type WikiIndex } from "../utils/wiki";

interface Props {
  wikiIndex: WikiIndex;
  assets: AssetCatalog | null;
  period: "all-time" | "30-days";
  onPeriodChange: (p: "all-time" | "30-days") => void;
  onJumpToMatches: (query: string) => void;
  initialInspect: { kind: string; value: string } | null;
}

export function TrendsPage({
  wikiIndex,
  assets,
  period,
  onPeriodChange,
  onJumpToMatches,
  initialInspect,
}: Props) {
  const [globalMode, setGlobalMode] = useState(false);
  const [killers, setKillers] = useState<KillerStat[]>([]);
  const [maps, setMaps] = useState<MapStat[]>([]);
  const [charSurv, setCharSurv] = useState<CharacterStat[]>([]);
  const [charKiller, setCharKiller] = useState<CharacterStat[]>([]);
  const [perkOwnSurv, setPerkOwnSurv] = useState<PerkStat[]>([]);
  const [perkOwnKiller, setPerkOwnKiller] = useState<PerkStat[]>([]);
  const [perkOthersSurv, setPerkOthersSurv] = useState<PerkStat[]>([]);
  const [perkOthersKiller, setPerkOthersKiller] = useState<PerkStat[]>([]);
  const [communityData, setCommunityData] = useState<any>(null);
  const [inspectTarget, setInspectTarget] = useState<{ kind: string; value: string } | null>(initialInspect);
  const [inspection, setInspection] = useState<EntityInspection | null>(null);
  const [expandedSections, setExpandedSections] = useState<Record<string, boolean>>({});

  useEffect(() => {
    if (initialInspect) {
      setInspectTarget(initialInspect);
    }
  }, [initialInspect]);

  useEffect(() => {
    api.communityStats().then(setCommunityData).catch(() => {});
  }, [globalMode]);

  useEffect(() => {
    if (globalMode && communityData) {
      setCharSurv(
        (communityData.characters?.survivor || []).map((x: any) => ({
          character: x.value,
          role: "survivor",
          count: x.count,
          pct: x.pct,
          winrate: x.winrate,
          image: resolveAssetImage(wikiIndex, assets, "character", x.value),
        }))
      );
      setCharKiller(
        (communityData.characters?.killer || []).map((x: any) => ({
          character: x.value,
          role: "killer",
          count: x.count,
          pct: x.pct,
          winrate: x.winrate,
          image: resolveAssetImage(wikiIndex, assets, "character", x.value),
        }))
      );
      const kTot = (communityData.killers || []).reduce((s: number, x: any) => s + x.count, 0);
      setKillers(
        (communityData.killers || []).map((x: any) => ({
          killer: x.killer,
          count: x.count,
          pct: kTot ? Math.round((x.count * 1000) / kTot) / 10 : 0,
          winrate: x.winrate,
          escape_rate: 0,
          avg_kills: x.average_kills,
          image: resolveAssetImage(wikiIndex, assets, "character", x.killer),
        }))
      );
      setMaps(
        (communityData.maps || []).map((x: any) => ({
          map: x.value,
          count: x.count,
          pct: x.pct,
          winrate: x.winrate,
          surv_count: 0,
          killer_count: 0,
          image: resolveAssetImage(wikiIndex, assets, "map", x.value),
        }))
      );
      setPerkOwnSurv(
        (communityData.perks?.survivor || []).map((x: any) => ({
          perk: x.value,
          count: x.count,
          pct: x.pct,
          image: resolveAssetImage(wikiIndex, assets, "perk", x.value),
        }))
      );
      setPerkOwnKiller(
        (communityData.perks?.killer || []).map((x: any) => ({
          perk: x.value,
          count: x.count,
          pct: x.pct,
          image: resolveAssetImage(wikiIndex, assets, "perk", x.value),
        }))
      );
      return;
    }

    Promise.all([
      api.getKillers(false),
      api.getMaps(false),
      api.getCharacters("survivor", period),
      api.getCharacters("killer", period),
      api.getPerks("own-survivor", false, period),
      api.getPerks("own-killer", false, period),
      api.getPerks("others-survivor", false, period),
      api.getPerks("others-killer", false, period),
    ])
      .then(([k, m, cs, ck, pos, pok, pts, ptk]) => {
        setKillers(k);
        setMaps(m);
        setCharSurv(cs);
        setCharKiller(ck);
        setPerkOwnSurv(pos);
        setPerkOwnKiller(pok);
        setPerkOthersSurv(pts);
        setPerkOthersKiller(ptk);
      })
      .catch(() => {});
  }, [globalMode, period, communityData]);

  useEffect(() => {
    if (!inspectTarget) {
      setInspection(null);
      return;
    }
    api.inspectEntity(inspectTarget.kind, inspectTarget.value).then(setInspection).catch(() => {});
  }, [inspectTarget]);

  const findCommunityMatch = (kind: string, val: string) => {
    if (!communityData) return null;
    const t = val.toLowerCase();
    if (kind === "character") {
      return [...(communityData.characters?.survivor || []), ...(communityData.characters?.killer || [])].find(
        (c: any) => String(c.value || "").toLowerCase() === t
      );
    }
    if (kind === "killer") {
      return (communityData.killers || []).find((c: any) => String(c.killer || "").toLowerCase() === t);
    }
    if (kind === "map") {
      return (communityData.maps || []).find((c: any) => String(c.value || "").toLowerCase() === t);
    }
    if (kind === "perk") {
      return [...(communityData.perks?.survivor || []), ...(communityData.perks?.killer || [])].find(
        (c: any) => String(c.value || "").toLowerCase() === t
      );
    }
    return null;
  };

  const renderBars = (sectionId: string, items: any[], keyField: "character" | "perk" | "killer" | "map") => {
    const expanded = !!expandedSections[sectionId];
    const limit = globalMode ? 8 : 6;
    const visible = expanded ? items : items.slice(0, limit);
    return (
      <div class="bars">
        {visible.map((x) => {
          const val = x[keyField];
          const label = keyField === "perk" ? displayWikiName(wikiIndex, "perk", val) : val;
          const img =
            x.image ||
            resolveAssetImage(
              wikiIndex,
              assets,
              keyField === "killer" ? "character" : keyField,
              val
            );
          const active = inspectTarget?.kind === keyField && inspectTarget?.value === val;
          return (
            <div
              key={val}
              class={`bar${active ? " active-inspect" : ""}`}
              onClick={() =>
                setInspectTarget(active ? null : { kind: keyField, value: val })
              }
            >
              <div class="bar-top">
                <span class="bar-name">
                  {img ? (
                    <img class="thumb" loading="lazy" src={img} alt={label} />
                  ) : (
                    <div class="thumb-fallback">{String(label).slice(0, 2).toUpperCase()}</div>
                  )}
                  <span style={{ overflow: "hidden", textOverflow: "ellipsis" }}>{label}</span>
                </span>
                <div style={{ display: "flex", gap: "6px", alignItems: "center" }}>
                  <b>{fmtNum(x.count)}</b>
                  <span class="bar-badge">{x.pct}%</span>
                </div>
              </div>
              <div class="bar-sub">
                {x.winrate != null && <span class="bar-badge">WR: {x.winrate}%</span>}
                {x.avg_kills != null && <span class="bar-badge">Média: {x.avg_kills}K</span>}
                {x.top_killer && <span class="bar-badge">Killer +comum: {x.top_killer}</span>}
              </div>
              <div class="track">
                <div class="fill" style={{ width: `${Math.max(2, x.pct)}%` }} />
              </div>
            </div>
          );
        })}
        {items.length > limit && (
          <button
            onClick={() =>
              setExpandedSections({ ...expandedSections, [sectionId]: !expanded })
            }
          >
            {expanded ? "Mostrar menos" : `Ver todos (${items.length})`}
          </button>
        )}
      </div>
    );
  };

  const commMatch = inspectTarget ? findCommunityMatch(inspectTarget.kind, inspectTarget.value) : null;

  return (
    <div>
      <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", flexWrap: "wrap", gap: "6px", marginBottom: "10px" }}>
        <h2 style={{ margin: 0 }}>Destaques & Comunidade</h2>
        <div style={{ display: "flex", gap: "6px" }}>
          {!globalMode && (
            <div class="pill-group">
              <button class={`pill-btn${period === "all-time" ? " active" : ""}`} onClick={() => onPeriodChange("all-time")}>Geral</button>
              <button class={`pill-btn${period === "30-days" ? " active" : ""}`} onClick={() => onPeriodChange("30-days")}>30 Dias</button>
            </div>
          )}
          <div class="pill-group">
            <button class={`pill-btn${!globalMode ? " active" : ""}`} onClick={() => setGlobalMode(false)}>Meus Dados</button>
            <button class={`pill-btn${globalMode ? " active" : ""}`} onClick={() => setGlobalMode(true)}>Comunidade</button>
          </div>
        </div>
      </div>

      {inspectTarget && inspection && (
        <div class="card" style={{ borderColor: "var(--red)", marginBottom: "12px" }}>
          <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", marginBottom: "8px" }}>
            <div>
              <span class="card-label" style={{ color: "var(--red)" }}>Raio-X ({inspectTarget.kind})</span>
              <div style={{ fontSize: "15px", fontWeight: 800 }}>{inspectTarget.value}</div>
            </div>
            <div style={{ display: "flex", gap: "6px" }}>
              <button class="primary" onClick={() => onJumpToMatches(inspectTarget.value)}>
                Ver {inspection.total_matches} partida(s)
              </button>
              <button onClick={() => setInspectTarget(null)}>✕</button>
            </div>
          </div>

          {commMatch && (
            <div class="bar-sub" style={{ marginBottom: "8px" }}>
              <span class="bar-badge" style={{ borderColor: "var(--red)", color: "#fff" }}>
                Comunidade: {fmtNum(commMatch.count)} registros ({commMatch.pct}%)
              </span>
              {commMatch.winrate != null && (
                <span class="bar-badge">
                  Você vs Comunidade: {inspection.surv_matches ? Math.round((inspection.surv_escapes * 100) / inspection.surv_matches) : "-"}% vs {commMatch.winrate}%
                </span>
              )}
            </div>
          )}

          <div class="grid-4">
            <div class="card" style={{ padding: "7px", textAlign: "center" }}>
              <div class="card-label">Partidas</div>
              <b>{inspection.total_matches}</b>
            </div>
            <div class="card" style={{ padding: "7px", textAlign: "center" }}>
              <div class="card-label">Survivor</div>
              <b class="good">
                {inspection.surv_matches
                  ? `${Math.round((inspection.surv_escapes * 100) / inspection.surv_matches)}% (${inspection.surv_matches}p)`
                  : "-"}
              </b>
            </div>
            <div class="card" style={{ padding: "7px", textAlign: "center" }}>
              <div class="card-label">Killer</div>
              <b>
                {inspection.killer_matches
                  ? `${Math.round((inspection.killer_wins * 100) / inspection.killer_matches)}% (${inspection.killer_matches}p)`
                  : "-"}
              </b>
            </div>
            <div class="card" style={{ padding: "7px", textAlign: "center" }}>
              <div class="card-label">Média BP / Dur</div>
              <b>{fmtNum(inspection.avg_bp)} • {fmtDur(inspection.avg_duration_sec)}</b>
            </div>
          </div>
        </div>
      )}

      <h2>Personagens Mais Jogados</h2>
      <div class="grid-2">
        <div>
          <div class="card-label" style={{ color: "var(--red)", marginBottom: "6px" }}>Survivors</div>
          {renderBars("cs", charSurv, "character")}
        </div>
        <div>
          <div class="card-label" style={{ color: "var(--red)", marginBottom: "6px" }}>Killers</div>
          {renderBars("ck", charKiller, "character")}
        </div>
      </div>

      <h2>Perks Mais Usadas</h2>
      <div class="grid-2">
        <div>
          <div class="card-label" style={{ color: "var(--red)", marginBottom: "6px" }}>Survivor</div>
          {renderBars("pos", perkOwnSurv, "perk")}
        </div>
        <div>
          <div class="card-label" style={{ color: "var(--red)", marginBottom: "6px" }}>Killer</div>
          {renderBars("pok", perkOwnKiller, "perk")}
        </div>
      </div>

      {!globalMode && (
        <>
          <h2>Perks dos Outros Jogadores</h2>
          <div class="grid-2">
            <div>
              <div class="card-label" style={{ color: "var(--red)", marginBottom: "6px" }}>Survivor</div>
              {renderBars("pts", perkOthersSurv, "perk")}
            </div>
            <div>
              <div class="card-label" style={{ color: "var(--red)", marginBottom: "6px" }}>Killer</div>
              {renderBars("ptk", perkOthersKiller, "perk")}
            </div>
          </div>
        </>
      )}

      <h2>Killers mais encontrados</h2>
      {renderBars("k", killers, "killer")}

      <h2>Mapas recorrentes</h2>
      {renderBars("m", maps, "map")}
    </div>
  );
}
