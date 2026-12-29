export interface Loadout {
  perks: string[];
  item?: string | null;
  addons: string[];
  offering?: string | null;
}

export interface KillerInfo {
  killer?: string | null;
  kills_count?: number | null;
  perks: string[];
  addons: string[];
  offering?: string | null;
}

export interface Participant {
  character?: string | null;
  role: string;
  result?: string | null;
  score?: number | null;
  perks: string[];
  item?: string | null;
  addons: string[];
  offering?: string | null;
  character_image?: string | null;
}

export interface MatchRecord {
  id: string;
  source_id?: string | null;
  played_at: string;
  role: "survivor" | "killer" | string;
  character?: string | null;
  map?: string | null;
  map_realm?: string | null;
  duration_sec?: number | null;
  result?: string | null;
  score?: number | null;
  game_type?: string | null;
  imported_at: string;
  user_email?: string | null;
  character_image?: string | null;
  map_image?: string | null;
  loadout: Loadout;
  killer_info?: KillerInfo | null;
  participants: Participant[];
  note?: string | null;
  tags: string[];
  is_win: boolean;
  is_draw: boolean;
}

export interface MatchQuery {
  search?: string | null;
  role?: string | null;
  result_filter?: string | null;
  game_type?: string | null;
  date_from?: string | null;
  date_to?: string | null;
  map?: string | null;
  killer?: string | null;
  character?: string | null;
  perk?: string | null;
  tag?: string | null;
  min_score?: number | null;
  min_duration_sec?: number | null;
  max_duration_sec?: number | null;
  sort_by?: "played_at_desc" | "played_at_asc" | "score_desc" | "duration_desc" | "kills_desc";
  limit?: number;
  offset?: number;
}

export interface FilteredSummary {
  total: number;
  surv_count: number;
  surv_escapes: number;
  surv_wins: number;
  killer_count: number;
  killer_wins: number;
  avg_score: number;
  avg_duration_sec: number;
  avg_kills: number;
}

export interface MatchPage {
  items: MatchRecord[];
  total_count: number;
  summary: FilteredSummary;
}

export interface FilterFacets {
  maps: string[];
  killers: string[];
  characters: string[];
  perks: string[];
  tags: string[];
}

export interface GlobalSearchResult {
  matches: MatchRecord[];
  maps: string[];
  killers: string[];
  characters: string[];
  perks: string[];
}

export interface OverviewStats {
  total_matches: number;
  survivor_matches: number;
  killer_matches: number;
  survivor_escape_rate: number;
  killer_4k_rate: number;
  survivor_winrate: number;
  killer_winrate: number;
  survivor_stats: string;
  killer_stats: string;
  average_score: number;
  total_duration_sec: number;
}

export interface NameCount {
  name: string;
  count: number;
}

export interface SessionStats {
  hours: number;
  total_matches: number;
  wins: number;
  draws: number;
  losses: number;
  surv_matches: number;
  surv_escapes: number;
  killer_matches: number;
  killer_wins: number;
  total_bp: number;
  total_duration_sec: number;
  current_streak_type: "win" | "draw" | "loss" | "none" | string;
  current_streak_count: number;
  best_win_streak: number;
  top_killers_today: NameCount[];
}

export interface TrendBucket {
  bucket: string;
  total: number;
  surv_matches: number;
  surv_escapes: number;
  surv_winrate: number;
  killer_matches: number;
  killer_wins: number;
  killer_winrate: number;
  killer_avg_kills: number;
  avg_score: number;
  total_score: number;
}

export interface HeatmapHourCell {
  weekday: number;
  hour: number;
  count: number;
  wins: number;
  winrate: number;
}

export interface HeatmapDayCell {
  date: string;
  count: number;
  wins: number;
  winrate: number;
}

export interface HeatmapResponse {
  by_hour: HeatmapHourCell[];
  by_day: HeatmapDayCell[];
}

export interface KillDistributionBucket {
  kills: number;
  killer_matches: number;
  survivor_matches: number;
}

export interface BuildStats {
  perks: string[];
  role: string;
  count: number;
  wins: number;
  winrate: number;
  escape_rate?: number | null;
  avg_kills?: number | null;
  avg_score: number;
}

export interface MatchupStats {
  primary: string;
  secondary: string;
  count: number;
  wins: number;
  winrate: number;
  escape_rate?: number | null;
  avg_kills?: number | null;
  avg_duration_sec: number;
}

export interface KillerStat {
  killer: string;
  count: number;
  pct: number;
  winrate: number;
  escape_rate: number;
  avg_kills: number;
  image?: string | null;
}

export interface MapStat {
  map: string;
  count: number;
  pct: number;
  winrate: number;
  surv_count: number;
  surv_winrate?: number | null;
  surv_escape_rate?: number | null;
  killer_count: number;
  killer_winrate?: number | null;
  avg_kills?: number | null;
  top_killer?: string | null;
  realm?: string | null;
  image?: string | null;
}

export interface PerkStat {
  perk: string;
  image?: string | null;
  count: number;
  pct: number;
  winrate?: number | null;
}

export interface CharacterStat {
  character: string;
  role: string;
  image?: string | null;
  count: number;
  pct: number;
  winrate?: number | null;
  hours?: number | null;
}

export interface OfficialSectionRow {
  section: string;
  period: string;
  role: string;
  captured_at: string;
  values: Record<string, number>;
}

export interface TopCharacterRow {
  section: string;
  period: string;
  role: string;
  character: string;
  captured_at: string;
  image?: string | null;
  values: Record<string, string | number>;
}

export interface AssetCatalog {
  characters: Record<string, string>;
  maps: Record<string, string>;
  perks: Record<string, string>;
  items: Record<string, string>;
  addons: Record<string, string>;
  offerings: Record<string, string>;
}

export interface EntityInspection {
  kind: string;
  value: string;
  total_matches: number;
  surv_matches: number;
  surv_escapes: number;
  surv_wins: number;
  killer_matches: number;
  killer_wins: number;
  avg_bp: number;
  avg_duration_sec: number;
  top_associations: NameCount[];
}

export interface CollectorStatus {
  message: string;
  loggedIn: boolean;
  collecting: boolean;
  lastRun?: string | null;
  userEmail?: string | null;
}

export interface CommunityStatus {
  configured: boolean;
  enabled: boolean;
  syncing: boolean;
  email?: string | null;
  pendingEmail?: string | null;
  officialEmail?: string | null;
  emailConfirmed: boolean;
  message: string;
}

export interface PublicSettings {
  overlayCorner: string;
  overlayOpacity: number;
  overlaySize: number;
  mapCheckEnabled: boolean;
  mapCheckLanguage: string;
  shortcutToggleOverlay: string;
  shortcutToggleClicks: string;
  shortcutCloseMap: string;
  alwaysOnTop: boolean;
  startWithSystem: boolean;
  startMinimized: boolean;
  hibernateWhenHidden: boolean;
  collectorIntervalSec: number;
  theme: string;
  communityOptIn: boolean;
  userEmail?: string | null;
  provider: string;
  wikiLanguage: string;
}

export interface DbStats {
  db_size_bytes: number;
  wal_size_bytes: number;
  community_session_size_bytes: number;
  matches_count: number;
  participants_count: number;
  notes_count: number;
  raw_json_bytes: number;
  compressed_raw_count: number;
  uncompressed_raw_count: number;
  image_cache_bytes: number;
}

export interface WikiSearchItem {
  id: string;
  kind: string;
  name: string;
  name_pt?: string | null;
  role?: string | null;
  owner?: string | null;
  owner_pt?: string | null;
  rarity?: string | null;
  description: string;
  image?: string | null;
}

export interface WikiCatalogData {
  perks: Record<string, any>;
  addons: Record<string, any>;
  items: Record<string, any>;
  offerings: Record<string, any>;
  characters: Record<string, any>;
  updatedAt?: string | null;
}

export interface UpdaterState {
  status: string;
  currentVersion: string;
  latestVersion?: string | null;
  releaseUrl: string;
  progress: number;
  canAutoInstall: boolean;
  message: string;
  error?: string | null;
}
