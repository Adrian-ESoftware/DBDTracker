import type {
  AssetCatalog,
  BuildStats,
  CharacterStat,
  CollectorStatus,
  CommunityStatus,
  DbStats,
  EntityInspection,
  FilterFacets,
  GlobalSearchResult,
  HeatmapResponse,
  KillDistributionBucket,
  KillerStat,
  MapStat,
  MatchPage,
  MatchQuery,
  MatchupStats,
  OfficialSectionRow,
  OverviewStats,
  PerkStat,
  PublicSettings,
  SessionStats,
  TopCharacterRow,
  TrendBucket,
  UpdaterState,
  WikiCatalogData,
  WikiSearchItem,
} from "./types";

export type UnlistenFn = () => void;

function getToken(): string {
  const params = new URLSearchParams(window.location.search);
  const fromUrl = params.get("token");
  if (fromUrl) {
    sessionStorage.setItem("dbd_token", fromUrl);
    return fromUrl;
  }
  return sessionStorage.getItem("dbd_token") ?? "";
}

async function rpc<T>(cmd: string, args: Record<string, unknown> = {}): Promise<T> {
  const resp = await fetch("/api/rpc", {
    method: "POST",
    headers: {
      "Content-Type": "application/json",
      "X-DBD-Token": getToken(),
    },
    body: JSON.stringify({ cmd, args }),
  });
  if (!resp.ok) {
    const txt = await resp.text().catch(() => resp.statusText);
    throw new Error(txt || `HTTP ${resp.status}`);
  }
  const text = await resp.text();
  if (!text) return undefined as T;
  return JSON.parse(text) as T;
}

type EventHandler = (payload: any) => void;
const listeners = new Map<string, Set<EventHandler>>();
let sse: EventSource | null = null;

function ensureSse() {
  if (sse) return;
  const token = encodeURIComponent(getToken());
  sse = new EventSource(`/api/events?token=${token}`);
  for (const evName of [
    "collector-status",
    "community-status",
    "data-changed",
    "updater-status",
  ]) {
    sse.addEventListener(evName, (ev: MessageEvent) => {
      let payload: any = null;
      try {
        payload = ev.data ? JSON.parse(ev.data) : null;
      } catch {
        payload = ev.data;
      }
      const set = listeners.get(evName);
      if (set) {
        set.forEach((fn) => fn(payload));
      }
    });
  }
}

async function listen<T>(eventName: string, cb: (payload: T) => void): Promise<UnlistenFn> {
  ensureSse();
  let set = listeners.get(eventName);
  if (!set) {
    set = new Set();
    listeners.set(eventName, set);
  }
  set.add(cb as EventHandler);
  return () => {
    set?.delete(cb as EventHandler);
  };
}

export const api = {
  hideOverlay: () => rpc<void>("hide_overlay"),
  toggleSize: () => rpc<boolean>("toggle_size"),
  toggleClicks: () => rpc<boolean>("toggle_clicks"),
  getOverlaySettings: () => rpc<PublicSettings>("get_overlay_settings"),
  saveOverlaySettings: (settings: Partial<PublicSettings>) =>
    rpc<PublicSettings>("save_overlay_settings", { settings }),
  showMapPreview: () => rpc<boolean>("show_map_preview_cmd"),
  mapCheckStatus: () => rpc<any>("map_check_status"),

  showLogin: () => rpc<void>("show_login"),
  finishLogin: () => rpc<CollectorStatus>("finish_login"),
  collectNow: () => rpc<CollectorStatus>("collect_now"),
  clearLogin: () => rpc<void>("clear_login"),
  collectorStatus: () => rpc<CollectorStatus>("collector_status"),

  getOverview: () => rpc<OverviewStats>("get_overview"),
  getSessionStats: (hours = 24) => rpc<SessionStats>("get_session_stats", { hours }),
  getTrends: (granularity: "day" | "week" | "month" = "day", days?: number) =>
    rpc<TrendBucket[]>("get_trends", { granularity, days: days ?? null }),
  getActivityHeatmap: (days = 180) =>
    rpc<HeatmapResponse>("get_activity_heatmap", { days }),
  getKillDistribution: () => rpc<KillDistributionBucket[]>("get_kill_distribution"),
  getBuilds: (role = "all", minMatches = 1) =>
    rpc<BuildStats[]>("get_builds", { role, minMatches }),
  getMatchups: (mode: "killer_x_map" | "char_x_killer" = "killer_x_map", minMatches = 1) =>
    rpc<MatchupStats[]>("get_matchups", { mode, minMatches }),

  getKillers: (global = false) => rpc<KillerStat[]>("get_killers", { global }),
  getMaps: (global = false) => rpc<MapStat[]>("get_maps", { global }),
  getPerks: (scope = "all", global = false, period = "all-time") =>
    rpc<PerkStat[]>("get_perks", { scope, global, period }),
  getCharacters: (role = "all", period = "all-time") =>
    rpc<CharacterStat[]>("get_characters", { role, period }),
  getOfficialSections: () => rpc<OfficialSectionRow[]>("get_official_sections"),
  getTopCharacters: () => rpc<TopCharacterRow[]>("get_top_characters"),
  getAssets: () => rpc<AssetCatalog>("get_assets"),
  inspectEntity: (kind: string, value: string) =>
    rpc<EntityInspection>("inspect_entity", { kind, value }),

  queryMatches: (query: MatchQuery) => rpc<MatchPage>("query_matches", { query }),
  getFilterFacets: () => rpc<FilterFacets>("get_filter_facets"),
  globalSearch: (query: string) => rpc<GlobalSearchResult>("global_search", { query }),
  saveMatchNote: (matchId: string, note: string, tags: string[]) =>
    rpc("save_match_note", { matchId, note, tags }),

  getWikiCatalog: (refresh = false) =>
    rpc<WikiCatalogData>("get_wiki_catalog", { refresh }),
  searchWiki: (query: string, kind?: string, role?: string, limit = 100) =>
    rpc<WikiSearchItem[]>("search_wiki", {
      query,
      kind: kind ?? null,
      role: role ?? null,
      limit,
    }),
  translateWikiItem: (kind: string, id: string, name: string, description: string) =>
    rpc<{ name: string; description: string; cached: boolean }>("translate_wiki_item", {
      kind,
      id,
      name,
      description,
    }),

  communityStatus: () => rpc<CommunityStatus>("community_status"),
  communityStats: () => rpc<any>("community_stats"),
  setCommunityOptIn: (enabled: boolean) =>
    rpc<CommunityStatus>("set_community_opt_in", { enabled }),
  linkCommunityEmail: (email: string) =>
    rpc<any>("link_community_email", { email }),
  restoreCommunityMatches: () => rpc<any>("restore_community_matches"),
  getCloudBackupSummary: () => rpc<any>("get_cloud_backup_summary"),
  recoverCommunityAccount: (email: string) =>
    rpc<any>("recover_community_account", { email }),

  getDbStats: () => rpc<DbStats>("get_db_stats"),
  createManualBackup: () => rpc<string>("create_manual_backup"),
  compactDatabase: () => rpc<any>("compact_database"),
  cleanupCommunitySession: () => rpc<any>("cleanup_community_session"),
  exportMatches: (query: MatchQuery, format: "csv" | "json") =>
    rpc<{ path: string; count: number }>("export_matches", { query, format }),
  clearImageCache: () => rpc<number>("clear_image_cache"),

  updaterStatus: () => rpc<UpdaterState>("updater_status"),
  checkForUpdates: () => rpc<UpdaterState>("check_updates_cmd"),
  installUpdate: () => rpc<any>("install_update"),
  openReleasePage: () => rpc<void>("open_release_page"),

  onCollectorStatus: (cb: (s: CollectorStatus) => void): Promise<UnlistenFn> =>
    listen<CollectorStatus>("collector-status", cb),
  onCommunityStatus: (cb: (s: CommunityStatus) => void): Promise<UnlistenFn> =>
    listen<CommunityStatus>("community-status", cb),
  onDataChanged: (cb: (p: any) => void): Promise<UnlistenFn> =>
    listen("data-changed", cb),
  onUpdaterStatus: (cb: (u: UpdaterState) => void): Promise<UnlistenFn> =>
    listen<UpdaterState>("updater-status", cb),
};
