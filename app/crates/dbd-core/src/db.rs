use crate::models::{
    AssetCatalog, IngestResult, KillerInfo, Loadout, MatchInput, OfficialSectionRow,
    OfficialSectionsInput, Participant, SnapshotInput, TopCharacterRow,
};
use chrono::Utc;
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

pub const CURRENT_SCHEMA_VERSION: i32 = 1;
pub const ASSET_BASE: &str = "https://assets.live.bhvraccount.com/";

pub struct Database {
    pub conn: Connection,
    pub path: Option<PathBuf>,
    pub user_email: Option<String>,
}

pub fn asset_url(path: &str) -> Option<String> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        None
    } else if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        Some(trimmed.to_string())
    } else {
        Some(format!("{ASSET_BASE}{}", trimmed.trim_start_matches('/')))
    }
}

pub fn is_player_escaped(result: Option<&str>) -> bool {
    let Some(r) = result else {
        return false;
    };
    let lower = r.to_ascii_lowercase();
    lower.contains("escaped")
        || lower.contains("escape")
        || lower.contains("fugiu")
        || lower.contains("win")
        || lower.contains("victory")
}

pub fn parse_kills_from_result(result: Option<&str>) -> Option<i64> {
    let r = result?.trim();
    let bytes = r.as_bytes();
    if bytes.len() == 2 && bytes[0].is_ascii_digit() && bytes[1].eq_ignore_ascii_case(&b'k') {
        return Some((bytes[0] - b'0') as i64);
    }
    None
}

pub fn compute_outcome(
    role: &str,
    result: Option<&str>,
    game_type: Option<&str>,
    kills_count: Option<i64>,
    escaped_other_survs: usize,
    total_surv_participants: usize,
) -> (bool, bool, i64) {
    let is_2v8 = game_type
        .map(|g| g.eq_ignore_ascii_case("2v8") || g.to_ascii_lowercase().contains("2v8"))
        .unwrap_or(false)
        || kills_count.unwrap_or(0) > 4
        || total_surv_participants > 4;
    let total_survs: i64 = if is_2v8 { 8 } else { 4 };

    let kills = if let Some(k) = kills_count {
        k.clamp(0, total_survs)
    } else if role == "killer" {
        parse_kills_from_result(result).unwrap_or(0).clamp(0, total_survs)
    } else {
        let player_esc = if is_player_escaped(result) { 1 } else { 0 };
        (total_survs - (player_esc + escaped_other_survs as i64)).clamp(0, total_survs)
    };

    let escapes = (total_survs - kills).max(0);
    let half = total_survs / 2;

    if role == "killer" {
        (kills > half, kills == half, kills)
    } else {
        (escapes > half, escapes == half, kills)
    }
}

pub fn infer_game_type(
    explicit: Option<&str>,
    raw: Option<&Value>,
    kills_count: Option<i64>,
    participants: &[Participant],
) -> String {
    if let Some(gt) = explicit {
        let trimmed = gt.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    if let Some(raw_val) = raw {
        if let Some(gt_id) = raw_val
            .pointer("/matchStat/gameType/id")
            .and_then(|v| v.as_str())
        {
            if !gt_id.trim().is_empty() {
                return gt_id.trim().to_string();
            }
        }
        if let Some(gt_str) = raw_val.pointer("/matchStat/gameType").and_then(|v| v.as_str()) {
            if !gt_str.trim().is_empty() {
                return gt_str.trim().to_string();
            }
        }
    }
    let surv_parts = participants.iter().filter(|p| p.role == "survivor").count();
    if kills_count.unwrap_or(0) > 4 || surv_parts > 4 || participants.len() > 5 {
        return "2v8".to_string();
    }
    "Regular".to_string()
}

pub fn decode_raw_json(raw_json: Option<&str>, raw_zstd: Option<&[u8]>) -> Option<Value> {
    if let Some(blob) = raw_zstd {
        if !blob.is_empty() {
            if let Ok(decompressed) = zstd::stream::decode_all(blob) {
                if let Ok(v) = serde_json::from_slice::<Value>(&decompressed) {
                    return Some(v);
                }
            }
        }
    }
    if let Some(s) = raw_json {
        if !s.is_empty() {
            if let Ok(v) = serde_json::from_str::<Value>(s) {
                return Some(v);
            }
        }
    }
    None
}

impl Database {
    pub fn open(path: &Path, user_email: Option<String>) -> anyhow::Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }

        let is_existing_nonempty = path.exists()
            && std::fs::metadata(path).map(|m| m.len() > 0).unwrap_or(false);

        let conn = Connection::open(path)?;
        conn.execute_batch(
            "PRAGMA journal_mode=WAL;
             PRAGMA foreign_keys=ON;
             PRAGMA synchronous=NORMAL;
             PRAGMA cache_size=-8000;
             PRAGMA temp_store=MEMORY;
             PRAGMA busy_timeout=5000;",
        )?;

        if is_existing_nonempty {
            let current_ver: i32 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
            if current_ver < CURRENT_SCHEMA_VERSION {
                let has_matches: bool = conn
                    .query_row(
                        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='matches')",
                        [],
                        |r| r.get(0),
                    )
                    .unwrap_or(false);
                if has_matches {
                    create_pre_migration_backup(&conn, path, current_ver)?;
                }
            }
        }

        let mut db = Self {
            conn,
            path: Some(path.to_path_buf()),
            user_email,
        };
        db.init_and_migrate()?;
        Ok(db)
    }

    pub fn open_in_memory(user_email: Option<String>) -> anyhow::Result<Self> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch(
            "PRAGMA foreign_keys=ON;
             PRAGMA temp_store=MEMORY;",
        )?;
        let mut db = Self {
            conn,
            path: None,
            user_email,
        };
        db.init_and_migrate()?;
        Ok(db)
    }

    fn init_and_migrate(&mut self) -> anyhow::Result<()> {
        self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS matches (
                id TEXT PRIMARY KEY, source_id TEXT, played_at TEXT NOT NULL, role TEXT NOT NULL,
                character TEXT, map TEXT, map_realm TEXT, duration_sec INTEGER, result TEXT,
                score INTEGER, raw_json TEXT, imported_at TEXT NOT NULL, user_email TEXT
            );
            CREATE INDEX IF NOT EXISTS idx_matches_date ON matches(played_at);
            CREATE INDEX IF NOT EXISTS idx_matches_role ON matches(role);
            CREATE INDEX IF NOT EXISTS idx_matches_user_email ON matches(user_email);
            CREATE TABLE IF NOT EXISTS loadouts (
                match_id TEXT PRIMARY KEY REFERENCES matches(id) ON DELETE CASCADE,
                perks_json TEXT, item TEXT, addons_json TEXT, offering TEXT
            );
            CREATE TABLE IF NOT EXISTS killer_info (
                match_id TEXT PRIMARY KEY REFERENCES matches(id) ON DELETE CASCADE,
                killer TEXT, kills_count INTEGER, perks_json TEXT, addons_json TEXT, offering TEXT
            );
            CREATE TABLE IF NOT EXISTS participants (
                id INTEGER PRIMARY KEY AUTOINCREMENT, match_id TEXT REFERENCES matches(id) ON DELETE CASCADE,
                character TEXT, role TEXT, result TEXT, score INTEGER, perks_json TEXT,
                item TEXT, addons_json TEXT, offering TEXT
            );
            CREATE INDEX IF NOT EXISTS idx_participants_match_id ON participants(match_id);
            CREATE TABLE IF NOT EXISTS source_snapshots (
                id TEXT PRIMARY KEY, source_url TEXT, kind TEXT, captured_at TEXT, raw_json TEXT, user_email TEXT
            );
            CREATE INDEX IF NOT EXISTS idx_snapshots_user_email ON source_snapshots(user_email);
            CREATE TABLE IF NOT EXISTS official_metrics (
                id INTEGER PRIMARY KEY AUTOINCREMENT, captured_at TEXT NOT NULL,
                label TEXT NOT NULL, value TEXT NOT NULL, source_url TEXT NOT NULL, user_email TEXT
            );
            CREATE INDEX IF NOT EXISTS idx_metrics_user_email ON official_metrics(user_email);
            CREATE TABLE IF NOT EXISTS official_sections (
                section TEXT NOT NULL, period TEXT NOT NULL, role TEXT NOT NULL,
                captured_at TEXT NOT NULL, raw_json TEXT NOT NULL, user_email TEXT NOT NULL DEFAULT 'default',
                PRIMARY KEY (section, period, role, user_email)
            );
            CREATE TABLE IF NOT EXISTS top_character_stats (
                section TEXT NOT NULL, period TEXT NOT NULL, role TEXT NOT NULL,
                character TEXT NOT NULL, captured_at TEXT NOT NULL, raw_json TEXT NOT NULL, user_email TEXT NOT NULL DEFAULT 'default',
                PRIMARY KEY (section, period, role, user_email)
            );
            CREATE TABLE IF NOT EXISTS assets (
                type TEXT NOT NULL, name TEXT NOT NULL, url TEXT NOT NULL,
                PRIMARY KEY (type, name)
            );",
        )?;

        let current_ver: i32 = self
            .conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))?;

        if current_ver < 1 {
            self.migrate_to_v1()?;
            self.conn
                .execute_batch(&format!("PRAGMA user_version = {CURRENT_SCHEMA_VERSION};"))?;
        }

        self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS wiki_translations (
                kind TEXT NOT NULL,
                id TEXT NOT NULL,
                lang TEXT NOT NULL,
                name_pt TEXT NOT NULL,
                desc_pt TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                PRIMARY KEY (kind, id, lang)
            );
            DELETE FROM wiki_translations WHERE name_pt LIKE '%===%' OR desc_pt LIKE '%===%';",
        )?;

        self.cleanup_duplicates()?;
        self.prune_snapshots(10)?;
        Ok(())
    }

    fn migrate_to_v1(&mut self) -> anyhow::Result<()> {
        let cols = self.table_columns("matches")?;
        if !cols.contains("game_type") {
            self.conn
                .execute_batch("ALTER TABLE matches ADD COLUMN game_type TEXT;")?;
        }
        if !cols.contains("raw_json_zstd") {
            self.conn
                .execute_batch("ALTER TABLE matches ADD COLUMN raw_json_zstd BLOB;")?;
        }

        self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS match_notes (
                match_id TEXT PRIMARY KEY REFERENCES matches(id) ON DELETE CASCADE,
                note TEXT NOT NULL DEFAULT '',
                tags_json TEXT NOT NULL DEFAULT '[]',
                updated_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS community_synced_matches (
                token_hash TEXT NOT NULL,
                match_key TEXT NOT NULL,
                synced_at TEXT NOT NULL,
                PRIMARY KEY (token_hash, match_key)
            );
            CREATE VIRTUAL TABLE IF NOT EXISTS matches_fts USING fts5(
                match_id UNINDEXED,
                content,
                tokenize='unicode61 remove_diacritics 2'
            );
            CREATE INDEX IF NOT EXISTS idx_matches_user_played ON matches(user_email, played_at DESC);
            CREATE INDEX IF NOT EXISTS idx_matches_map ON matches(map);
            CREATE INDEX IF NOT EXISTS idx_matches_game_type ON matches(game_type);
            CREATE INDEX IF NOT EXISTS idx_killer_info_killer ON killer_info(killer);",
        )?;

        // Backfill game_type for existing rows where it is NULL
        let to_backfill: Vec<(String, Option<String>, Option<Vec<u8>>, Option<i64>, i64)> = {
            let mut stmt = self.conn.prepare(
                "SELECT m.id, m.raw_json, m.raw_json_zstd, k.kills_count,
                        (SELECT COUNT(*) FROM participants p WHERE p.match_id = m.id) AS p_count
                 FROM matches m
                 LEFT JOIN killer_info k ON k.match_id = m.id
                 WHERE m.game_type IS NULL",
            )?;
            let rows = stmt
                .query_map([], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, Option<String>>(1)?,
                        r.get::<_, Option<Vec<u8>>>(2)?,
                        r.get::<_, Option<i64>>(3)?,
                        r.get::<_, i64>(4)?,
                    ))
                })?
                .collect::<Result<Vec<_>, _>>()?;
            rows
        };

        if !to_backfill.is_empty() {
            let tx = self.conn.transaction()?;
            {
                let mut upd = tx.prepare("UPDATE matches SET game_type = ? WHERE id = ?")?;
                for (id, raw_s, raw_z, kills, p_count) in to_backfill {
                    let mut gt: Option<String> = None;
                    if let Some(raw_val) = decode_raw_json(raw_s.as_deref(), raw_z.as_deref()) {
                        if let Some(s) = raw_val
                            .pointer("/matchStat/gameType/id")
                            .and_then(|v| v.as_str())
                        {
                            if !s.trim().is_empty() {
                                gt = Some(s.trim().to_string());
                            }
                        } else if let Some(s) = raw_val
                            .pointer("/matchStat/gameType")
                            .and_then(|v| v.as_str())
                        {
                            if !s.trim().is_empty() {
                                gt = Some(s.trim().to_string());
                            }
                        }
                    }
                    let final_gt = gt.unwrap_or_else(|| {
                        if kills.unwrap_or(0) > 4 || p_count > 5 {
                            "2v8".to_string()
                        } else {
                            "Regular".to_string()
                        }
                    });
                    upd.execute(params![final_gt, id])?;
                }
            }
            tx.commit()?;
        }

        // Populate FTS index if empty
        let fts_count: i64 =
            self.conn
                .query_row("SELECT COUNT(*) FROM matches_fts", [], |r| r.get(0))?;
        let matches_count: i64 =
            self.conn
                .query_row("SELECT COUNT(*) FROM matches", [], |r| r.get(0))?;
        if fts_count == 0 && matches_count > 0 {
            crate::fts::rebuild_fts_index(&mut self.conn)?;
        }

        Ok(())
    }

    fn table_columns(&self, table: &str) -> anyhow::Result<HashSet<String>> {
        let mut stmt = self
            .conn
            .prepare(&format!("PRAGMA table_info({table})"))?;
        let cols = stmt
            .query_map([], |row| row.get::<_, String>(1))?
            .collect::<Result<HashSet<_>, _>>()?;
        Ok(cols)
    }

    pub fn set_user_email(&mut self, email: Option<String>) {
        self.user_email = email;
    }

    pub fn user_email_filter(&self) -> Option<&str> {
        self.user_email.as_deref().filter(|s| !s.trim().is_empty())
    }

    pub fn section_email_key(&self) -> &str {
        self.user_email_filter().unwrap_or("default")
    }

    pub fn count_matches(&self) -> anyhow::Result<usize> {
        let count: i64 = match self.user_email_filter() {
            Some(email) => self.conn.query_row(
                "SELECT COUNT(*) FROM matches WHERE user_email = ? OR user_email IS NULL",
                params![email],
                |r| r.get(0),
            )?,
            None => self
                .conn
                .query_row("SELECT COUNT(*) FROM matches", [], |r| r.get(0))?,
        };
        Ok(count.max(0) as usize)
    }

    pub fn ingest_matches(&mut self, matches: &[MatchInput]) -> anyhow::Result<IngestResult> {
        let user_email = self.user_email_filter().map(|s| s.to_string());
        let mut inserted = 0usize;
        let mut updated = 0usize;
        let mut changed_matches = Vec::new();
        let now_iso = Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);

        let tx = self.conn.transaction()?;
        {
            let mut find_existing = tx.prepare(
                "SELECT id, source_id, character, map, map_realm, duration_sec, result, score,
                        (raw_json IS NOT NULL OR raw_json_zstd IS NOT NULL) AS has_raw,
                        game_type
                 FROM matches
                 WHERE played_at = ? AND role = ? AND (user_email = ? OR (? IS NULL AND user_email IS NULL))",
            )?;
            let mut count_parts =
                tx.prepare("SELECT COUNT(*) FROM participants WHERE match_id = ?")?;
            let mut has_killer_stmt =
                tx.prepare("SELECT 1 FROM killer_info WHERE match_id = ?")?;
            let mut upsert_match = tx.prepare(
                "INSERT INTO matches
                 (id, source_id, played_at, role, character, map, map_realm, duration_sec, result, score, raw_json, imported_at, user_email, game_type)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
                 ON CONFLICT(id) DO UPDATE SET
                   source_id = excluded.source_id,
                   played_at = excluded.played_at,
                   role = excluded.role,
                   character = excluded.character,
                   map = excluded.map,
                   map_realm = excluded.map_realm,
                   duration_sec = excluded.duration_sec,
                   result = excluded.result,
                   score = excluded.score,
                   raw_json = COALESCE(excluded.raw_json, matches.raw_json),
                   user_email = excluded.user_email,
                   game_type = excluded.game_type",
            )?;
            let mut del_loadout = tx.prepare("DELETE FROM loadouts WHERE match_id = ?")?;
            let mut del_killer = tx.prepare("DELETE FROM killer_info WHERE match_id = ?")?;
            let mut del_parts = tx.prepare("DELETE FROM participants WHERE match_id = ?")?;
            let mut ins_loadout = tx.prepare(
                "INSERT INTO loadouts (match_id, perks_json, item, addons_json, offering) VALUES (?, ?, ?, ?, ?)",
            )?;
            let mut ins_killer = tx.prepare(
                "INSERT INTO killer_info (match_id, killer, kills_count, perks_json, addons_json, offering) VALUES (?, ?, ?, ?, ?, ?)",
            )?;
            let mut ins_part = tx.prepare(
                "INSERT INTO participants (match_id, character, role, result, score, perks_json, item, addons_json, offering) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
            )?;
            let mut upsert_asset =
                tx.prepare("INSERT OR REPLACE INTO assets (type, name, url) VALUES (?, ?, ?)")?;

            for m in matches {
                if m.played_at.trim().is_empty() || m.role.trim().is_empty() {
                    continue;
                }

                let existing = find_existing
                    .query_row(
                        params![m.played_at, m.role, user_email, user_email],
                        |r| {
                            Ok(ExistingMatchRow {
                                id: r.get(0)?,
                                character: r.get(2)?,
                                map: r.get(3)?,
                                duration_sec: r.get(5)?,
                                result: r.get(6)?,
                                score: r.get(7)?,
                                has_raw: r.get::<_, i64>(8)? != 0,
                                game_type: r.get(9)?,
                            })
                        },
                    )
                    .optional()?;

                let game_type = infer_game_type(
                    m.game_type.as_deref(),
                    m.raw.as_ref(),
                    m.killer_info.as_ref().and_then(|k| k.kills_count),
                    &m.participants,
                );

                let match_id = if let Some(ex) = existing {
                    let p_count: usize =
                        count_parts.query_row(params![ex.id], |r| r.get::<_, i64>(0))? as usize;
                    let has_killer: bool = has_killer_stmt
                        .query_row(params![ex.id], |_| Ok(true))
                        .optional()?
                        .unwrap_or(false);

                    if !is_more_or_equally_complete(m, &ex, p_count, has_killer) {
                        continue;
                    }

                    let incoming_has_killer = m.killer_info.is_some();
                    let identical = m.map == ex.map
                        && m.duration_sec == ex.duration_sec
                        && m.score == ex.score
                        && m.character == ex.character
                        && m.result == ex.result
                        && m.participants.len() == p_count
                        && incoming_has_killer == has_killer
                        && (m.raw.is_none() || ex.has_raw)
                        && ex.game_type.as_deref() == Some(game_type.as_str());

                    if identical {
                        continue;
                    }

                    updated += 1;
                    changed_matches.push(m.clone());
                    ex.id
                } else {
                    inserted += 1;
                    changed_matches.push(m.clone());
                    id_for_match(m, user_email.as_deref())
                };

                let raw_str = m.raw.as_ref().map(|v| v.to_string());
                upsert_match.execute(params![
                    match_id,
                    m.source_id,
                    m.played_at,
                    m.role,
                    m.character,
                    m.map,
                    m.map_realm,
                    m.duration_sec,
                    m.result,
                    m.score,
                    raw_str,
                    now_iso,
                    user_email,
                    game_type,
                ])?;

                if let Some(raw_val) = &m.raw {
                    index_assets_with_stmt(raw_val, &mut upsert_asset)?;
                }

                del_loadout.execute(params![match_id])?;
                del_killer.execute(params![match_id])?;
                del_parts.execute(params![match_id])?;

                let loadout = m.loadout.clone().unwrap_or_default();
                ins_loadout.execute(params![
                    match_id,
                    serde_json::to_string(&loadout.perks)?,
                    loadout.item,
                    serde_json::to_string(&loadout.addons)?,
                    loadout.offering,
                ])?;

                if let Some(k) = &m.killer_info {
                    ins_killer.execute(params![
                        match_id,
                        k.killer,
                        k.kills_count,
                        serde_json::to_string(&k.perks)?,
                        serde_json::to_string(&k.addons)?,
                        k.offering,
                    ])?;
                }

                for p in &m.participants {
                    ins_part.execute(params![
                        match_id,
                        p.character,
                        p.role,
                        p.result,
                        p.score,
                        serde_json::to_string(&p.perks)?,
                        p.item,
                        serde_json::to_string(&p.addons)?,
                        p.offering,
                    ])?;
                }

                crate::fts::upsert_match_fts_tx(&tx, &match_id)?;
            }
        }
        tx.commit()?;

        Ok(IngestResult {
            received: matches.len(),
            inserted,
            updated,
            changed_matches,
        })
    }

    pub fn ingest_snapshots(&mut self, snapshots: &[SnapshotInput]) -> anyhow::Result<usize> {
        let user_email = self.user_email_filter().map(|s| s.to_string());
        let mut inserted = 0usize;
        let tx = self.conn.transaction()?;
        {
            let mut stmt = tx.prepare(
                "INSERT OR REPLACE INTO source_snapshots (id, source_url, kind, captured_at, raw_json, user_email)
                 VALUES (?, ?, ?, ?, ?, ?)",
            )?;
            for item in snapshots {
                let mut hasher = Sha256::new();
                hasher.update(format!("{}|{}", item.source_url, user_email.as_deref().unwrap_or("")));
                let id = hex::encode(hasher.finalize());
                let raw_str = serde_json::to_string(&item.raw)?;
                inserted += stmt.execute(params![
                    id,
                    item.source_url,
                    item.kind,
                    item.captured_at,
                    raw_str,
                    user_email,
                ])?;
            }
        }
        tx.commit()?;
        self.prune_snapshots(10)?;
        Ok(inserted)
    }

    pub fn ingest_official_sections(
        &mut self,
        payload: &OfficialSectionsInput,
    ) -> anyhow::Result<usize> {
        let user_email = self.section_email_key().to_string();
        let captured_at = if payload.captured_at.trim().is_empty() {
            Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
        } else {
            payload.captured_at.clone()
        };
        let section = if payload.section.trim().is_empty() {
            "regular-trials"
        } else {
            payload.section.as_str()
        };

        let mut received = 0usize;
        let tx = self.conn.transaction()?;
        {
            let mut upsert_asset =
                tx.prepare("INSERT OR REPLACE INTO assets (type, name, url) VALUES (?, ?, ?)")?;
            index_assets_with_stmt(&payload.data, &mut upsert_asset)?;

            let mut upsert_sec = tx.prepare(
                "INSERT INTO official_sections (section, period, role, captured_at, raw_json, user_email)
                 VALUES (?, ?, ?, ?, ?, ?)
                 ON CONFLICT(section, period, role, user_email) DO UPDATE SET
                   captured_at = excluded.captured_at,
                   raw_json = excluded.raw_json",
            )?;
            let mut upsert_top = tx.prepare(
                "INSERT INTO top_character_stats (section, period, role, character, captured_at, raw_json, user_email)
                 VALUES (?, ?, ?, ?, ?, ?, ?)
                 ON CONFLICT(section, period, role, user_email) DO UPDATE SET
                   character = excluded.character,
                   captured_at = excluded.captured_at,
                   raw_json = excluded.raw_json",
            )?;

            if let Some(periods) = payload.data.as_object() {
                for (period, period_data) in periods {
                    if period_data.is_null() {
                        continue;
                    }
                    if let Some(global) = period_data.get("global").and_then(|v| v.as_object()) {
                        for (role, values) in global {
                            upsert_sec.execute(params![
                                section,
                                period,
                                role,
                                captured_at,
                                values.to_string(),
                                user_email,
                            ])?;
                            received += 1;
                        }
                    }
                    if let Some(perks) = period_data.get("perks") {
                        if let Some(arr) = perks.get("survivors").filter(|v| v.is_array()) {
                            upsert_sec.execute(params![
                                section,
                                period,
                                "perks-survivor",
                                captured_at,
                                arr.to_string(),
                                user_email,
                            ])?;
                            received += 1;
                        }
                        if let Some(arr) = perks.get("killers").filter(|v| v.is_array()) {
                            upsert_sec.execute(params![
                                section,
                                period,
                                "perks-killer",
                                captured_at,
                                arr.to_string(),
                                user_email,
                            ])?;
                            received += 1;
                        }
                    }
                    if let Some(chars) = period_data.get("characters") {
                        if let Some(arr) = chars.get("survivors").filter(|v| v.is_array()) {
                            upsert_sec.execute(params![
                                section,
                                period,
                                "characters-survivor",
                                captured_at,
                                arr.to_string(),
                                user_email,
                            ])?;
                            received += 1;

                            if let Some(top_s) = pick_top_character(arr.as_array().unwrap()) {
                                let char_name = top_s
                                    .get("character_name")
                                    .or_else(|| top_s.get("character_id"))
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("Unknown");
                                let hours = top_s
                                    .get("hours_played_in_match")
                                    .and_then(|v| v.as_f64())
                                    .unwrap_or(0.0);
                                let esc_rate = top_s
                                    .get("escape_rate")
                                    .and_then(|v| v.as_f64())
                                    .unwrap_or(0.0);
                                let img = top_s
                                    .pointer("/image/path")
                                    .and_then(|v| v.as_str())
                                    .and_then(asset_url);
                                let mut vals = json!({
                                    "Partidas": top_s.get("matches_played").cloned().unwrap_or(Value::Null),
                                    "Horas": format!("{:.1}h", (hours * 10.0).round() / 10.0),
                                    "Taxa de Fuga": format!("{}%", (esc_rate * 100.0).round() as i64),
                                    "Fugas": top_s.get("matches_escaped").cloned().unwrap_or(Value::Null),
                                    "Perseguições": top_s.get("survivor_chases_won").cloned().unwrap_or(Value::Null),
                                    "Curas": top_s.get("survivor_successfully_healed").cloned().unwrap_or(Value::Null),
                                });
                                if let Some(u) = img {
                                    vals.as_object_mut().unwrap().insert("image".into(), Value::String(u));
                                }
                                upsert_top.execute(params![
                                    section,
                                    period,
                                    "survivor",
                                    char_name,
                                    captured_at,
                                    vals.to_string(),
                                    user_email,
                                ])?;
                            }
                        }

                        if let Some(arr) = chars.get("killers").filter(|v| v.is_array()) {
                            upsert_sec.execute(params![
                                section,
                                period,
                                "characters-killer",
                                captured_at,
                                arr.to_string(),
                                user_email,
                            ])?;
                            received += 1;

                            if let Some(top_k) = pick_top_character(arr.as_array().unwrap()) {
                                let char_name = top_k
                                    .get("character_name")
                                    .or_else(|| top_k.get("character_id"))
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("Unknown");
                                let hours = top_k
                                    .get("hours_played_in_match")
                                    .and_then(|v| v.as_f64())
                                    .unwrap_or(0.0);
                                let kill_rate = top_k
                                    .get("kill_rate")
                                    .and_then(|v| v.as_f64())
                                    .unwrap_or(0.0);
                                let img = top_k
                                    .pointer("/image/path")
                                    .and_then(|v| v.as_str())
                                    .and_then(asset_url);
                                let mut vals = json!({
                                    "Partidas": top_k.get("matches_played").cloned().unwrap_or(Value::Null),
                                    "Horas": format!("{:.1}h", (hours * 10.0).round() / 10.0),
                                    "Taxa de Kill": format!("{}%", (kill_rate * 100.0).round() as i64),
                                    "Abates": top_k.get("survivors_killed").cloned().unwrap_or(Value::Null),
                                    "Ganchos": top_k.get("killer_hooks").cloned().unwrap_or(Value::Null),
                                    "Perseguições": top_k.get("killer_chases_won").cloned().unwrap_or(Value::Null),
                                });
                                if let Some(u) = img {
                                    vals.as_object_mut().unwrap().insert("image".into(), Value::String(u));
                                }
                                upsert_top.execute(params![
                                    section,
                                    period,
                                    "killer",
                                    char_name,
                                    captured_at,
                                    vals.to_string(),
                                    user_email,
                                ])?;
                            }
                        }
                    }
                }
            }
        }
        tx.commit()?;
        Ok(received)
    }

    pub fn load_asset_catalog(&self) -> anyhow::Result<AssetCatalog> {
        let mut catalog = AssetCatalog::default();
        let mut stmt = self.conn.prepare("SELECT type, name, url FROM assets")?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?;
        for row in rows {
            let (kind, name, url) = row?;
            let map = match kind.as_str() {
                "characters" => &mut catalog.characters,
                "maps" => &mut catalog.maps,
                "perks" => &mut catalog.perks,
                "items" => &mut catalog.items,
                "addons" => &mut catalog.addons,
                "offerings" => &mut catalog.offerings,
                _ => continue,
            };
            map.insert(name, url);
        }
        Ok(catalog)
    }

    pub fn get_official_sections(&self) -> anyhow::Result<Vec<OfficialSectionRow>> {
        let email_key = self.section_email_key();
        let mut stmt = self.conn.prepare(
            "SELECT section, period, role, captured_at, raw_json
             FROM official_sections
             WHERE user_email = ? AND role IN ('killers', 'survivors', 'general')
             ORDER BY period, CASE WHEN section = 'regular-trials' THEN 0 ELSE 1 END, role",
        )?;
        let rows = stmt
            .query_map(params![email_key], |r| {
                let raw_s: String = r.get(4)?;
                let values: Value = serde_json::from_str(&raw_s).unwrap_or(Value::Null);
                Ok(OfficialSectionRow {
                    section: r.get(0)?,
                    period: r.get(1)?,
                    role: r.get(2)?,
                    captured_at: r.get(3)?,
                    values,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn get_top_characters(&self) -> anyhow::Result<Vec<TopCharacterRow>> {
        let email_key = self.section_email_key();
        let catalog = self.load_asset_catalog()?;
        let mut stmt = self.conn.prepare(
            "SELECT section, period, role, character, captured_at, raw_json
             FROM top_character_stats
             WHERE user_email = ?
             ORDER BY role",
        )?;
        let rows = stmt
            .query_map(params![email_key], |r| {
                let character: String = r.get(3)?;
                let raw_s: String = r.get(5)?;
                let mut values: Value = serde_json::from_str(&raw_s).unwrap_or_else(|_| json!({}));
                let img = values
                    .get("image")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string())
                    .or_else(|| catalog.characters.get(&character).cloned());
                if let Some(obj) = values.as_object_mut() {
                    obj.remove("image");
                }
                Ok(TopCharacterRow {
                    section: r.get(0)?,
                    period: r.get(1)?,
                    role: r.get(2)?,
                    character,
                    captured_at: r.get(4)?,
                    image: img,
                    values,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn get_all_saved_matches_for_sync(&self) -> anyhow::Result<Vec<MatchInput>> {
        let user_email = self.user_email_filter();
        let sql = if user_email.is_some() {
            "SELECT m.id, m.source_id, m.played_at, m.role, m.character, m.map, m.map_realm, m.duration_sec, m.result, m.score, m.game_type,
                    l.perks_json, l.item, l.addons_json, l.offering,
                    k.killer, k.kills_count, k.perks_json, k.addons_json, k.offering
             FROM matches m
             LEFT JOIN loadouts l ON l.match_id = m.id
             LEFT JOIN killer_info k ON k.match_id = m.id
             WHERE m.user_email = ? OR m.user_email IS NULL
             ORDER BY m.played_at ASC"
        } else {
            "SELECT m.id, m.source_id, m.played_at, m.role, m.character, m.map, m.map_realm, m.duration_sec, m.result, m.score, m.game_type,
                    l.perks_json, l.item, l.addons_json, l.offering,
                    k.killer, k.kills_count, k.perks_json, k.addons_json, k.offering
             FROM matches m
             LEFT JOIN loadouts l ON l.match_id = m.id
             LEFT JOIN killer_info k ON k.match_id = m.id
             ORDER BY m.played_at ASC"
        };

        let mut stmt = self.conn.prepare(sql)?;
        let rows: Vec<(String, MatchInput)> = if let Some(email) = user_email {
            stmt.query_map(params![email], map_sync_match_row)?
                .collect::<Result<Vec<_>, _>>()?
        } else {
            stmt.query_map([], map_sync_match_row)?
                .collect::<Result<Vec<_>, _>>()?
        };

        if rows.is_empty() {
            return Ok(Vec::new());
        }

        let mut participants_by_match: BTreeMap<String, Vec<Participant>> = BTreeMap::new();
        let mut p_stmt = self.conn.prepare(
            "SELECT match_id, character, role, result, score, perks_json, item, addons_json, offering
             FROM participants
             ORDER BY id ASC",
        )?;
        let p_rows = p_stmt.query_map([], |r| {
            let mid: String = r.get(0)?;
            let perks_s: Option<String> = r.get(5)?;
            let addons_s: Option<String> = r.get(7)?;
            Ok((
                mid,
                Participant {
                    character: r.get(1)?,
                    role: r.get::<_, Option<String>>(2)?.unwrap_or_else(|| "survivor".into()),
                    result: r.get(3)?,
                    score: r.get(4)?,
                    perks: parse_json_string_vec(perks_s.as_deref()),
                    item: r.get(6)?,
                    addons: parse_json_string_vec(addons_s.as_deref()),
                    offering: r.get(8)?,
                    character_image: None,
                },
            ))
        })?;
        for row in p_rows {
            let (mid, part) = row?;
            participants_by_match.entry(mid).or_default().push(part);
        }

        let result = rows
            .into_iter()
            .map(|(id, mut m)| {
                if let Some(parts) = participants_by_match.remove(&id) {
                    m.participants = parts;
                }
                m
            })
            .collect();
        Ok(result)
    }

    pub fn cleanup_duplicates(&mut self) -> anyhow::Result<usize> {
        let duplicates: Vec<(String, String, Option<String>)> = {
            let mut stmt = self.conn.prepare(
                "SELECT played_at, role, user_email
                 FROM matches
                 GROUP BY played_at, role, user_email
                 HAVING COUNT(*) > 1",
            )?;
            let rows = stmt
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                .collect::<Result<Vec<_>, _>>()?;
            rows
        };

        if duplicates.is_empty() {
            return Ok(0);
        }

        let mut deleted = 0usize;
        let tx = self.conn.transaction()?;
        {
            for (played_at, role, user_email) in duplicates {
                let mut rows: Vec<(String, i32)> = {
                    let mut stmt = tx.prepare(
                        "SELECT m.id, m.map, m.duration_sec, m.score,
                                (SELECT COUNT(*) FROM participants p WHERE p.match_id = m.id) AS p_count,
                                (SELECT COUNT(*) FROM killer_info k WHERE k.match_id = m.id) AS k_count
                         FROM matches m
                         WHERE m.played_at = ? AND m.role = ? AND (m.user_email = ? OR (? IS NULL AND m.user_email IS NULL))",
                    )?;
                    let mapped = stmt
                        .query_map(params![played_at, role, user_email, user_email], |r| {
                            let id: String = r.get(0)?;
                            let map: Option<String> = r.get(1)?;
                            let dur: Option<i64> = r.get(2)?;
                            let score: Option<i64> = r.get(3)?;
                            let p_count: i64 = r.get(4)?;
                            let k_count: i64 = r.get(5)?;
                            let mut comp = 0i32;
                            if map.as_deref().map(|s| !s.is_empty() && s != "?").unwrap_or(false) {
                                comp += 1;
                            }
                            if dur.unwrap_or(0) > 0 {
                                comp += 1;
                            }
                            if score.unwrap_or(0) > 0 {
                                comp += 1;
                            }
                            if k_count > 0 {
                                comp += 1;
                            }
                            if p_count > 1 {
                                comp += 2;
                            }
                            Ok((id, comp))
                        })?
                        .collect::<Result<Vec<_>, _>>()?;
                    mapped
                };

                rows.sort_by(|a, b| b.1.cmp(&a.1));
                for (id, _) in rows.into_iter().skip(1) {
                    deleted += tx.execute("DELETE FROM matches WHERE id = ?", params![id])?;
                    let _ = tx.execute("DELETE FROM matches_fts WHERE match_id = ?", params![id]);
                }
            }
        }
        tx.commit()?;
        Ok(deleted)
    }

    pub fn prune_snapshots(&mut self, keep: usize) -> anyhow::Result<usize> {
        let deleted = self.conn.execute(
            "DELETE FROM source_snapshots
             WHERE id NOT IN (
               SELECT id FROM source_snapshots ORDER BY captured_at DESC LIMIT ?
             )",
            params![keep as i64],
        )?;
        Ok(deleted)
    }
}

struct ExistingMatchRow {
    id: String,
    character: Option<String>,
    map: Option<String>,
    duration_sec: Option<i64>,
    result: Option<String>,
    score: Option<i64>,
    has_raw: bool,
    game_type: Option<String>,
}

fn is_more_or_equally_complete(
    incoming: &MatchInput,
    existing: &ExistingMatchRow,
    existing_parts: usize,
    existing_has_killer: bool,
) -> bool {
    let mut in_score = 0;
    if incoming.map.as_deref().map(|s| !s.is_empty() && s != "?").unwrap_or(false) {
        in_score += 1;
    }
    if incoming.duration_sec.unwrap_or(0) > 0 {
        in_score += 1;
    }
    if incoming.score.unwrap_or(0) > 0 {
        in_score += 1;
    }
    if incoming.killer_info.is_some() {
        in_score += 1;
    }
    if incoming.participants.len() > 1 {
        in_score += 2;
    }

    let mut ex_score = 0;
    if existing.map.as_deref().map(|s| !s.is_empty() && s != "?").unwrap_or(false) {
        ex_score += 1;
    }
    if existing.duration_sec.unwrap_or(0) > 0 {
        ex_score += 1;
    }
    if existing.score.unwrap_or(0) > 0 {
        ex_score += 1;
    }
    if existing_has_killer {
        ex_score += 1;
    }
    if existing_parts > 1 {
        ex_score += 2;
    }

    in_score >= ex_score
}

pub fn id_for_match(m: &MatchInput, user_email: Option<&str>) -> String {
    let base_id = if let Some(id) = m.id.as_deref().filter(|s| !s.is_empty()) {
        id.to_string()
    } else if let Some(sid) = m.source_id.as_deref().filter(|s| !s.is_empty()) {
        sid.to_string()
    } else {
        let raw_key = format!(
            "{}|{}|{}|{}|{}",
            m.played_at,
            m.role,
            m.character.as_deref().unwrap_or(""),
            m.map.as_deref().unwrap_or(""),
            m.score.map(|s| s.to_string()).unwrap_or_default()
        );
        let mut hasher = Sha256::new();
        hasher.update(raw_key.as_bytes());
        hex::encode(hasher.finalize())[..32].to_string()
    };

    if let Some(email) = user_email.filter(|s| !s.is_empty()) {
        let prefix: String = email
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect();
        let expected_prefix = format!("{prefix}_");
        if !base_id.starts_with(&expected_prefix) {
            return format!("{prefix}_{base_id}");
        }
    }
    base_id
}

fn create_pre_migration_backup(
    src_conn: &Connection,
    db_path: &Path,
    old_version: i32,
) -> anyhow::Result<PathBuf> {
    let ts = Utc::now().format("%Y%m%d-%H%M%S");
    let file_name = format!(
        "{}.backup-v{old_version}-{ts}",
        db_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("dbd_tracker.sqlite3")
    );
    let backup_path = db_path.with_file_name(file_name);
    let mut dst_conn = Connection::open(&backup_path)?;
    let backup = rusqlite::backup::Backup::new(src_conn, &mut dst_conn)?;
    backup.run_to_completion(200, std::time::Duration::from_millis(10), None)?;
    tracing::info!(
        "Backup pré-migração criado em {}",
        backup_path.display()
    );
    Ok(backup_path)
}

fn pick_top_character(items: &[Value]) -> Option<&Value> {
    items.iter().max_by(|a, b| {
        let ma = a.get("matches_played").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let mb = b.get("matches_played").and_then(|v| v.as_f64()).unwrap_or(0.0);
        ma.partial_cmp(&mb)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| {
                let ha = a
                    .get("hours_played_in_match")
                    .and_then(|v| v.as_f64())
                    .unwrap_or(0.0);
                let hb = b
                    .get("hours_played_in_match")
                    .and_then(|v| v.as_f64())
                    .unwrap_or(0.0);
                ha.partial_cmp(&hb).unwrap_or(std::cmp::Ordering::Equal)
            })
    })
}

fn index_assets_with_stmt(
    value: &Value,
    stmt: &mut rusqlite::Statement<'_>,
) -> anyhow::Result<()> {
    match value {
        Value::Array(arr) => {
            for item in arr {
                index_assets_with_stmt(item, stmt)?;
            }
        }
        Value::Object(obj) => {
            let name = obj
                .get("name")
                .or_else(|| obj.get("character_name"))
                .or_else(|| obj.get("loadout_perk_name"))
                .or_else(|| obj.get("character"))
                .and_then(|v| v.as_str());
            let path = obj
                .get("image")
                .and_then(|v| v.get("path"))
                .and_then(|v| v.as_str());

            if let (Some(name), Some(path)) = (name, path) {
                let kind = if path.starts_with("characters/") {
                    Some("characters")
                } else if path.starts_with("maps/") {
                    Some("maps")
                } else if path.starts_with("perks/") {
                    Some("perks")
                } else if path.starts_with("items/") {
                    Some("items")
                } else if path.starts_with("add-ons/") {
                    Some("addons")
                } else if path.starts_with("offerings/") {
                    Some("offerings")
                } else {
                    None
                };

                if let (Some(kind), Some(url)) = (kind, asset_url(path)) {
                    stmt.execute(params![kind, name, url])?;
                    if let Some(cid) = obj.get("character_id").and_then(|v| v.as_str()) {
                        if cid != name {
                            stmt.execute(params![kind, cid, url])?;
                        }
                    }
                    if let Some(pid) = obj.get("loadout_perk_id").and_then(|v| v.as_str()) {
                        if pid != name {
                            stmt.execute(params![kind, pid, url])?;
                        }
                    }
                }
            }

            for v in obj.values() {
                index_assets_with_stmt(v, stmt)?;
            }
        }
        _ => {}
    }
    Ok(())
}

pub fn parse_json_string_vec(raw: Option<&str>) -> Vec<String> {
    let Some(s) = raw else {
        return Vec::new();
    };
    serde_json::from_str::<Vec<String>>(s).unwrap_or_default()
}

fn map_sync_match_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<(String, MatchInput)> {
    let id: String = r.get(0)?;
    let l_perks: Option<String> = r.get(11)?;
    let l_item: Option<String> = r.get(12)?;
    let l_addons: Option<String> = r.get(13)?;
    let l_offering: Option<String> = r.get(14)?;

    let k_killer: Option<String> = r.get(15)?;
    let k_kills: Option<i64> = r.get(16)?;
    let k_perks: Option<String> = r.get(17)?;
    let k_addons: Option<String> = r.get(18)?;
    let k_offering: Option<String> = r.get(19)?;

    let has_killer = k_killer.is_some() || k_kills.is_some() || k_perks.is_some();

    let m = MatchInput {
        id: Some(id.clone()),
        source_id: r.get(1)?,
        played_at: r.get(2)?,
        role: r.get(3)?,
        character: r.get(4)?,
        map: r.get(5)?,
        map_realm: r.get(6)?,
        duration_sec: r.get(7)?,
        result: r.get(8)?,
        score: r.get(9)?,
        game_type: r.get(10)?,
        loadout: Some(Loadout {
            perks: parse_json_string_vec(l_perks.as_deref()),
            item: l_item,
            addons: parse_json_string_vec(l_addons.as_deref()),
            offering: l_offering,
        }),
        killer_info: if has_killer {
            Some(KillerInfo {
                killer: k_killer,
                kills_count: k_kills,
                perks: parse_json_string_vec(k_perks.as_deref()),
                addons: parse_json_string_vec(k_addons.as_deref()),
                offering: k_offering,
            })
        } else {
            None
        },
        participants: Vec::new(),
        raw: None,
    };
    Ok((id, m))
}

impl Database {
    pub fn get_wiki_translation(
        &self,
        kind: &str,
        id: &str,
        lang: &str,
    ) -> anyhow::Result<Option<(String, String)>> {
        let res = self
            .conn
            .query_row(
                "SELECT name_pt, desc_pt FROM wiki_translations WHERE kind = ? AND id = ? AND lang = ?",
                params![kind, id, lang],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
            )
            .optional()?;
        Ok(res)
    }

    pub fn save_wiki_translation(
        &self,
        kind: &str,
        id: &str,
        lang: &str,
        name_pt: &str,
        desc_pt: &str,
    ) -> anyhow::Result<()> {
        let now_iso = Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        self.conn.execute(
            "INSERT INTO wiki_translations (kind, id, lang, name_pt, desc_pt, updated_at)
             VALUES (?, ?, ?, ?, ?, ?)
             ON CONFLICT(kind, id, lang) DO UPDATE SET
               name_pt = excluded.name_pt,
               desc_pt = excluded.desc_pt,
               updated_at = excluded.updated_at",
            params![kind, id, lang, name_pt, desc_pt, now_iso],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outcome_handles_regular_and_2v8() {
        assert_eq!(compute_outcome("survivor", Some("ESCAPED"), Some("Regular"), Some(1), 2, 3), (true, false, 1));
        assert_eq!(compute_outcome("survivor", Some("ESCAPED"), Some("Regular"), Some(2), 1, 3), (false, true, 2));
        assert_eq!(compute_outcome("killer", Some("3K"), Some("Regular"), Some(3), 0, 4), (true, false, 3));
        // 2v8: 8 survivors -> 6 kills is killer win; 4 kills is draw; 5 escapes is survivor win
        assert_eq!(compute_outcome("killer", Some("6K"), Some("2v8"), Some(6), 0, 8), (true, false, 6));
        assert_eq!(compute_outcome("killer", Some("4K"), Some("2v8"), Some(4), 0, 8), (false, true, 4));
        assert_eq!(compute_outcome("survivor", Some("ESCAPED"), Some("2v8"), Some(3), 4, 7), (true, false, 3));
    }

    #[test]
    fn ingest_dedup_and_preserves_richer_record() {
        let mut db = Database::open_in_memory(Some("user@test.com".into())).unwrap();
        let m1 = MatchInput {
            id: None,
            source_id: Some("official-1".into()),
            played_at: "2026-12-01T10:00:00.000Z".into(),
            role: "survivor".into(),
            character: Some("Dwight Fairfield".into()),
            map: Some("Rotten Fields".into()),
            map_realm: None,
            duration_sec: Some(600),
            result: Some("ESCAPED".into()),
            score: Some(25000),
            game_type: None,
            loadout: Some(Loadout {
                perks: vec!["Dead Hard".into(), "Bond".into()],
                item: Some("Med-Kit".into()),
                addons: vec![],
                offering: None,
            }),
            killer_info: Some(KillerInfo {
                killer: Some("The Trapper".into()),
                kills_count: Some(1),
                perks: vec!["Pop Goes the Weasel".into()],
                addons: vec![],
                offering: None,
            }),
            participants: vec![
                Participant { character: Some("Meg Thomas".into()), role: "survivor".into(), result: Some("ESCAPED".into()), ..Default::default() },
                Participant { character: Some("Claudette Morel".into()), role: "survivor".into(), result: Some("ESCAPED".into()), ..Default::default() },
            ],
            raw: None,
        };

        let res1 = db.ingest_matches(&[m1]).unwrap();
        assert_eq!(res1.inserted, 1);

        // Less complete record with same played_at + role should NOT overwrite
        let m_worse = MatchInput {
            id: None,
            source_id: Some("official-1".into()),
            played_at: "2026-12-01T10:00:00.000Z".into(),
            role: "survivor".into(),
            character: Some("Dwight Fairfield".into()),
            map: None,
            map_realm: None,
            duration_sec: None,
            result: Some("ESCAPED".into()),
            score: None,
            game_type: None,
            loadout: None,
            killer_info: None,
            participants: vec![],
            raw: None,
        };
        let res2 = db.ingest_matches(&[m_worse]).unwrap();
        assert_eq!(res2.inserted, 0);
        assert_eq!(res2.updated, 0);
        assert_eq!(db.count_matches().unwrap(), 1);
    }
}
