use crate::db::{Database, decode_raw_json};
use crate::models::{CompactionReport, DbStats, MatchQuery};
use crate::paths::AppPaths;
use chrono::Utc;
use rusqlite::{Connection, params};
use std::fs;
use std::path::{Path, PathBuf};

impl Database {
    pub fn get_db_stats(&self, paths: &AppPaths) -> anyhow::Result<DbStats> {
        let db_size_bytes = self
            .path
            .as_ref()
            .and_then(|p| fs::metadata(p).ok())
            .map(|m| m.len())
            .unwrap_or(0);
        let wal_size_bytes = self
            .path
            .as_ref()
            .map(|p| PathBuf::from(format!("{}-wal", p.display())))
            .and_then(|p| fs::metadata(p).ok())
            .map(|m| m.len())
            .unwrap_or(0);
        let community_session_size_bytes = fs::metadata(paths.community_session_path())
            .map(|m| m.len())
            .unwrap_or(0);

        let matches_count: i64 =
            self.conn
                .query_row("SELECT COUNT(*) FROM matches", [], |r| r.get(0))?;
        let participants_count: i64 =
            self.conn
                .query_row("SELECT COUNT(*) FROM participants", [], |r| r.get(0))?;
        let notes_count: i64 =
            self.conn
                .query_row("SELECT COUNT(*) FROM match_notes", [], |r| r.get(0))?;
        let raw_json_bytes: i64 = self.conn.query_row(
            "SELECT COALESCE(SUM(LENGTH(raw_json)), 0) FROM matches WHERE raw_json IS NOT NULL",
            [],
            |r| r.get(0),
        )?;
        let compressed_raw_count: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM matches WHERE raw_json_zstd IS NOT NULL",
            [],
            |r| r.get(0),
        )?;
        let uncompressed_raw_count: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM matches WHERE raw_json IS NOT NULL",
            [],
            |r| r.get(0),
        )?;

        let image_cache_bytes = dir_size_bytes(&paths.image_cache_dir());

        Ok(DbStats {
            db_size_bytes,
            wal_size_bytes,
            community_session_size_bytes,
            matches_count: matches_count.max(0) as usize,
            participants_count: participants_count.max(0) as usize,
            notes_count: notes_count.max(0) as usize,
            raw_json_bytes: raw_json_bytes.max(0) as u64,
            compressed_raw_count: compressed_raw_count.max(0) as usize,
            uncompressed_raw_count: uncompressed_raw_count.max(0) as usize,
            image_cache_bytes,
        })
    }

    pub fn create_manual_backup(&self, paths: &AppPaths) -> anyhow::Result<PathBuf> {
        let backups_dir = paths.backups_dir();
        fs::create_dir_all(&backups_dir)?;
        let ts = Utc::now().format("%Y%m%d-%H%M%S");
        let target = backups_dir.join(format!("dbd_tracker-{ts}.sqlite3"));
        let mut dst = Connection::open(&target)?;
        let backup = rusqlite::backup::Backup::new(&self.conn, &mut dst)?;
        backup.run_to_completion(200, std::time::Duration::from_millis(5), None)?;
        Ok(target)
    }

    pub fn compact_database(&mut self) -> anyhow::Result<CompactionReport> {
        let before_bytes = self
            .path
            .as_ref()
            .and_then(|p| fs::metadata(p).ok())
            .map(|m| m.len())
            .unwrap_or(0);

        let rows_to_compress: Vec<(String, String)> = {
            let mut stmt = self
                .conn
                .prepare("SELECT id, raw_json FROM matches WHERE raw_json IS NOT NULL")?;
            let rows = stmt
                .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
                .collect::<Result<Vec<_>, _>>()?;
            rows
        };

        let mut compressed_rows = 0usize;
        if !rows_to_compress.is_empty() {
            let tx = self.conn.transaction()?;
            {
                let mut upd = tx.prepare(
                    "UPDATE matches SET raw_json_zstd = ?, raw_json = NULL WHERE id = ?",
                )?;
                for (id, raw_str) in rows_to_compress {
                    let compressed = zstd::stream::encode_all(raw_str.as_bytes(), 3)?;
                    // Verify round-trip before clearing raw_json
                    let check = decode_raw_json(None, Some(&compressed));
                    if check.is_some() {
                        upd.execute(params![compressed, id])?;
                        compressed_rows += 1;
                    }
                }
            }
            tx.commit()?;
        }

        let pruned_snapshots = self.prune_snapshots(10)?;
        self.conn
            .execute_batch("PRAGMA wal_checkpoint(TRUNCATE); VACUUM;")?;

        let after_bytes = self
            .path
            .as_ref()
            .and_then(|p| fs::metadata(p).ok())
            .map(|m| m.len())
            .unwrap_or(0);

        Ok(CompactionReport {
            before_bytes,
            after_bytes,
            compressed_rows,
            pruned_snapshots,
        })
    }

    pub fn export_matches_csv(&self, query: &MatchQuery, out_path: &Path) -> anyhow::Result<usize> {
        let mut q = query.clone();
        q.limit = 5000;
        q.offset = 0;
        let page = self.query_matches(&q)?;
        if let Some(parent) = out_path.parent() {
            fs::create_dir_all(parent)?;
        }

        let mut wtr = csv::Writer::from_path(out_path)?;
        wtr.write_record([
            "id",
            "played_at",
            "role",
            "game_type",
            "character",
            "map",
            "map_realm",
            "duration_sec",
            "result",
            "score",
            "killer",
            "kills_count",
            "own_perks",
            "own_item",
            "own_offering",
            "killer_perks",
            "tags",
            "note",
        ])?;

        let count = page.items.len();
        for m in page.items {
            let k_name = m
                .killer_info
                .as_ref()
                .and_then(|k| k.killer.as_deref())
                .unwrap_or("");
            let k_kills = m
                .killer_info
                .as_ref()
                .and_then(|k| k.kills_count)
                .map(|n| n.to_string())
                .unwrap_or_default();
            let k_perks = m
                .killer_info
                .as_ref()
                .map(|k| k.perks.join("; "))
                .unwrap_or_default();

            wtr.write_record([
                m.id,
                m.played_at,
                m.role,
                m.game_type.unwrap_or_default(),
                m.character.unwrap_or_default(),
                m.map.unwrap_or_default(),
                m.map_realm.unwrap_or_default(),
                m.duration_sec.map(|d| d.to_string()).unwrap_or_default(),
                m.result.unwrap_or_default(),
                m.score.map(|s| s.to_string()).unwrap_or_default(),
                k_name.to_string(),
                k_kills,
                m.loadout.perks.join("; "),
                m.loadout.item.unwrap_or_default(),
                m.loadout.offering.unwrap_or_default(),
                k_perks,
                m.tags.join("; "),
                m.note.unwrap_or_default(),
            ])?;
        }
        wtr.flush()?;
        Ok(count)
    }

    pub fn export_matches_json(&self, query: &MatchQuery, out_path: &Path) -> anyhow::Result<usize> {
        let mut q = query.clone();
        q.limit = 5000;
        q.offset = 0;
        let page = self.query_matches(&q)?;
        if let Some(parent) = out_path.parent() {
            fs::create_dir_all(parent)?;
        }
        let count = page.items.len();
        let json = serde_json::to_string_pretty(&page.items)?;
        fs::write(out_path, json)?;
        Ok(count)
    }
}

fn dir_size_bytes(dir: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    let mut sum = 0u64;
    for entry in entries.flatten() {
        if let Ok(meta) = entry.metadata() {
            if meta.is_file() {
                sum += meta.len();
            }
        }
    }
    sum
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::MatchInput;
    use serde_json::json;

    #[test]
    fn zstd_compaction_and_export_work() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = AppPaths::from_dir(tmp.path()).unwrap();
        let mut db = Database::open(&paths.db_path(), None).unwrap();

        let m = MatchInput {
            id: Some("cmp-1".into()),
            source_id: None,
            played_at: "2026-12-01T15:00:00.000Z".into(),
            role: "survivor".into(),
            character: Some("Dwight Fairfield".into()),
            map: Some("Rotten Fields".into()),
            map_realm: None,
            duration_sec: Some(450),
            result: Some("ESCAPED".into()),
            score: Some(24000),
            game_type: None,
            loadout: None,
            killer_info: None,
            participants: vec![],
            raw: Some(json!({
                "matchStat": { "gameType": { "id": "Regular" } },
                "padding": "x".repeat(2048)
            })),
        };
        db.ingest_matches(&[m]).unwrap();
        let report = db.compact_database().unwrap();
        assert_eq!(report.compressed_rows, 1);

        let csv_path = tmp.path().join("export.csv");
        let json_path = tmp.path().join("export.json");
        assert_eq!(db.export_matches_csv(&MatchQuery::default(), &csv_path).unwrap(), 1);
        assert_eq!(db.export_matches_json(&MatchQuery::default(), &json_path).unwrap(), 1);
        assert!(csv_path.exists());
        assert!(json_path.exists());
    }
}
