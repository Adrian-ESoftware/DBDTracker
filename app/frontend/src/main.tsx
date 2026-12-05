import { render } from "preact";
import { useEffect, useMemo, useState } from "preact/hooks";
import { api } from "./api";
import { CommandPalette } from "./components/CommandPalette";
import { Titlebar } from "./components/Titlebar";
import { WikiModal } from "./components/WikiModal";
import { AnalyticsPage } from "./pages/AnalyticsPage";
import { MatchesPage } from "./pages/MatchesPage";
import { SettingsPage } from "./pages/SettingsPage";
import { StatusPage } from "./pages/StatusPage";
import { TrendsPage } from "./pages/TrendsPage";
import { WikiPage } from "./pages/WikiPage";
import "./styles/theme.css";
import type {
  AssetCatalog,
  CollectorStatus,
  CommunityStatus,
  OfficialSectionRow,
  OverviewStats,
  SessionStats,
  TopCharacterRow,
  TrendBucket,
  UpdaterState,
  WikiCatalogData,
} from "./types";
import { buildWikiIndex } from "./utils/wiki";

type TabId = "stats" | "analytics" | "trends" | "matches" | "wiki" | "settings";

function App() {
  const [tab, setTab] = useState<TabId>("stats");
  const [compact, setCompact] = useState(true);
  const [period, setPeriod] = useState<"all-time" | "30-days">("all-time");
  const [collector, setCollector] = useState<CollectorStatus>({
    message: "Iniciando...",
    loggedIn: false,
    collecting: false,
  });
  const [community, setCommunity] = useState<CommunityStatus>({
    configured: true,
    enabled: false,
    syncing: false,
    emailConfirmed: false,
    message: "",
  });
  const [updater, setUpdater] = useState<UpdaterState | null>(null);
  const [overview, setOverview] = useState<OverviewStats | null>(null);
  const [session, setSession] = useState<SessionStats | null>(null);
  const [sections, setSections] = useState<OfficialSectionRow[]>([]);
  const [topChars, setTopChars] = useState<TopCharacterRow[]>([]);
  const [trends, setTrends] = useState<TrendBucket[]>([]);
  const [assets, setAssets] = useState<AssetCatalog | null>(null);
  const [wikiData, setWikiData] = useState<WikiCatalogData | null>(null);
  const [wikiTarget, setWikiTarget] = useState<{ kind: string; id: string } | null>(null);
  const [wikiLang, setWikiLang] = useState<"pt-br" | "en">("pt-br");
  const [paletteOpen, setPaletteOpen] = useState(false);
  const [externalSearch, setExternalSearch] = useState<string | null>(null);
  const [inspectFromPalette, setInspectFromPalette] = useState<{ kind: string; value: string } | null>(null);
  const [refreshTick, setRefreshTick] = useState(0);

  const wikiIndex = useMemo(() => buildWikiIndex(wikiData), [wikiData]);

  const applyTheme = (t: string) => {
    const allowed = ["blood", "ocean", "forest", "amber"];
    document.documentElement.dataset.theme = allowed.includes(t) ? t : "blood";
  };

  const refreshSummaryData = () => {
    Promise.all([
      api.getOverview(),
      api.getSessionStats(24),
      api.getOfficialSections(),
      api.getTopCharacters(),
      api.getTrends("day", 30),
      api.getAssets(),
    ])
      .then(([ov, sess, secs, tc, tr, as]) => {
        setOverview(ov);
        setSession(sess);
        setSections(secs);
        setTopChars(tc);
        setTrends(tr);
        setAssets(as);
      })
      .catch(() => {});
  };

  useEffect(() => {
    api
      .getOverlaySettings()
      .then((s) => {
        applyTheme(s.theme);
        if (s.wikiLanguage === "en") setWikiLang("en");
      })
      .catch(() => {});
    api.collectorStatus().then(setCollector).catch(() => {});
    api.communityStatus().then(setCommunity).catch(() => {});
    api.updaterStatus().then(setUpdater).catch(() => {});
    api.getWikiCatalog(false).then(setWikiData).catch(() => {});
    refreshSummaryData();

    const unsubs: Array<() => void> = [];
    api.onCollectorStatus((st) => setCollector(st)).then((u) => unsubs.push(u));
    api.onCommunityStatus((st) => setCommunity(st)).then((u) => unsubs.push(u));
    api.onUpdaterStatus((st) => setUpdater(st)).then((u) => unsubs.push(u));
    api
      .onDataChanged(() => {
        refreshSummaryData();
        setRefreshTick((t) => t + 1);
      })
      .then((u) => unsubs.push(u));

    const onKeyDown = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        setPaletteOpen((v) => !v);
      }
    };
    window.addEventListener("keydown", onKeyDown);

    return () => {
      window.removeEventListener("keydown", onKeyDown);
      unsubs.forEach((u) => u());
    };
  }, []);

  const tabs: Array<{ id: TabId; label: string }> = [
    { id: "stats", label: "Status" },
    { id: "analytics", label: "Análises" },
    { id: "trends", label: "Destaques" },
    { id: "matches", label: "Partidas" },
    { id: "wiki", label: "Wiki" },
    { id: "settings", label: "Config" },
  ];

  return (
    <div class="app">
      <Titlebar
        status={collector}
        compact={compact}
        onToggleSize={async () => setCompact(await api.toggleSize())}
        onHide={() => api.hideOverlay()}
        onOpenPalette={() => setPaletteOpen(true)}
      />

      <div class="tabs">
        {tabs.map((t) => (
          <div key={t.id} class={`tab${tab === t.id ? " active" : ""}`} onClick={() => setTab(t.id)}>
            {t.label}
          </div>
        ))}
      </div>

      <div class="content">
        {tab === "stats" && (
          <StatusPage
            overview={overview}
            session={session}
            sections={sections}
            topChars={topChars}
            trends={trends}
            period={period}
            collector={collector}
            onPeriodChange={setPeriod}
          />
        )}

        {tab === "analytics" && (
          <AnalyticsPage
            wikiIndex={wikiIndex}
            assets={assets}
            onOpenWiki={(kind, id) => setWikiTarget({ kind, id })}
          />
        )}

        {tab === "trends" && (
          <TrendsPage
            wikiIndex={wikiIndex}
            assets={assets}
            period={period}
            onPeriodChange={setPeriod}
            initialInspect={inspectFromPalette}
            onJumpToMatches={(q) => {
              setExternalSearch(q);
              setTab("matches");
            }}
          />
        )}

        {tab === "matches" && (
          <MatchesPage
            wikiIndex={wikiIndex}
            assets={assets}
            externalSearch={externalSearch}
            onClearExternalSearch={() => setExternalSearch(null)}
            onOpenWiki={(kind, id) => setWikiTarget({ kind, id })}
            refreshTick={refreshTick}
          />
        )}

        {tab === "wiki" && (
          <WikiPage
            wikiLang={wikiLang}
            onWikiLangChange={(lang) => {
              setWikiLang(lang);
              api.saveOverlaySettings({ wikiLanguage: lang }).catch(() => {});
            }}
            onOpenWiki={(kind, id) => setWikiTarget({ kind, id })}
          />
        )}

        {tab === "settings" && (
          <SettingsPage
            collector={collector}
            community={community}
            updater={updater}
            onThemeChange={applyTheme}
          />
        )}
      </div>

      <WikiModal
        target={wikiTarget}
        wikiIndex={wikiIndex}
        assets={assets}
        wikiLang={wikiLang}
        onWikiLangChange={(lang) => {
          setWikiLang(lang);
          api.saveOverlaySettings({ wikiLanguage: lang }).catch(() => {});
        }}
        onClose={() => setWikiTarget(null)}
        onJumpToMatches={(q) => {
          setExternalSearch(q);
          setTab("matches");
        }}
      />

      <CommandPalette
        open={paletteOpen}
        onClose={() => setPaletteOpen(false)}
        onSelectFilter={(patch) => {
          if (patch.search) setExternalSearch(patch.search);
          setTab("matches");
        }}
        onInspectEntity={(kind, value) => {
          setInspectFromPalette({ kind, value });
          setTab("trends");
        }}
        onOpenWiki={(kind, name) => setWikiTarget({ kind, id: name })}
      />
    </div>
  );
}

render(<App />, document.getElementById("app")!);
