import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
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

export const api = {
  hideOverlay: () => invoke<void>("hide_overlay"),
  toggleSize: () => invoke<boolean>("toggle_size"),
  toggleClicks: () => invoke<boolean>("toggle_clicks"),
  getOverlaySettings: () => invoke<PublicSettings>("get_overlay_settings"),
  saveOverlaySettings: (settings: Partial<PublicSettings>) =>
    invoke<PublicSettings>("save_overlay_settings", { settings }),
  showMapPreview: () => invoke<boolean>("show_map_preview_cmd"),
  mapCheckStatus: () => invoke<any>("map_check_status"),

  showLogin: () => invoke<void>("show_login"),
  finishLogin: () => invoke<CollectorStatus>("finish_login"),
  collectNow: () => invoke<CollectorStatus>("collect_now"),
  clearLogin: () => invoke<void>("clear_login"),
  collectorStatus: () => invoke<CollectorStatus>("collector_status"),

  getOverview: () => invoke<OverviewStats>("get_overview"),
  getSessionStats: (hours = 24) => invoke<SessionStats>("get_session_stats", { hours }),
  getTrends: (granularity: "day" | "week" | "month" = "day", days?: number) =>
    invoke<TrendBucket[]>("get_trends", { granularity, days: days ?? null }),
  getActivityHeatmap: (days = 180) =>
    invoke<HeatmapResponse>("get_activity_heatmap", { days }),
  getKillDistribution: () => invoke<KillDistributionBucket[]>("get_kill_distribution"),
  getBuilds: (role = "all", minMatches = 1) =>
    invoke<BuildStats[]>("get_builds", { role, minMatches }),
  getMatchups: (mode: "killer_x_map" | "char_x_killer" = "killer_x_map", minMatches = 1) =>
    invoke<MatchupStats[]>("get_matchups", { mode, minMatches }),

  getKillers: (global = false) => invoke<KillerStat[]>("get_killers", { global }),
  getMaps: (global = false) => invoke<MapStat[]>("get_maps", { global }),
  getPerks: (scope = "all", global = false, period = "all-time") =>
    invoke<PerkStat[]>("get_perks", { scope, global, period }),
  getCharacters: (role = "all", period = "all-time") =>
    invoke<CharacterStat[]>("get_characters", { role, period }),
  getOfficialSections: () => invoke<OfficialSectionRow[]>("get_official_sections"),
  getTopCharacters: () => invoke<TopCharacterRow[]>("get_top_characters"),
  getAssets: () => invoke<AssetCatalog>("get_assets"),
  inspectEntity: (kind: string, value: string) =>
    invoke<EntityInspection>("inspect_entity", { kind, value }),

  queryMatches: (query: MatchQuery) => invoke<MatchPage>("query_matches", { query }),
  getFilterFacets: () => invoke<FilterFacets>("get_filter_facets"),
  globalSearch: (query: string) => invoke<GlobalSearchResult>("global_search", { query }),
  saveMatchNote: (matchId: string, note: string, tags: string[]) =>
    invoke("save_match_note", { matchId, note, tags }),

  getWikiCatalog: (refresh = false) =>
    invoke<WikiCatalogData>("get_wiki_catalog", { refresh }),
  searchWiki: (query: string, kind?: string, role?: string, limit = 100) =>
    invoke<WikiSearchItem[]>("search_wiki", {
      query,
      kind: kind ?? null,
      role: role ?? null,
      limit,
    }),
  translateWikiItem: (kind: string, id: string, name: string, description: string) =>
    invoke<{ name: string; description: string; cached: boolean }>("translate_wiki_item", {
      kind,
      id,
      name,
      description,
    }),

  communityStatus: () => invoke<CommunityStatus>("community_status"),
  communityStats: () => invoke<any>("community_stats"),
  setCommunityOptIn: (enabled: boolean) =>
    invoke<CommunityStatus>("set_community_opt_in", { enabled }),
  linkCommunityEmail: (email: string) =>
    invoke<any>("link_community_email", { email }),
  restoreCommunityMatches: () => invoke<any>("restore_community_matches"),
  getCloudBackupSummary: () => invoke<any>("get_cloud_backup_summary"),
  recoverCommunityAccount: (email: string) =>
    invoke<any>("recover_community_account", { email }),

  getDbStats: () => invoke<DbStats>("get_db_stats"),
  createManualBackup: () => invoke<string>("create_manual_backup"),
  compactDatabase: () => invoke<any>("compact_database"),
  cleanupCommunitySession: () => invoke<any>("cleanup_community_session"),
  exportMatches: (query: MatchQuery, format: "csv" | "json") =>
    invoke<{ path: string; count: number }>("export_matches", { query, format }),
  clearImageCache: () => invoke<number>("clear_image_cache"),

  updaterStatus: () => invoke<UpdaterState>("updater_status"),
  checkForUpdates: () => invoke<UpdaterState>("check_updates_cmd"),
  openReleasePage: () => invoke<void>("open_release_page"),

  onCollectorStatus: (cb: (s: CollectorStatus) => void): Promise<UnlistenFn> =>
    listen<CollectorStatus>("collector-status", (e) => cb(e.payload)),
  onCommunityStatus: (cb: (s: CommunityStatus) => void): Promise<UnlistenFn> =>
    listen<CommunityStatus>("community-status", (e) => cb(e.payload)),
  onDataChanged: (cb: (p: any) => void): Promise<UnlistenFn> =>
    listen("data-changed", (e) => cb(e.payload)),
  onUpdaterStatus: (cb: (u: UpdaterState) => void): Promise<UnlistenFn> =>
    listen<UpdaterState>("updater-status", (e) => cb(e.payload)),
};
