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
  const [compact, setCompact] = useState(() => {
    const q = new URLSearchParams(window.location.search).get("compact");
    return q === "1" || window.innerWidth <= 760;
  });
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

    const onResize = () => {
      setCompact(window.innerWidth <= 760);
    };
    window.addEventListener("resize", onResize);

    return () => {
      window.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("resize", onResize);
      unsubs.forEach((u) => u());
    };
  }, []);

  useEffect(() => {
    if (!wikiData && (tab === "wiki" || tab === "matches" || tab === "analytics" || wikiTarget)) {
      api.getWikiCatalog(false).then(setWikiData).catch(() => {});
    }
  }, [tab, wikiTarget, wikiData]);

  const tabs: Array<{ id: TabId; label: string; subtitle: string; icon: string }> = [
    { id: "stats", label: "Resumo", subtitle: "Visão geral da conta, sessão 24h e evolução recente", icon: "◈" },
    { id: "analytics", label: "Análises", subtitle: "Tendências temporais, distribuição de kills, builds e matchups", icon: "◫" },
    { id: "trends", label: "Destaques", subtitle: "Rankings pessoais, dados da comunidade e Raio-X", icon: "★" },
    { id: "matches", label: "Partidas", subtitle: "Histórico completo com busca instantânea, filtros e notas", icon: "☰" },
    { id: "wiki", label: "Wiki", subtitle: "Enciclopédia de perks, addons, itens e personagens (PT-BR / EN)", icon: "▤" },
    { id: "settings", label: "Ajustes", subtitle: "Conta BHVR, temas, nuvem da comunidade e manutenção", icon: "⚙" },
  ];

  const activeTabMeta = tabs.find((t) => t.id === tab) ?? tabs[0];
  const dotClass = collector.collecting
    ? "status-dot collecting"
    : collector.loggedIn
      ? "status-dot online"
      : "status-dot";

  return (
    <div class={`app${compact ? " app-compact" : " app-wide"}`}>
      {compact ? (
        <>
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
        </>
      ) : (
        <aside class="sidebar">
          <div class="sidebar-brand">
            <i class="mark" />
            <span class="sidebar-title">DBD TRACKER</span>
            <div class={dotClass} title={collector.message} />
          </div>

          <button class="sidebar-search" onClick={() => setPaletteOpen(true)} title="Busca rápida global (Ctrl+K)">
            <span>Buscar...</span>
            <span class="kbd">Ctrl+K</span>
          </button>

          <nav class="sidebar-nav">
            {tabs.map((t) => (
              <button
                key={t.id}
                class={`sidebar-item${tab === t.id ? " active" : ""}`}
                onClick={() => setTab(t.id)}
              >
                <span class="sidebar-icon">{t.icon}</span>
                <span>{t.label}</span>
              </button>
            ))}
          </nav>

          <div class="sidebar-footer">
            <div class="sidebar-account">
              <div class="sidebar-account-row">
                <div class={dotClass} />
                <span class="sidebar-account-text" title={collector.message}>
                  {collector.loggedIn
                    ? collector.userEmail || "Sessão BHVR ativa"
                    : "BHVR desconectado"}
                </span>
              </div>
              <div class="sidebar-account-actions">
                <button
                  class="sidebar-mini-btn"
                  onClick={() => (collector.loggedIn ? api.collectNow() : api.showLogin())}
                >
                  {collector.loggedIn ? "Atualizar" : "Login BHVR"}
                </button>
                <button
                  class="sidebar-mini-btn"
                  onClick={async () => setCompact(await api.toggleSize())}
                  title="Alternar modo compacto"
                >
                  Compacto
                </button>
                <button
                  class="sidebar-mini-btn danger"
                  onClick={() => api.hideOverlay()}
                  title="Ocultar na bandeja (libera RAM)"
                >
                  Bandeja
                </button>
              </div>
            </div>
          </div>
        </aside>
      )}

      <main class="main-shell">
        {!compact && (
          <header class="page-header">
            <div>
              <h1 class="page-title">{activeTabMeta.label}</h1>
              <p class="page-subtitle">{activeTabMeta.subtitle}</p>
            </div>
            <div class="page-header-meta">
              <span class="status-pill" title={collector.message}>
                <i class={dotClass} />
                {collector.message}
              </span>
            </div>
          </header>
        )}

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
      </main>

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
