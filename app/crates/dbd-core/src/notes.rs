use crate::db::Database;
use crate::fts::upsert_match_fts_tx;
use crate::models::MatchNote;
use chrono::Utc;
use rusqlite::{OptionalExtension, params};

impl Database {
    pub fn upsert_match_note(
        &mut self,
        match_id: &str,
        note: &str,
        tags: &[String],
    ) -> anyhow::Result<MatchNote> {
        let clean_tags: Vec<String> = tags
            .iter()
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .collect();
        let tags_json = serde_json::to_string(&clean_tags)?;
        let now_iso = Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);

        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO match_notes (match_id, note, tags_json, updated_at)
             VALUES (?, ?, ?, ?)
             ON CONFLICT(match_id) DO UPDATE SET
               note = excluded.note,
               tags_json = excluded.tags_json,
               updated_at = excluded.updated_at",
            params![match_id, note.trim(), tags_json, now_iso],
        )?;
        upsert_match_fts_tx(&tx, match_id)?;
        tx.commit()?;

        Ok(MatchNote {
            match_id: match_id.to_string(),
            note: note.trim().to_string(),
            tags: clean_tags,
            updated_at: now_iso,
        })
    }

    pub fn get_match_note(&self, match_id: &str) -> anyhow::Result<Option<MatchNote>> {
        let row: Option<(String, String, String)> = self
            .conn
            .query_row(
                "SELECT note, tags_json, updated_at FROM match_notes WHERE match_id = ?",
                params![match_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;

        Ok(row.map(|(note, tags_json, updated_at)| MatchNote {
            match_id: match_id.to_string(),
            note,
            tags: serde_json::from_str(&tags_json).unwrap_or_default(),
            updated_at,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{MatchInput, MatchQuery};

    #[test]
    fn note_and_tag_update_fts_search() {
        let mut db = Database::open_in_memory(None).unwrap();
        let m = MatchInput {
            id: Some("note-1".into()),
            source_id: None,
            played_at: "2026-12-01T12:00:00.000Z".into(),
            role: "survivor".into(),
            character: Some("Ada Wong".into()),
            map: Some("Midwich".into()),
            map_realm: None,
            duration_sec: Some(500),
            result: Some("ESCAPED".into()),
            score: Some(28000),
            game_type: None,
            loadout: None,
            killer_info: None,
            participants: vec![],
            raw: None,
        };
        db.ingest_matches(&[m]).unwrap();
        db.upsert_match_note("note-1", "Partida épica de hatch", &["swf".into(), "clutch".into()])
            .unwrap();

        let res = db
            .query_matches(&MatchQuery {
                search: Some("hatch".into()),
                tag: Some("clutch".into()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(res.total_count, 1);
        assert_eq!(res.items[0].tags, vec!["swf", "clutch"]);
    }
}
