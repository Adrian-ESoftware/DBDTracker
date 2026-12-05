use crate::db::{Database, asset_url, compute_outcome, is_player_escaped, parse_json_string_vec};
use crate::models::{
    AssetCatalog, FilterFacets, FilteredSummary, GlobalSearchResult, KillerInfo, Loadout,
    MatchPage, MatchQuery, MatchRecord, Participant, SortBy,
};
use rusqlite::{Connection, ToSql, Transaction, params};
use std::collections::{BTreeMap, BTreeSet};

pub fn rebuild_fts_index(conn: &mut Connection) -> anyhow::Result<()> {
    let tx = conn.transaction()?;
    tx.execute("DELETE FROM matches_fts", [])?;
    let ids: Vec<String> = {
        let mut stmt = tx.prepare("SELECT id FROM matches")?;
        let rows = stmt
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        rows
    };
    for id in ids {
        upsert_match_fts_tx(&tx, &id)?;
    }
    tx.commit()?;
    Ok(())
}

pub fn upsert_match_fts_tx(tx: &Transaction<'_>, match_id: &str) -> anyhow::Result<()> {
    tx.execute("DELETE FROM matches_fts WHERE match_id = ?", params![match_id])?;

    let row: Option<(
        String,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
    )> = tx
        .query_row(
            "SELECT m.role, m.character, m.map, m.map_realm, m.result, m.game_type
             FROM matches m WHERE m.id = ?",
            params![match_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
        )
        .ok();

    let Some((role, character, map, map_realm, result, game_type)) = row else {
        return Ok(());
    };

    let mut tokens: Vec<String> = Vec::with_capacity(24);
    tokens.push(role);
    if let Some(v) = character {
        tokens.push(v);
    }
    if let Some(v) = map {
        tokens.push(v);
    }
    if let Some(v) = map_realm {
        tokens.push(v);
    }
    if let Some(v) = result {
        tokens.push(v);
    }
    if let Some(v) = game_type {
        tokens.push(v);
    }

    if let Ok((perks_s, item, addons_s, offering)) = tx.query_row(
        "SELECT perks_json, item, addons_json, offering FROM loadouts WHERE match_id = ?",
        params![match_id],
        |r| {
            Ok((
                r.get::<_, Option<String>>(0)?,
                r.get::<_, Option<String>>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, Option<String>>(3)?,
            ))
        },
    ) {
        tokens.extend(parse_json_string_vec(perks_s.as_deref()));
        if let Some(v) = item {
            tokens.push(v);
        }
        tokens.extend(parse_json_string_vec(addons_s.as_deref()));
        if let Some(v) = offering {
            tokens.push(v);
        }
    }

    if let Ok((killer, perks_s, addons_s, offering)) = tx.query_row(
        "SELECT killer, perks_json, addons_json, offering FROM killer_info WHERE match_id = ?",
        params![match_id],
        |r| {
            Ok((
                r.get::<_, Option<String>>(0)?,
                r.get::<_, Option<String>>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, Option<String>>(3)?,
            ))
        },
    ) {
        if let Some(v) = killer {
            tokens.push(v);
        }
        tokens.extend(parse_json_string_vec(perks_s.as_deref()));
        tokens.extend(parse_json_string_vec(addons_s.as_deref()));
        if let Some(v) = offering {
            tokens.push(v);
        }
    }

    {
        let mut p_stmt = tx.prepare(
            "SELECT character, perks_json, item, addons_json, offering FROM participants WHERE match_id = ?",
        )?;
        let p_rows = p_stmt.query_map(params![match_id], |r| {
            Ok((
                r.get::<_, Option<String>>(0)?,
                r.get::<_, Option<String>>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, Option<String>>(3)?,
                r.get::<_, Option<String>>(4)?,
            ))
        })?;
        for row in p_rows {
            let (ch, pk, it, ad, of) = row?;
            if let Some(v) = ch {
                tokens.push(v);
            }
            tokens.extend(parse_json_string_vec(pk.as_deref()));
            if let Some(v) = it {
                tokens.push(v);
            }
            tokens.extend(parse_json_string_vec(ad.as_deref()));
            if let Some(v) = of {
                tokens.push(v);
            }
        }
    }

    if let Ok((note, tags_s)) = tx.query_row(
        "SELECT note, tags_json FROM match_notes WHERE match_id = ?",
        params![match_id],
        |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
    ) {
        if !note.trim().is_empty() {
            tokens.push(note);
        }
        tokens.extend(parse_json_string_vec(Some(&tags_s)));
    }

    let content = tokens
        .into_iter()
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .collect::<Vec<_>>()
        .join(" | ");

    tx.execute(
        "INSERT INTO matches_fts (match_id, content) VALUES (?, ?)",
        params![match_id, content],
    )?;

    Ok(())
}

pub fn build_fts_query(raw: &str) -> Option<String> {
    let terms: Vec<String> = raw
        .split_whitespace()
        .map(|w| {
            w.chars()
                .filter(|c| c.is_alphanumeric() || *c == '_' || *c == '-')
                .collect::<String>()
        })
        .filter(|w| !w.is_empty())
        .map(|w| format!("\"{}\"*", w.replace('"', "")))
        .collect();

    if terms.is_empty() {
        None
    } else {
        Some(terms.join(" AND "))
    }
}

impl Database {
    pub fn query_matches(&self, q: &MatchQuery) -> anyhow::Result<MatchPage> {
        let catalog = self.load_asset_catalog()?;
        let user_email = self.user_email_filter();

        let mut clauses: Vec<String> = Vec::new();
        let mut owned_params: Vec<String> = Vec::new();
        let mut int_params: Vec<i64> = Vec::new();
        // Track param order cleanly via boxed ToSql
        enum ParamVal {
            Str(String),
            Int(i64),
        }
        let mut bind_vals: Vec<ParamVal> = Vec::new();

        if let Some(email) = user_email {
            clauses.push("m.user_email = ?".to_string());
            bind_vals.push(ParamVal::Str(email.to_string()));
        } else {
            clauses.push("m.user_email IS NULL".to_string());
        }

        if let Some(search) = q.search.as_deref().and_then(build_fts_query) {
            clauses.push(
                "m.id IN (SELECT match_id FROM matches_fts WHERE matches_fts MATCH ?)".to_string(),
            );
            bind_vals.push(ParamVal::Str(search));
        }

        if let Some(role) = q.role.as_deref().filter(|r| *r == "survivor" || *r == "killer") {
            clauses.push("m.role = ?".to_string());
            bind_vals.push(ParamVal::Str(role.to_string()));
        }

        if let Some(gt) = q
            .game_type
            .as_deref()
            .filter(|g| !g.is_empty() && !g.eq_ignore_ascii_case("all"))
        {
            if gt.eq_ignore_ascii_case("2v8") {
                clauses.push("(m.game_type LIKE '%2v8%' OR k.kills_count > 4)".to_string());
            } else {
                clauses.push(
                    "(m.game_type IS NULL OR (m.game_type NOT LIKE '%2v8%' AND m.game_type != 'MapShowcase'))"
                        .to_string(),
                );
            }
        } else {
            clauses.push("(m.game_type IS NULL OR m.game_type != 'MapShowcase')".to_string());
        }

        if let Some(from) = q.date_from.as_deref().filter(|s| !s.trim().is_empty()) {
            clauses.push("substr(m.played_at, 1, 10) >= ?".to_string());
            bind_vals.push(ParamVal::Str(from.trim().to_string()));
        }

        if let Some(to) = q.date_to.as_deref().filter(|s| !s.trim().is_empty()) {
            clauses.push("substr(m.played_at, 1, 10) <= ?".to_string());
            bind_vals.push(ParamVal::Str(to.trim().to_string()));
        }

        if let Some(map) = q.map.as_deref().filter(|s| !s.trim().is_empty()) {
            clauses.push("LOWER(m.map) = LOWER(?)".to_string());
            bind_vals.push(ParamVal::Str(map.trim().to_string()));
        }

        if let Some(killer) = q.killer.as_deref().filter(|s| !s.trim().is_empty()) {
            clauses.push(
                "(LOWER(k.killer) = LOWER(?) OR (m.role = 'killer' AND LOWER(m.character) = LOWER(?)))"
                    .to_string(),
            );
            bind_vals.push(ParamVal::Str(killer.trim().to_string()));
            bind_vals.push(ParamVal::Str(killer.trim().to_string()));
        }

        if let Some(ch) = q.character.as_deref().filter(|s| !s.trim().is_empty()) {
            clauses.push(
                "(LOWER(m.character) = LOWER(?) OR EXISTS (SELECT 1 FROM participants p WHERE p.match_id = m.id AND LOWER(p.character) = LOWER(?)))"
                    .to_string(),
            );
            bind_vals.push(ParamVal::Str(ch.trim().to_string()));
            bind_vals.push(ParamVal::Str(ch.trim().to_string()));
        }

        if let Some(perk) = q.perk.as_deref().filter(|s| !s.trim().is_empty()) {
            let pat = format!("%{}%", perk.trim());
            clauses.push(
                "(l.perks_json LIKE ? OR k.perks_json LIKE ? OR EXISTS (SELECT 1 FROM participants p WHERE p.match_id = m.id AND p.perks_json LIKE ?))"
                    .to_string(),
            );
            bind_vals.push(ParamVal::Str(pat.clone()));
            bind_vals.push(ParamVal::Str(pat.clone()));
            bind_vals.push(ParamVal::Str(pat));
        }

        if let Some(tag) = q.tag.as_deref().filter(|s| !s.trim().is_empty()) {
            let pat = format!("%\"{}%", tag.trim());
            clauses.push("mn.tags_json LIKE ?".to_string());
            bind_vals.push(ParamVal::Str(pat));
        }

        if let Some(min_score) = q.min_score {
            clauses.push("COALESCE(m.score, 0) >= ?".to_string());
            bind_vals.push(ParamVal::Int(min_score));
        }

        if let Some(min_dur) = q.min_duration_sec {
            clauses.push("COALESCE(m.duration_sec, 0) >= ?".to_string());
            bind_vals.push(ParamVal::Int(min_dur));
        }

        if let Some(max_dur) = q.max_duration_sec {
            clauses.push("COALESCE(m.duration_sec, 0) <= ?".to_string());
            bind_vals.push(ParamVal::Int(max_dur));
        }

        let _ = (&mut owned_params, &mut int_params);

        let where_sql = if clauses.is_empty() {
            String::new()
        } else {
            format!("WHERE {}", clauses.join(" AND "))
        };

        let order_sql = match q.sort_by {
            SortBy::PlayedAtDesc => "m.played_at DESC",
            SortBy::PlayedAtAsc => "m.played_at ASC",
            SortBy::ScoreDesc => "COALESCE(m.score, 0) DESC, m.played_at DESC",
            SortBy::DurationDesc => "COALESCE(m.duration_sec, 0) DESC, m.played_at DESC",
            SortBy::KillsDesc => "COALESCE(k.kills_count, 0) DESC, m.played_at DESC",
        };

        let full_sql = format!(
            "SELECT m.id, m.source_id, m.played_at, m.role, m.character, m.map, m.map_realm,
                    m.duration_sec, m.result, m.score, m.game_type, m.imported_at, m.user_email,
                    l.perks_json, l.item, l.addons_json, l.offering,
                    k.killer, k.kills_count, k.perks_json, k.addons_json, k.offering,
                    mn.note, mn.tags_json,
                    (SELECT COUNT(*) FROM participants p WHERE p.match_id = m.id AND p.role = 'survivor'
                     AND (p.result LIKE '%escape%' OR p.result LIKE '%escaped%' OR p.result LIKE '%fugiu%')) AS esc_parts,
                    (SELECT COUNT(*) FROM participants p WHERE p.match_id = m.id AND p.role = 'survivor') AS surv_parts
             FROM matches m
             LEFT JOIN loadouts l ON l.match_id = m.id
             LEFT JOIN killer_info k ON k.match_id = m.id
             LEFT JOIN match_notes mn ON mn.match_id = m.id
             {where_sql}
             ORDER BY {order_sql}"
        );

        let params_refs: Vec<&dyn ToSql> = bind_vals
            .iter()
            .map(|p| match p {
                ParamVal::Str(s) => s as &dyn ToSql,
                ParamVal::Int(i) => i as &dyn ToSql,
            })
            .collect();

        let mut stmt = self.conn.prepare(&full_sql)?;
        let rows = stmt
            .query_map(params_refs.as_slice(), |r| {
                let id: String = r.get(0)?;
                let role: String = r.get(3)?;
                let character: Option<String> = r.get(4)?;
                let map: Option<String> = r.get(5)?;
                let result: Option<String> = r.get(8)?;
                let game_type: Option<String> = r.get(10)?;
                let k_killer: Option<String> = r.get(17)?;
                let k_kills: Option<i64> = r.get(18)?;
                let k_perks: Option<String> = r.get(19)?;
                let k_addons: Option<String> = r.get(20)?;
                let k_offering: Option<String> = r.get(21)?;
                let has_killer = k_killer.is_some() || k_kills.is_some() || k_perks.is_some();

                let esc_parts: i64 = r.get(24)?;
                let surv_parts: i64 = r.get(25)?;
                let (is_win, is_draw, eff_kills) = compute_outcome(
                    &role,
                    result.as_deref(),
                    game_type.as_deref(),
                    k_kills,
                    esc_parts.max(0) as usize,
                    surv_parts.max(0) as usize,
                );

                let l_perks: Option<String> = r.get(13)?;
                let l_addons: Option<String> = r.get(15)?;
                let tags_s: Option<String> = r.get(23)?;

                Ok((
                    MatchRecord {
                        id,
                        source_id: r.get(1)?,
                        played_at: r.get(2)?,
                        role,
                        character: character.clone(),
                        map: map.clone(),
                        map_realm: r.get(6)?,
                        duration_sec: r.get(7)?,
                        result,
                        score: r.get(9)?,
                        game_type,
                        imported_at: r.get(11)?,
                        user_email: r.get(12)?,
                        character_image: character
                            .as_deref()
                            .and_then(|c| resolve_character_image(&catalog, c)),
                        map_image: map.as_deref().and_then(|m| catalog.maps.get(m).cloned()),
                        loadout: Loadout {
                            perks: parse_json_string_vec(l_perks.as_deref()),
                            item: r.get(14)?,
                            addons: parse_json_string_vec(l_addons.as_deref()),
                            offering: r.get(16)?,
                        },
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
                        note: r.get(22)?,
                        tags: parse_json_string_vec(tags_s.as_deref()),
                        is_win,
                        is_draw,
                    },
                    eff_kills,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;

        // Apply optional result_filter (which depends on computed outcome or exact status)
        let res_filter = q
            .result_filter
            .as_deref()
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty() && s != "all");

        let filtered: Vec<(MatchRecord, i64)> = rows
            .into_iter()
            .filter(|(m, eff_kills)| {
                let Some(rf) = res_filter.as_deref() else {
                    return true;
                };
                match rf {
                    "win" => m.is_win,
                    "draw" => m.is_draw,
                    "loss" => !m.is_win && !m.is_draw,
                    "escaped" => is_player_escaped(m.result.as_deref()),
                    "sacrificed" | "dead" | "disconnected" | "defeat" => m
                        .result
                        .as_deref()
                        .map(|r| r.to_ascii_lowercase().contains(rf))
                        .unwrap_or(false),
                    "4k" => *eff_kills == 4,
                    "3k" => *eff_kills == 3,
                    "2k" => *eff_kills == 2,
                    "1k" => *eff_kills == 1,
                    "0k" => *eff_kills == 0,
                    _ => true,
                }
            })
            .collect();

        let total_count = filtered.len();
        let mut summary = FilteredSummary {
            total: total_count,
            ..Default::default()
        };
        let mut score_sum: i64 = 0;
        let mut score_cnt: usize = 0;
        let mut dur_sum: i64 = 0;
        let mut dur_cnt: usize = 0;
        let mut killer_kills_sum: i64 = 0;

        for (m, eff_kills) in &filtered {
            if let Some(sc) = m.score {
                score_sum += sc;
                score_cnt += 1;
            }
            if let Some(d) = m.duration_sec.filter(|&d| d > 0) {
                dur_sum += d;
                dur_cnt += 1;
            }
            if m.role == "survivor" {
                summary.surv_count += 1;
                if is_player_escaped(m.result.as_deref()) {
                    summary.surv_escapes += 1;
                }
                if m.is_win {
                    summary.surv_wins += 1;
                }
            } else if m.role == "killer" {
                summary.killer_count += 1;
                if m.is_win {
                    summary.killer_wins += 1;
                }
                killer_kills_sum += *eff_kills;
            }
        }
        summary.avg_score = if score_cnt > 0 {
            score_sum / score_cnt as i64
        } else {
            0
        };
        summary.avg_duration_sec = if dur_cnt > 0 {
            dur_sum / dur_cnt as i64
        } else {
            0
        };
        summary.avg_kills = if summary.killer_count > 0 {
            ((killer_kills_sum as f64 / summary.killer_count as f64) * 10.0).round() / 10.0
        } else {
            0.0
        };

        // Slice page and hydrate participants in ONE query (zero N+1!)
        let limit = q.limit.clamp(1, 5000) as usize;
        let offset = q.offset as usize;
        let mut page_items: Vec<MatchRecord> = filtered
            .into_iter()
            .skip(offset)
            .take(limit)
            .map(|(m, _)| m)
            .collect();

        if !page_items.is_empty() {
            let placeholders = vec!["?"; page_items.len()].join(",");
            let part_sql = format!(
                "SELECT match_id, character, role, result, score, perks_json, item, addons_json, offering
                 FROM participants
                 WHERE match_id IN ({placeholders})
                 ORDER BY id ASC"
            );
            let id_params: Vec<&dyn ToSql> =
                page_items.iter().map(|m| &m.id as &dyn ToSql).collect();
            let mut p_stmt = self.conn.prepare(&part_sql)?;
            let mut by_match: BTreeMap<String, Vec<Participant>> = BTreeMap::new();
            let p_rows = p_stmt.query_map(id_params.as_slice(), |r| {
                let mid: String = r.get(0)?;
                let ch: Option<String> = r.get(1)?;
                let pk_s: Option<String> = r.get(5)?;
                let ad_s: Option<String> = r.get(7)?;
                let ch_img = ch
                    .as_deref()
                    .and_then(|c| resolve_character_image(&catalog, c));
                Ok((
                    mid,
                    Participant {
                        character: ch,
                        role: r.get::<_, Option<String>>(2)?.unwrap_or_else(|| "survivor".into()),
                        result: r.get(3)?,
                        score: r.get(4)?,
                        perks: parse_json_string_vec(pk_s.as_deref()),
                        item: r.get(6)?,
                        addons: parse_json_string_vec(ad_s.as_deref()),
                        offering: r.get(8)?,
                        character_image: ch_img,
                    },
                ))
            })?;
            for row in p_rows {
                let (mid, part) = row?;
                by_match.entry(mid).or_default().push(part);
            }
            for item in &mut page_items {
                if let Some(parts) = by_match.remove(&item.id) {
                    item.participants = parts;
                }
            }
        }

        Ok(MatchPage {
            items: page_items,
            total_count,
            summary,
        })
    }

    pub fn get_filter_facets(&self) -> anyhow::Result<FilterFacets> {
        let user_email = self.user_email_filter();
        let email_clause = if user_email.is_some() {
            "m.user_email = ?"
        } else {
            "m.user_email IS NULL"
        };

        let mut maps = BTreeSet::new();
        let mut killers = BTreeSet::new();
        let mut characters = BTreeSet::new();
        let mut perks = BTreeSet::new();
        let mut tags = BTreeSet::new();

        {
            let sql = format!(
                "SELECT m.map, m.character, m.role, k.killer, l.perks_json, k.perks_json, mn.tags_json
                 FROM matches m
                 LEFT JOIN killer_info k ON k.match_id = m.id
                 LEFT JOIN loadouts l ON l.match_id = m.id
                 LEFT JOIN match_notes mn ON mn.match_id = m.id
                 WHERE {email_clause}"
            );
            let mut stmt = self.conn.prepare(&sql)?;
            let mut mapper = |r: &rusqlite::Row<'_>| -> rusqlite::Result<()> {
                if let Ok(Some(v)) = r.get::<_, Option<String>>(0) {
                    if !v.trim().is_empty() && v != "?" {
                        maps.insert(v);
                    }
                }
                if let Ok(Some(v)) = r.get::<_, Option<String>>(1) {
                    if !v.trim().is_empty() && v != "?" {
                        characters.insert(v);
                    }
                }
                if let Ok(Some(v)) = r.get::<_, Option<String>>(3) {
                    if !v.trim().is_empty() && v != "?" {
                        killers.insert(v);
                    }
                }
                if let Ok(Some(s)) = r.get::<_, Option<String>>(4) {
                    for p in parse_json_string_vec(Some(&s)) {
                        perks.insert(p);
                    }
                }
                if let Ok(Some(s)) = r.get::<_, Option<String>>(5) {
                    for p in parse_json_string_vec(Some(&s)) {
                        perks.insert(p);
                    }
                }
                if let Ok(Some(s)) = r.get::<_, Option<String>>(6) {
                    for t in parse_json_string_vec(Some(&s)) {
                        tags.insert(t);
                    }
                }
                Ok(())
            };

            if let Some(email) = user_email {
                let _ = stmt.query_map(params![email], &mut mapper)?.collect::<Result<Vec<_>, _>>()?;
            } else {
                let _ = stmt.query_map([], &mut mapper)?.collect::<Result<Vec<_>, _>>()?;
            }
        }

        Ok(FilterFacets {
            maps: maps.into_iter().collect(),
            killers: killers.into_iter().collect(),
            characters: characters.into_iter().collect(),
            perks: perks.into_iter().collect(),
            tags: tags.into_iter().collect(),
        })
    }

    pub fn global_search(&self, query: &str) -> anyhow::Result<GlobalSearchResult> {
        let q = query.trim();
        if q.is_empty() {
            return Ok(GlobalSearchResult::default());
        }
        let lower = q.to_ascii_lowercase();
        let facets = self.get_filter_facets()?;

        let maps = facets
            .maps
            .into_iter()
            .filter(|v| v.to_ascii_lowercase().contains(&lower))
            .take(5)
            .collect();
        let killers = facets
            .killers
            .into_iter()
            .filter(|v| v.to_ascii_lowercase().contains(&lower))
            .take(5)
            .collect();
        let characters = facets
            .characters
            .into_iter()
            .filter(|v| v.to_ascii_lowercase().contains(&lower))
            .take(5)
            .collect();
        let perks = facets
            .perks
            .into_iter()
            .filter(|v| v.to_ascii_lowercase().contains(&lower))
            .take(6)
            .collect();

        let page = self.query_matches(&MatchQuery {
            search: Some(q.to_string()),
            limit: 5,
            ..Default::default()
        })?;

        Ok(GlobalSearchResult {
            matches: page.items,
            maps,
            killers,
            characters,
            perks,
        })
    }
}

pub fn resolve_character_image(catalog: &AssetCatalog, raw_name: &str) -> Option<String> {
    if let Some(u) = catalog.characters.get(raw_name) {
        return Some(u.clone());
    }
    let stripped = raw_name
        .strip_prefix("The ")
        .or_else(|| raw_name.strip_prefix("the "))
        .unwrap_or(raw_name)
        .trim();
    if let Some(u) = catalog.characters.get(stripped) {
        return Some(u.clone());
    }
    let with_the = format!("The {stripped}");
    if let Some(u) = catalog.characters.get(&with_the) {
        return Some(u.clone());
    }
    let _ = asset_url("");
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{KillerInfo, Loadout, MatchInput};

    #[test]
    fn fts5_search_handles_accents_and_filters() {
        let mut db = Database::open_in_memory(None).unwrap();
        let m = MatchInput {
            id: None,
            source_id: Some("fts-1".into()),
            played_at: "2026-12-03T18:00:00.000Z".into(),
            role: "survivor".into(),
            character: Some("Vee Boonyasak".into()),
            map: Some("Praça Arrasada".into()),
            map_realm: Some("The Decimated Borgo".into()),
            duration_sec: Some(720),
            result: Some("ESCAPED".into()),
            score: Some(45000),
            game_type: Some("Regular".into()),
            loadout: Some(Loadout {
                perks: vec!["Dead Hard".into(), "Litheness".into()],
                ..Default::default()
            }),
            killer_info: Some(KillerInfo {
                killer: Some("The Executioner".into()),
                kills_count: Some(1),
                perks: vec!["Nowhere to Hide".into()],
                ..Default::default()
            }),
            participants: vec![],
            raw: None,
        };
        db.ingest_matches(&[m]).unwrap();

        // Search without accent should match "Praça Arrasada" via unicode61 remove_diacritics 2
        let res = db
            .query_matches(&MatchQuery {
                search: Some("praca executioner".into()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(res.total_count, 1);
        assert_eq!(res.items[0].map.as_deref(), Some("Praça Arrasada"));
    }
}
