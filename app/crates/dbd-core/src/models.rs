use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Loadout {
    #[serde(default)]
    pub perks: Vec<String>,
    #[serde(default)]
    pub item: Option<String>,
    #[serde(default)]
    pub addons: Vec<String>,
    #[serde(default)]
    pub offering: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct KillerInfo {
    #[serde(default)]
    pub killer: Option<String>,
    #[serde(default)]
    pub kills_count: Option<i64>,
    #[serde(default)]
    pub perks: Vec<String>,
    #[serde(default)]
    pub addons: Vec<String>,
    #[serde(default)]
    pub offering: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Participant {
    #[serde(default)]
    pub character: Option<String>,
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub result: Option<String>,
    #[serde(default)]
    pub score: Option<i64>,
    #[serde(default)]
    pub perks: Vec<String>,
    #[serde(default)]
    pub item: Option<String>,
    #[serde(default)]
    pub addons: Vec<String>,
    #[serde(default)]
    pub offering: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub character_image: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MatchInput {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub source_id: Option<String>,
    pub played_at: String,
    pub role: String,
    #[serde(default)]
    pub character: Option<String>,
    #[serde(default)]
    pub map: Option<String>,
    #[serde(default)]
    pub map_realm: Option<String>,
    #[serde(default)]
    pub duration_sec: Option<i64>,
    #[serde(default)]
    pub result: Option<String>,
    #[serde(default)]
    pub score: Option<i64>,
    #[serde(default)]
    pub game_type: Option<String>,
    #[serde(default)]
    pub loadout: Option<Loadout>,
    #[serde(default)]
    pub killer_info: Option<KillerInfo>,
    #[serde(default)]
    pub participants: Vec<Participant>,
    #[serde(default)]
    pub raw: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MatchNote {
    pub match_id: String,
    pub note: String,
    pub tags: Vec<String>,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MatchRecord {
    pub id: String,
    pub source_id: Option<String>,
    pub played_at: String,
    pub role: String,
    pub character: Option<String>,
    pub map: Option<String>,
    pub map_realm: Option<String>,
    pub duration_sec: Option<i64>,
    pub result: Option<String>,
    pub score: Option<i64>,
    pub game_type: Option<String>,
    pub imported_at: String,
    pub user_email: Option<String>,
    pub character_image: Option<String>,
    pub map_image: Option<String>,
    pub loadout: Loadout,
    pub killer_info: Option<KillerInfo>,
    pub participants: Vec<Participant>,
    pub note: Option<String>,
    pub tags: Vec<String>,
    pub is_win: bool,
    pub is_draw: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IngestResult {
    pub received: usize,
    pub inserted: usize,
    pub updated: usize,
    pub changed_matches: Vec<MatchInput>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SortBy {
    #[default]
    PlayedAtDesc,
    PlayedAtAsc,
    ScoreDesc,
    DurationDesc,
    KillsDesc,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct MatchQuery {
    #[serde(default)]
    pub search: Option<String>,
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default)]
    pub result_filter: Option<String>,
    #[serde(default)]
    pub game_type: Option<String>,
    #[serde(default)]
    pub date_from: Option<String>,
    #[serde(default)]
    pub date_to: Option<String>,
    #[serde(default)]
    pub map: Option<String>,
    #[serde(default)]
    pub killer: Option<String>,
    #[serde(default)]
    pub character: Option<String>,
    #[serde(default)]
    pub perk: Option<String>,
    #[serde(default)]
    pub tag: Option<String>,
    #[serde(default)]
    pub min_score: Option<i64>,
    #[serde(default)]
    pub min_duration_sec: Option<i64>,
    #[serde(default)]
    pub max_duration_sec: Option<i64>,
    #[serde(default)]
    pub sort_by: SortBy,
    #[serde(default = "default_limit")]
    pub limit: u32,
    #[serde(default)]
    pub offset: u32,
}

fn default_limit() -> u32 {
    30
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct FilteredSummary {
    pub total: usize,
    pub surv_count: usize,
    pub surv_escapes: usize,
    pub surv_wins: usize,
    pub killer_count: usize,
    pub killer_wins: usize,
    pub avg_score: i64,
    pub avg_duration_sec: i64,
    pub avg_kills: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MatchPage {
    pub items: Vec<MatchRecord>,
    pub total_count: usize,
    pub summary: FilteredSummary,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct FilterFacets {
    pub maps: Vec<String>,
    pub killers: Vec<String>,
    pub characters: Vec<String>,
    pub perks: Vec<String>,
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct GlobalSearchResult {
    pub matches: Vec<MatchRecord>,
    pub maps: Vec<String>,
    pub killers: Vec<String>,
    pub characters: Vec<String>,
    pub perks: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct OverviewStats {
    pub total_matches: usize,
    pub survivor_matches: usize,
    pub killer_matches: usize,
    pub survivor_escape_rate: f64,
    pub killer_4k_rate: f64,
    pub survivor_winrate: i64,
    pub killer_winrate: i64,
    pub survivor_stats: String,
    pub killer_stats: String,
    pub average_score: i64,
    pub total_duration_sec: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SessionStats {
    pub hours: i64,
    pub total_matches: usize,
    pub wins: usize,
    pub draws: usize,
    pub losses: usize,
    pub surv_matches: usize,
    pub surv_escapes: usize,
    pub killer_matches: usize,
    pub killer_wins: usize,
    pub total_bp: i64,
    pub total_duration_sec: i64,
    pub current_streak_type: String,
    pub current_streak_count: usize,
    pub best_win_streak: usize,
    pub top_killers_today: Vec<NameCount>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NameCount {
    pub name: String,
    pub count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrendBucket {
    pub bucket: String,
    pub total: usize,
    pub surv_matches: usize,
    pub surv_escapes: usize,
    pub surv_winrate: f64,
    pub killer_matches: usize,
    pub killer_wins: usize,
    pub killer_winrate: f64,
    pub killer_avg_kills: f64,
    pub avg_score: i64,
    pub total_score: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HeatmapHourCell {
    pub weekday: u8,
    pub hour: u8,
    pub count: usize,
    pub wins: usize,
    pub winrate: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HeatmapDayCell {
    pub date: String,
    pub count: usize,
    pub wins: usize,
    pub winrate: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct HeatmapResponse {
    pub by_hour: Vec<HeatmapHourCell>,
    pub by_day: Vec<HeatmapDayCell>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KillDistributionBucket {
    pub kills: i64,
    pub killer_matches: usize,
    pub survivor_matches: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BuildStats {
    pub perks: Vec<String>,
    pub role: String,
    pub count: usize,
    pub wins: usize,
    pub winrate: f64,
    pub escape_rate: Option<f64>,
    pub avg_kills: Option<f64>,
    pub avg_score: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MatchupStats {
    pub primary: String,
    pub secondary: String,
    pub count: usize,
    pub wins: usize,
    pub winrate: f64,
    pub escape_rate: Option<f64>,
    pub avg_kills: Option<f64>,
    pub avg_duration_sec: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KillerStat {
    pub killer: String,
    pub count: usize,
    pub pct: f64,
    pub winrate: i64,
    pub escape_rate: i64,
    pub avg_kills: f64,
    pub image: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MapStat {
    pub map: String,
    pub count: usize,
    pub pct: f64,
    pub winrate: i64,
    pub surv_count: usize,
    pub surv_winrate: Option<i64>,
    pub surv_escape_rate: Option<i64>,
    pub killer_count: usize,
    pub killer_winrate: Option<i64>,
    pub avg_kills: Option<f64>,
    pub top_killer: Option<String>,
    pub realm: Option<String>,
    pub image: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PerkStat {
    pub perk: String,
    pub image: Option<String>,
    pub count: usize,
    pub pct: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub winrate: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CharacterStat {
    pub character: String,
    pub role: String,
    pub image: Option<String>,
    pub count: usize,
    pub pct: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub winrate: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hours: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OfficialSectionRow {
    pub section: String,
    pub period: String,
    pub role: String,
    pub captured_at: String,
    pub values: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TopCharacterRow {
    pub section: String,
    pub period: String,
    pub role: String,
    pub character: String,
    pub captured_at: String,
    pub image: Option<String>,
    pub values: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct AssetCatalog {
    pub characters: BTreeMap<String, String>,
    pub maps: BTreeMap<String, String>,
    pub perks: BTreeMap<String, String>,
    pub items: BTreeMap<String, String>,
    pub addons: BTreeMap<String, String>,
    pub offerings: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EntityInspection {
    pub kind: String,
    pub value: String,
    pub total_matches: usize,
    pub surv_matches: usize,
    pub surv_escapes: usize,
    pub surv_wins: usize,
    pub killer_matches: usize,
    pub killer_wins: usize,
    pub avg_bp: i64,
    pub avg_duration_sec: i64,
    pub top_associations: Vec<NameCount>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SnapshotInput {
    pub source_url: String,
    pub kind: String,
    pub captured_at: String,
    pub raw: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OfficialSectionsInput {
    pub section: String,
    pub captured_at: String,
    pub data: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DbStats {
    pub db_size_bytes: u64,
    pub wal_size_bytes: u64,
    pub community_session_size_bytes: u64,
    pub matches_count: usize,
    pub participants_count: usize,
    pub notes_count: usize,
    pub raw_json_bytes: u64,
    pub compressed_raw_count: usize,
    pub uncompressed_raw_count: usize,
    pub image_cache_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompactionReport {
    pub before_bytes: u64,
    pub after_bytes: u64,
    pub compressed_rows: usize,
    pub pruned_snapshots: usize,
}
