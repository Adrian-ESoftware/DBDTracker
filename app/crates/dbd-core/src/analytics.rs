use crate::db::{Database, asset_url, compute_outcome, is_player_escaped, parse_json_string_vec};
use crate::fts::resolve_character_image;
use crate::models::{
    BuildStats, CharacterStat, EntityInspection, HeatmapDayCell, HeatmapHourCell,
    HeatmapResponse, KillDistributionBucket, KillerStat, MapStat, MatchupStats, NameCount,
    OverviewStats, PerkStat, SessionStats, TrendBucket,
};
use chrono::{DateTime, Datelike, Duration, Timelike, Utc};
use rusqlite::{OptionalExtension, params};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};

fn percentage(count: usize, total: usize) -> f64 {
    if total == 0 {
        0.0
    } else {
        ((count as f64 * 1000.0) / total as f64).round() / 10.0
    }
}

struct CompactMatchRow {
    id: String,
    played_at: String,
    role: String,
    character: Option<String>,
    map: Option<String>,
    map_realm: Option<String>,
    duration_sec: Option<i64>,
    result: Option<String>,
    score: Option<i64>,
    game_type: Option<String>,
    killer: Option<String>,
    kills_count: Option<i64>,
    own_perks: Vec<String>,
    killer_perks: Vec<String>,
    esc_parts: usize,
    surv_parts: usize,
}

impl CompactMatchRow {
    fn is_showcase(&self) -> bool {
        self.game_type.as_deref() == Some("MapShowcase")
    }

    fn outcome(&self) -> (bool, bool, i64) {
        compute_outcome(
            &self.role,
            self.result.as_deref(),
            self.game_type.as_deref(),
            self.kills_count,
            self.esc_parts,
            self.surv_parts,
        )
    }

    fn effective_killer_name(&self) -> Option<&str> {
        self.killer.as_deref().or_else(|| {
            if self.role == "killer" {
                self.character.as_deref()
            } else {
                None
            }
        })
    }
}

impl Database {
    fn load_compact_matches(&self, global: bool) -> anyhow::Result<Vec<CompactMatchRow>> {
        let user_email = if global {
            None
        } else {
            self.user_email_filter()
        };

        let where_clause = if global {
            ""
        } else if user_email.is_some() {
            "WHERE m.user_email = ?"
        } else {
            "WHERE m.user_email IS NULL"
        };

        let sql = format!(
            "SELECT m.id, m.played_at, m.role, m.character, m.map, m.map_realm,
                    m.duration_sec, m.result, m.score, m.game_type,
                    k.killer, k.kills_count, l.perks_json, k.perks_json,
                    (SELECT COUNT(*) FROM participants p WHERE p.match_id = m.id AND p.role = 'survivor'
                     AND (p.result LIKE '%escape%' OR p.result LIKE '%escaped%' OR p.result LIKE '%fugiu%')) AS esc_parts,
                    (SELECT COUNT(*) FROM participants p WHERE p.match_id = m.id AND p.role = 'survivor') AS surv_parts
             FROM matches m
             LEFT JOIN killer_info k ON k.match_id = m.id
             LEFT JOIN loadouts l ON l.match_id = m.id
             {where_clause}
             ORDER BY m.played_at ASC"
        );

        let mut stmt = self.conn.prepare(&sql)?;
        let mapper = |r: &rusqlite::Row<'_>| -> rusqlite::Result<CompactMatchRow> {
            let own_s: Option<String> = r.get(12)?;
            let kill_s: Option<String> = r.get(13)?;
            let esc_parts: i64 = r.get(14)?;
            let surv_parts: i64 = r.get(15)?;
            Ok(CompactMatchRow {
                id: r.get(0)?,
                played_at: r.get(1)?,
                role: r.get(2)?,
                character: r.get(3)?,
                map: r.get(4)?,
                map_realm: r.get(5)?,
                duration_sec: r.get(6)?,
                result: r.get(7)?,
                score: r.get(8)?,
                game_type: r.get(9)?,
                killer: r.get(10)?,
                kills_count: r.get(11)?,
                own_perks: parse_json_string_vec(own_s.as_deref()),
                killer_perks: parse_json_string_vec(kill_s.as_deref()),
                esc_parts: esc_parts.max(0) as usize,
                surv_parts: surv_parts.max(0) as usize,
            })
        };

        let rows = if !global {
            if let Some(email) = user_email {
                stmt.query_map(params![email], mapper)?
                    .collect::<Result<Vec<_>, _>>()?
            } else {
                stmt.query_map([], mapper)?.collect::<Result<Vec<_>, _>>()?
            }
        } else {
            stmt.query_map([], mapper)?.collect::<Result<Vec<_>, _>>()?
        };

        Ok(rows.into_iter().filter(|m| !m.is_showcase()).collect())
    }

    pub fn get_overview(&self) -> anyhow::Result<OverviewStats> {
        let rows = self.load_compact_matches(false)?;
        let total = rows.len();
        let mut surv_total = 0usize;
        let mut surv_escapes = 0usize;
        let mut surv_wins = 0usize;
        let mut surv_draws = 0usize;
        let mut surv_losses = 0usize;

        let mut killer_total = 0usize;
        let mut four_k = 0usize;
        let mut killer_wins = 0usize;
        let mut killer_draws = 0usize;
        let mut killer_losses = 0usize;

        let mut score_sum: i64 = 0;
        let mut score_cnt: usize = 0;
        let mut total_dur: i64 = 0;

        for r in &rows {
            if let Some(s) = r.score {
                score_sum += s;
                score_cnt += 1;
            }
            if let Some(d) = r.duration_sec.filter(|&d| d > 0) {
                total_dur += d;
            }
            let (is_win, is_draw, kills) = r.outcome();
            if r.role == "survivor" {
                surv_total += 1;
                if is_player_escaped(r.result.as_deref()) {
                    surv_escapes += 1;
                }
                if is_win {
                    surv_wins += 1;
                } else if is_draw {
                    surv_draws += 1;
                } else {
                    surv_losses += 1;
                }
            } else if r.role == "killer" {
                killer_total += 1;
                if kills >= 4 {
                    four_k += 1;
                }
                if is_win {
                    killer_wins += 1;
                } else if is_draw {
                    killer_draws += 1;
                } else {
                    killer_losses += 1;
                }
            }
        }

        let surv_wr = if surv_total > 0 {
            ((surv_wins as f64 * 100.0) / surv_total as f64).round() as i64
        } else {
            0
        };
        let killer_wr = if killer_total > 0 {
            ((killer_wins as f64 * 100.0) / killer_total as f64).round() as i64
        } else {
            0
        };

        Ok(OverviewStats {
            total_matches: total,
            survivor_matches: surv_total,
            killer_matches: killer_total,
            survivor_escape_rate: percentage(surv_escapes, surv_total),
            killer_4k_rate: percentage(four_k, killer_total),
            survivor_winrate: surv_wr,
            killer_winrate: killer_wr,
            survivor_stats: format!("{surv_wins}V-{surv_draws}E-{surv_losses}D"),
            killer_stats: format!("{killer_wins}V-{killer_draws}E-{killer_losses}D"),
            average_score: if score_cnt > 0 {
                (score_sum as f64 / score_cnt as f64).round() as i64
            } else {
                0
            },
            total_duration_sec: total_dur,
        })
    }

    pub fn get_session_stats(&self, hours: i64) -> anyhow::Result<SessionStats> {
        let rows = self.load_compact_matches(false)?;
        let cutoff = Utc::now() - Duration::hours(hours.max(1));

        // Streaks across all matches (ordered ascending by played_at)
        let mut best_win_streak = 0usize;
        let mut run_win = 0usize;
        let mut last_streak_type = "none".to_string();
        let mut last_streak_count = 0usize;

        for r in &rows {
            let (is_win, is_draw, _) = r.outcome();
            if is_win {
                run_win += 1;
                if run_win > best_win_streak {
                    best_win_streak = run_win;
                }
                if last_streak_type == "win" {
                    last_streak_count += 1;
                } else {
                    last_streak_type = "win".to_string();
                    last_streak_count = 1;
                }
            } else if is_draw {
                run_win = 0;
                if last_streak_type == "draw" {
                    last_streak_count += 1;
                } else {
                    last_streak_type = "draw".to_string();
                    last_streak_count = 1;
                }
            } else {
                run_win = 0;
                if last_streak_type == "loss" {
                    last_streak_count += 1;
                } else {
                    last_streak_type = "loss".to_string();
                    last_streak_count = 1;
                }
            }
        }

        let mut stats = SessionStats {
            hours,
            current_streak_type: last_streak_type,
            current_streak_count: last_streak_count,
            best_win_streak,
            ..Default::default()
        };

        let mut killer_counts: HashMap<String, usize> = HashMap::new();
        for r in &rows {
            let Ok(dt) = DateTime::parse_from_rfc3339(&r.played_at) else {
                continue;
            };
            if dt.with_timezone(&Utc) < cutoff {
                continue;
            }
            stats.total_matches += 1;
            stats.total_bp += r.score.unwrap_or(0);
            stats.total_duration_sec += r.duration_sec.unwrap_or(0).max(0);

            let (is_win, is_draw, _) = r.outcome();
            if is_win {
                stats.wins += 1;
            } else if is_draw {
                stats.draws += 1;
            } else {
                stats.losses += 1;
            }

            if r.role == "survivor" {
                stats.surv_matches += 1;
                if is_player_escaped(r.result.as_deref()) {
                    stats.surv_escapes += 1;
                }
                if let Some(k) = &r.killer {
                    *killer_counts.entry(k.clone()).or_default() += 1;
                }
            } else if r.role == "killer" {
                stats.killer_matches += 1;
                if is_win {
                    stats.killer_wins += 1;
                }
            }
        }

        let mut top_killers: Vec<NameCount> = killer_counts
            .into_iter()
            .map(|(name, count)| NameCount { name, count })
            .collect();
        top_killers.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.name.cmp(&b.name)));
        top_killers.truncate(5);
        stats.top_killers_today = top_killers;

        Ok(stats)
    }

    pub fn get_trends(
        &self,
        granularity: &str,
        days: Option<i64>,
    ) -> anyhow::Result<Vec<TrendBucket>> {
        let rows = self.load_compact_matches(false)?;
        let cutoff = days.map(|d| Utc::now() - Duration::days(d.max(1)));

        #[derive(Default)]
        struct Acc {
            total: usize,
            surv_matches: usize,
            surv_escapes: usize,
            surv_wins: usize,
            killer_matches: usize,
            killer_wins: usize,
            killer_kills: i64,
            total_score: i64,
            score_cnt: usize,
        }

        let mut buckets: BTreeMap<String, Acc> = BTreeMap::new();
        for r in &rows {
            let Ok(dt) = DateTime::parse_from_rfc3339(&r.played_at) else {
                continue;
            };
            let utc_dt = dt.with_timezone(&Utc);
            if let Some(cut) = cutoff {
                if utc_dt < cut {
                    continue;
                }
            }
            let local_dt = dt.with_timezone(&chrono::Local);
            let bucket = match granularity {
                "month" => local_dt.format("%Y-%m").to_string(),
                "week" => {
                    let iso = local_dt.iso_week();
                    format!("{:04}-W{:02}", iso.year(), iso.week())
                }
                _ => local_dt.format("%Y-%m-%d").to_string(),
            };

            let entry = buckets.entry(bucket).or_default();
            entry.total += 1;
            if let Some(s) = r.score {
                entry.total_score += s;
                entry.score_cnt += 1;
            }
            let (is_win, _, kills) = r.outcome();
            if r.role == "survivor" {
                entry.surv_matches += 1;
                if is_player_escaped(r.result.as_deref()) {
                    entry.surv_escapes += 1;
                }
                if is_win {
                    entry.surv_wins += 1;
                }
            } else if r.role == "killer" {
                entry.killer_matches += 1;
                entry.killer_kills += kills;
                if is_win {
                    entry.killer_wins += 1;
                }
            }
        }

        Ok(buckets
            .into_iter()
            .map(|(bucket, a)| TrendBucket {
                bucket,
                total: a.total,
                surv_matches: a.surv_matches,
                surv_escapes: a.surv_escapes,
                surv_winrate: percentage(a.surv_wins, a.surv_matches),
                killer_matches: a.killer_matches,
                killer_wins: a.killer_wins,
                killer_winrate: percentage(a.killer_wins, a.killer_matches),
                killer_avg_kills: if a.killer_matches > 0 {
                    ((a.killer_kills as f64 / a.killer_matches as f64) * 10.0).round() / 10.0
                } else {
                    0.0
                },
                avg_score: if a.score_cnt > 0 {
                    a.total_score / a.score_cnt as i64
                } else {
                    0
                },
                total_score: a.total_score,
            })
            .collect())
    }

    pub fn get_activity_heatmap(&self, days: i64) -> anyhow::Result<HeatmapResponse> {
        let rows = self.load_compact_matches(false)?;
        let cutoff = Utc::now() - Duration::days(days.max(1));

        let mut hour_grid: BTreeMap<(u8, u8), (usize, usize)> = BTreeMap::new();
        let mut day_grid: BTreeMap<String, (usize, usize)> = BTreeMap::new();

        for r in &rows {
            let Ok(dt) = DateTime::parse_from_rfc3339(&r.played_at) else {
                continue;
            };
            if dt.with_timezone(&Utc) < cutoff {
                continue;
            }
            let local_dt = dt.with_timezone(&chrono::Local);
            let weekday = local_dt.weekday().num_days_from_sunday() as u8;
            let hour = local_dt.hour() as u8;
            let day_key = local_dt.format("%Y-%m-%d").to_string();

            let (is_win, _, _) = r.outcome();
            let he = hour_grid.entry((weekday, hour)).or_insert((0, 0));
            he.0 += 1;
            if is_win {
                he.1 += 1;
            }

            let de = day_grid.entry(day_key).or_insert((0, 0));
            de.0 += 1;
            if is_win {
                de.1 += 1;
            }
        }

        let by_hour = hour_grid
            .into_iter()
            .map(|((weekday, hour), (count, wins))| HeatmapHourCell {
                weekday,
                hour,
                count,
                wins,
                winrate: percentage(wins, count),
            })
            .collect();

        let by_day = day_grid
            .into_iter()
            .map(|(date, (count, wins))| HeatmapDayCell {
                date,
                count,
                wins,
                winrate: percentage(wins, count),
            })
            .collect();

        Ok(HeatmapResponse { by_hour, by_day })
    }

    pub fn get_kill_distribution(&self) -> anyhow::Result<Vec<KillDistributionBucket>> {
        let rows = self.load_compact_matches(false)?;
        let mut map: BTreeMap<i64, (usize, usize)> = BTreeMap::new();
        for k in 0..=4 {
            map.insert(k, (0, 0));
        }

        for r in &rows {
            let (_, _, kills) = r.outcome();
            let entry = map.entry(kills).or_insert((0, 0));
            if r.role == "killer" {
                entry.0 += 1;
            } else {
                entry.1 += 1;
            }
        }

        Ok(map
            .into_iter()
            .map(|(kills, (killer_matches, survivor_matches))| KillDistributionBucket {
                kills,
                killer_matches,
                survivor_matches,
            })
            .collect())
    }

    pub fn get_builds(&self, role_filter: &str, min_matches: usize) -> anyhow::Result<Vec<BuildStats>> {
        let rows = self.load_compact_matches(false)?;
        #[derive(Default)]
        struct Acc {
            perks: Vec<String>,
            role: String,
            count: usize,
            wins: usize,
            escapes: usize,
            kills: i64,
            score_sum: i64,
            score_cnt: usize,
        }

        let mut groups: HashMap<String, Acc> = HashMap::new();
        for r in &rows {
            if role_filter != "all" && r.role != role_filter {
                continue;
            }
            if r.own_perks.is_empty() {
                continue;
            }
            let mut sorted_perks: Vec<String> = r
                .own_perks
                .iter()
                .map(|p| p.trim().to_string())
                .filter(|p| !p.is_empty())
                .collect();
            sorted_perks.sort_by_key(|a| a.to_ascii_lowercase());
            sorted_perks.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
            if sorted_perks.is_empty() {
                continue;
            }

            let key = format!(
                "{}|{}",
                r.role,
                sorted_perks
                    .iter()
                    .map(|p| p.to_ascii_lowercase())
                    .collect::<Vec<_>>()
                    .join("+")
            );
            let acc = groups.entry(key).or_insert_with(|| Acc {
                perks: sorted_perks,
                role: r.role.clone(),
                ..Default::default()
            });
            acc.count += 1;
            let (is_win, _, kills) = r.outcome();
            if is_win {
                acc.wins += 1;
            }
            if r.role == "survivor" && is_player_escaped(r.result.as_deref()) {
                acc.escapes += 1;
            }
            if r.role == "killer" {
                acc.kills += kills;
            }
            if let Some(s) = r.score {
                acc.score_sum += s;
                acc.score_cnt += 1;
            }
        }

        let mut out: Vec<BuildStats> = groups
            .into_values()
            .filter(|a| a.count >= min_matches.max(1))
            .map(|a| BuildStats {
                perks: a.perks,
                escape_rate: if a.role == "survivor" {
                    Some(percentage(a.escapes, a.count))
                } else {
                    None
                },
                avg_kills: if a.role == "killer" {
                    Some(((a.kills as f64 / a.count as f64) * 10.0).round() / 10.0)
                } else {
                    None
                },
                winrate: percentage(a.wins, a.count),
                avg_score: if a.score_cnt > 0 {
                    a.score_sum / a.score_cnt as i64
                } else {
                    0
                },
                role: a.role,
                count: a.count,
                wins: a.wins,
            })
            .collect();

        out.sort_by(|a, b| {
            b.count
                .cmp(&a.count)
                .then_with(|| b.winrate.partial_cmp(&a.winrate).unwrap_or(std::cmp::Ordering::Equal))
        });
        out.truncate(50);
        Ok(out)
    }

    pub fn get_matchups(&self, mode: &str, min_matches: usize) -> anyhow::Result<Vec<MatchupStats>> {
        let rows = self.load_compact_matches(false)?;
        #[derive(Default)]
        struct Acc {
            primary: String,
            secondary: String,
            count: usize,
            wins: usize,
            escapes: usize,
            killer_cnt: usize,
            kills: i64,
            dur_sum: i64,
            dur_cnt: usize,
        }

        let mut groups: HashMap<(String, String), Acc> = HashMap::new();
        for r in &rows {
            let (primary, secondary) = if mode == "char_x_killer" {
                if r.role != "survivor" {
                    continue;
                }
                let Some(ch) = r.character.as_deref().filter(|s| !s.is_empty() && *s != "?") else {
                    continue;
                };
                let Some(k) = r.killer.as_deref().filter(|s| !s.is_empty() && *s != "?") else {
                    continue;
                };
                (ch.to_string(), k.to_string())
            } else {
                let Some(k) = r.effective_killer_name().filter(|s| !s.is_empty() && *s != "?") else {
                    continue;
                };
                let Some(m) = r.map.as_deref().filter(|s| !s.is_empty() && *s != "?") else {
                    continue;
                };
                (k.to_string(), m.to_string())
            };

            let acc = groups
                .entry((primary.clone(), secondary.clone()))
                .or_insert_with(|| Acc {
                    primary,
                    secondary,
                    ..Default::default()
                });
            acc.count += 1;
            let (is_win, _, kills) = r.outcome();
            if is_win {
                acc.wins += 1;
            }
            if r.role == "survivor" && is_player_escaped(r.result.as_deref()) {
                acc.escapes += 1;
            }
            if r.role == "killer" {
                acc.killer_cnt += 1;
                acc.kills += kills;
            }
            if let Some(d) = r.duration_sec.filter(|&d| d > 0) {
                acc.dur_sum += d;
                acc.dur_cnt += 1;
            }
        }

        let mut out: Vec<MatchupStats> = groups
            .into_values()
            .filter(|a| a.count >= min_matches.max(1))
            .map(|a| MatchupStats {
                primary: a.primary,
                secondary: a.secondary,
                count: a.count,
                wins: a.wins,
                winrate: percentage(a.wins, a.count),
                escape_rate: if a.killer_cnt == 0 {
                    Some(percentage(a.escapes, a.count))
                } else {
                    None
                },
                avg_kills: if a.killer_cnt > 0 {
                    Some(((a.kills as f64 / a.killer_cnt as f64) * 10.0).round() / 10.0)
                } else {
                    None
                },
                avg_duration_sec: if a.dur_cnt > 0 {
                    a.dur_sum / a.dur_cnt as i64
                } else {
                    0
                },
            })
            .collect();

        out.sort_by(|a, b| b.count.cmp(&a.count));
        out.truncate(80);
        Ok(out)
    }

    pub fn get_killers(&self, global: bool) -> anyhow::Result<Vec<KillerStat>> {
        let catalog = self.load_asset_catalog()?;
        let rows = self.load_compact_matches(global)?;

        #[derive(Default)]
        struct Acc {
            count: usize,
            wins: usize,
            personal_escapes: usize,
            total_kills: i64,
        }

        let mut groups: HashMap<String, Acc> = HashMap::new();
        let mut total = 0usize;
        for r in &rows {
            if r.role != "survivor" {
                continue;
            }
            let Some(k_name) = r.killer.as_deref().filter(|s| !s.is_empty()) else {
                continue;
            };
            total += 1;
            let g = groups.entry(k_name.to_string()).or_default();
            g.count += 1;
            let (surv_win, _, kills) = r.outcome();
            g.total_kills += kills;
            if surv_win {
                g.wins += 1;
            }
            if is_player_escaped(r.result.as_deref()) {
                g.personal_escapes += 1;
            }
        }

        let mut out: Vec<KillerStat> = groups
            .into_iter()
            .map(|(name, s)| KillerStat {
                image: resolve_character_image(&catalog, &name),
                killer: name,
                count: s.count,
                pct: percentage(s.count, total),
                winrate: ((s.wins as f64 * 100.0) / s.count.max(1) as f64).round() as i64,
                escape_rate: ((s.personal_escapes as f64 * 100.0) / s.count.max(1) as f64).round()
                    as i64,
                avg_kills: ((s.total_kills as f64 / s.count.max(1) as f64) * 10.0).round() / 10.0,
            })
            .collect();
        out.sort_by(|a, b| b.count.cmp(&a.count));
        Ok(out)
    }

    pub fn get_maps(&self, global: bool) -> anyhow::Result<Vec<MapStat>> {
        let catalog = self.load_asset_catalog()?;
        let rows = self.load_compact_matches(global)?;

        #[derive(Default)]
        struct Acc {
            count: usize,
            wins: usize,
            realm: Option<String>,
            surv_count: usize,
            surv_wins: usize,
            surv_escapes: usize,
            killer_count: usize,
            killer_wins: usize,
            killer_kills: i64,
            killers_map: HashMap<String, usize>,
        }

        let mut groups: HashMap<String, Acc> = HashMap::new();
        let mut total = 0usize;
        for r in &rows {
            let Some(map_name) = r.map.as_deref().filter(|s| !s.is_empty()) else {
                continue;
            };
            total += 1;
            let g = groups.entry(map_name.to_string()).or_default();
            g.count += 1;
            if g.realm.is_none() {
                g.realm = r.map_realm.clone();
            }
            if let Some(k) = r.effective_killer_name() {
                *g.killers_map.entry(k.to_string()).or_default() += 1;
            }
            let (is_win, _, kills) = r.outcome();
            if r.role == "survivor" {
                g.surv_count += 1;
                if is_win {
                    g.wins += 1;
                    g.surv_wins += 1;
                }
                if is_player_escaped(r.result.as_deref()) {
                    g.surv_escapes += 1;
                }
            } else if r.role == "killer" {
                g.killer_count += 1;
                g.killer_kills += kills;
                if is_win {
                    g.wins += 1;
                    g.killer_wins += 1;
                }
            }
        }

        let mut out: Vec<MapStat> = groups
            .into_iter()
            .map(|(name, s)| {
                let top_killer = s
                    .killers_map
                    .into_iter()
                    .max_by_key(|(_, c)| *c)
                    .map(|(k, _)| k);
                MapStat {
                    image: catalog.maps.get(&name).cloned(),
                    map: name,
                    count: s.count,
                    pct: percentage(s.count, total),
                    winrate: ((s.wins as f64 * 100.0) / s.count.max(1) as f64).round() as i64,
                    surv_count: s.surv_count,
                    surv_winrate: (s.surv_count > 0).then(|| {
                        ((s.surv_wins as f64 * 100.0) / s.surv_count as f64).round() as i64
                    }),
                    surv_escape_rate: (s.surv_count > 0).then(|| {
                        ((s.surv_escapes as f64 * 100.0) / s.surv_count as f64).round() as i64
                    }),
                    killer_count: s.killer_count,
                    killer_winrate: (s.killer_count > 0).then(|| {
                        ((s.killer_wins as f64 * 100.0) / s.killer_count as f64).round() as i64
                    }),
                    avg_kills: (s.killer_count > 0).then(|| {
                        ((s.killer_kills as f64 / s.killer_count as f64) * 10.0).round() / 10.0
                    }),
                    top_killer,
                    realm: s.realm,
                }
            })
            .collect();
        out.sort_by(|a, b| b.count.cmp(&a.count));
        Ok(out)
    }

    pub fn get_perks(
        &self,
        scope: &str,
        global: bool,
        period: &str,
    ) -> anyhow::Result<Vec<PerkStat>> {
        let catalog = self.load_asset_catalog()?;
        let email_key = self.section_email_key();
        let target_period = if period == "30-days" {
            "30-days"
        } else {
            "all-time"
        };

        if !global && (scope == "own-survivor" || scope == "own-killer") {
            let role_target = if scope == "own-survivor" {
                "perks-survivor"
            } else {
                "perks-killer"
            };
            let official_raw: Option<String> = self
                .conn
                .query_row(
                    "SELECT raw_json FROM official_sections
                     WHERE user_email = ? AND role = ?
                     ORDER BY (CASE WHEN period=? THEN 0 WHEN period='all-time' THEN 1 WHEN period='30-days' THEN 2 ELSE 3 END) ASC
                     LIMIT 1",
                    params![email_key, role_target, target_period],
                    |r| r.get(0),
                )
                .optional()?;

            if let Some(raw_s) = official_raw {
                if let Ok(Value::Array(list)) = serde_json::from_str::<Value>(&raw_s) {
                    if !list.is_empty() {
                        let mut out: Vec<PerkStat> = list
                            .into_iter()
                            .filter_map(|p| {
                                let name = p
                                    .get("loadout_perk_name")
                                    .or_else(|| p.get("name"))
                                    .and_then(|v| v.as_str())?
                                    .to_string();
                                let img = p
                                    .pointer("/image/path")
                                    .and_then(|v| v.as_str())
                                    .and_then(asset_url)
                                    .or_else(|| catalog.perks.get(&name).cloned());
                                let wr = p
                                    .get("escape_rate")
                                    .or_else(|| p.get("kill_rate"))
                                    .and_then(|v| v.as_f64())
                                    .map(|v| (v * 100.0).round() as i64);
                                Some(PerkStat {
                                    perk: name,
                                    image: img,
                                    count: p.get("matches_played").and_then(|v| v.as_u64()).unwrap_or(0) as usize,
                                    pct: (p.get("pick_rate").and_then(|v| v.as_f64()).unwrap_or(0.0) * 100.0).round(),
                                    winrate: wr,
                                })
                            })
                            .collect();
                        out.sort_by(|a, b| b.count.cmp(&a.count));
                        return Ok(out);
                    }
                }
            }
        }

        let user_email = if global {
            None
        } else {
            self.user_email_filter()
        };

        let mut rows_perks: Vec<Vec<String>> = Vec::new();
        let collect_sql = |sql_with_email: &str, sql_no_email: &str| -> anyhow::Result<Vec<Vec<String>>> {
            let mut list = Vec::new();
            if let Some(email) = user_email {
                let mut stmt = self.conn.prepare(sql_with_email)?;
                let res = stmt.query_map(params![email], |r| r.get::<_, Option<String>>(0))?;
                for row in res {
                    list.push(parse_json_string_vec(row?.as_deref()));
                }
            } else {
                let mut stmt = self.conn.prepare(sql_no_email)?;
                let res = stmt.query_map([], |r| r.get::<_, Option<String>>(0))?;
                for row in res {
                    list.push(parse_json_string_vec(row?.as_deref()));
                }
            }
            Ok(list)
        };

        match scope {
            "own-survivor" => {
                rows_perks = collect_sql(
                    "SELECT l.perks_json FROM loadouts l JOIN matches m ON l.match_id=m.id WHERE m.role='survivor' AND m.user_email = ?",
                    "SELECT l.perks_json FROM loadouts l JOIN matches m ON l.match_id=m.id WHERE m.role='survivor'",
                )?;
            }
            "own-killer" => {
                rows_perks = collect_sql(
                    "SELECT l.perks_json FROM loadouts l JOIN matches m ON l.match_id=m.id WHERE m.role='killer' AND m.user_email = ?",
                    "SELECT l.perks_json FROM loadouts l JOIN matches m ON l.match_id=m.id WHERE m.role='killer'",
                )?;
            }
            "others-survivor" => {
                rows_perks = collect_sql(
                    "SELECT p.perks_json FROM participants p JOIN matches m ON p.match_id=m.id WHERE p.role='survivor' AND m.user_email = ?",
                    "SELECT p.perks_json FROM participants p JOIN matches m ON p.match_id=m.id WHERE p.role='survivor'",
                )?;
            }
            "others-killer" => {
                rows_perks = collect_sql(
                    "SELECT k.perks_json FROM killer_info k JOIN matches m ON k.match_id=m.id WHERE m.role='survivor' AND k.perks_json IS NOT NULL AND m.user_email = ?",
                    "SELECT k.perks_json FROM killer_info k JOIN matches m ON k.match_id=m.id WHERE m.role='survivor' AND k.perks_json IS NOT NULL",
                )?;
            }
            "own" => {
                rows_perks = collect_sql(
                    "SELECT l.perks_json FROM loadouts l JOIN matches m ON l.match_id=m.id WHERE m.user_email = ?",
                    "SELECT l.perks_json FROM loadouts l JOIN matches m ON l.match_id=m.id",
                )?;
            }
            "killer" => {
                rows_perks = collect_sql(
                    "SELECT k.perks_json FROM killer_info k JOIN matches m ON k.match_id=m.id WHERE m.user_email = ?",
                    "SELECT k.perks_json FROM killer_info k JOIN matches m ON k.match_id=m.id",
                )?;
            }
            _ => {
                rows_perks.extend(collect_sql(
                    "SELECT l.perks_json FROM loadouts l JOIN matches m ON l.match_id=m.id WHERE m.user_email = ?",
                    "SELECT l.perks_json FROM loadouts l JOIN matches m ON l.match_id=m.id",
                )?);
                rows_perks.extend(collect_sql(
                    "SELECT p.perks_json FROM participants p JOIN matches m ON p.match_id=m.id WHERE m.user_email = ?",
                    "SELECT p.perks_json FROM participants p JOIN matches m ON p.match_id=m.id",
                )?);
            }
        }

        let total_rows = rows_perks.len();
        let mut counts: HashMap<String, usize> = HashMap::new();
        for perks in rows_perks {
            let unique: HashSet<String> = perks.into_iter().filter(|p| !p.trim().is_empty()).collect();
            for p in unique {
                *counts.entry(p).or_default() += 1;
            }
        }

        let mut out: Vec<PerkStat> = counts
            .into_iter()
            .map(|(perk, count)| PerkStat {
                image: catalog.perks.get(&perk).cloned(),
                perk,
                count,
                pct: percentage(count, total_rows),
                winrate: None,
            })
            .collect();
        out.sort_by(|a, b| b.count.cmp(&a.count));
        Ok(out)
    }

    pub fn get_characters(&self, role: &str, period: &str) -> anyhow::Result<Vec<CharacterStat>> {
        let email_key = self.section_email_key();
        let catalog = self.load_asset_catalog()?;
        let roles_to_fetch: &[&str] = match role {
            "survivor" => &["characters-survivor"],
            "killer" => &["characters-killer"],
            _ => &["characters-survivor", "characters-killer"],
        };
        let target_period = if period == "30-days" {
            "30-days"
        } else {
            "all-time"
        };

        let mut results = Vec::new();
        for r in roles_to_fetch {
            let raw_opt: Option<String> = self
                .conn
                .query_row(
                    "SELECT raw_json FROM official_sections
                     WHERE user_email = ? AND role = ?
                     ORDER BY (CASE WHEN period=? THEN 0 WHEN period='all-time' THEN 1 WHEN period='30-days' THEN 2 ELSE 3 END) ASC
                     LIMIT 1",
                    params![email_key, r, target_period],
                    |row| row.get(0),
                )
                .optional()?;

            if let Some(raw_s) = raw_opt {
                if let Ok(Value::Array(list)) = serde_json::from_str::<Value>(&raw_s) {
                    let clean_role = r.trim_start_matches("characters-").to_string();
                    for c in list {
                        let Some(name) = c
                            .get("character_name")
                            .or_else(|| c.get("character_id"))
                            .and_then(|v| v.as_str())
                            .map(|s| s.to_string())
                        else {
                            continue;
                        };
                        let img = c
                            .pointer("/image/path")
                            .and_then(|v| v.as_str())
                            .and_then(asset_url)
                            .or_else(|| resolve_character_image(&catalog, &name));
                        let winrate = c
                            .get("escape_rate")
                            .or_else(|| c.get("kill_rate"))
                            .and_then(|v| v.as_f64())
                            .map(|v| (v * 100.0).round() as i64);
                        results.push(CharacterStat {
                            character: name,
                            role: clean_role.clone(),
                            image: img,
                            count: c.get("matches_played").and_then(|v| v.as_u64()).unwrap_or(0) as usize,
                            pct: (c.get("pick_rate").and_then(|v| v.as_f64()).unwrap_or(0.0) * 100.0).round(),
                            winrate,
                            hours: c.get("hours_played_in_match").and_then(|v| v.as_f64()),
                        });
                    }
                }
            }
        }

        results.sort_by(|a, b| b.count.cmp(&a.count));
        Ok(results)
    }

    pub fn inspect_entity(&self, kind: &str, value: &str) -> anyhow::Result<EntityInspection> {
        let rows = self.load_compact_matches(false)?;
        let target_lower = value.trim().to_ascii_lowercase();

        let mut total_matches = 0usize;
        let mut surv_matches = 0usize;
        let mut surv_escapes = 0usize;
        let mut surv_wins = 0usize;
        let mut killer_matches = 0usize;
        let mut killer_wins = 0usize;
        let mut bp_sum: i64 = 0;
        let mut dur_sum: i64 = 0;
        let mut dur_cnt: usize = 0;
        let mut assoc: HashMap<String, usize> = HashMap::new();

        // For perk/character checks involving participants, query participant info only when needed
        let part_map: HashMap<String, Vec<(Option<String>, Vec<String>)>> =
            if kind == "perk" || kind == "character" {
                let mut m: HashMap<String, Vec<(Option<String>, Vec<String>)>> = HashMap::new();
                let mut stmt = self
                    .conn
                    .prepare("SELECT match_id, character, perks_json FROM participants")?;
                let p_rows = stmt.query_map([], |r| {
                    let mid: String = r.get(0)?;
                    let ch: Option<String> = r.get(1)?;
                    let pk_s: Option<String> = r.get(2)?;
                    Ok((mid, ch, parse_json_string_vec(pk_s.as_deref())))
                })?;
                for row in p_rows {
                    let (mid, ch, pk) = row?;
                    m.entry(mid).or_default().push((ch, pk));
                }
                m
            } else {
                HashMap::new()
            };

        for r in &rows {
            let matched = match kind {
                "map" => r
                    .map
                    .as_deref()
                    .map(|m| m.to_ascii_lowercase() == target_lower)
                    .unwrap_or(false),
                "killer" => r
                    .effective_killer_name()
                    .map(|k| k.to_ascii_lowercase() == target_lower)
                    .unwrap_or(false),
                "character" => {
                    r.character
                        .as_deref()
                        .map(|c| c.to_ascii_lowercase() == target_lower)
                        .unwrap_or(false)
                        || part_map
                            .get(&r.id)
                            .map(|ps| {
                                ps.iter().any(|(c, _)| {
                                    c.as_deref()
                                        .map(|x| x.to_ascii_lowercase() == target_lower)
                                        .unwrap_or(false)
                                })
                            })
                            .unwrap_or(false)
                }
                "perk" => {
                    r.own_perks
                        .iter()
                        .chain(r.killer_perks.iter())
                        .any(|p| p.to_ascii_lowercase() == target_lower)
                        || part_map
                            .get(&r.id)
                            .map(|ps| {
                                ps.iter().any(|(_, pk)| {
                                    pk.iter().any(|p| p.to_ascii_lowercase() == target_lower)
                                })
                            })
                            .unwrap_or(false)
                }
                _ => false,
            };

            if !matched {
                continue;
            }

            total_matches += 1;
            bp_sum += r.score.unwrap_or(0);
            if let Some(d) = r.duration_sec.filter(|&d| d > 0) {
                dur_sum += d;
                dur_cnt += 1;
            }

            let (is_win, _, _) = r.outcome();
            if r.role == "survivor" {
                surv_matches += 1;
                if is_player_escaped(r.result.as_deref()) {
                    surv_escapes += 1;
                }
                if is_win {
                    surv_wins += 1;
                }
            } else if r.role == "killer" {
                killer_matches += 1;
                if is_win {
                    killer_wins += 1;
                }
            }

            let assoc_key = if kind == "map" {
                r.effective_killer_name().map(|s| s.to_string())
            } else {
                r.map.clone()
            };
            if let Some(ak) = assoc_key {
                *assoc.entry(ak).or_default() += 1;
            }
        }

        let mut top_associations: Vec<NameCount> = assoc
            .into_iter()
            .map(|(name, count)| NameCount { name, count })
            .collect();
        top_associations.sort_by(|a, b| b.count.cmp(&a.count));
        top_associations.truncate(5);

        Ok(EntityInspection {
            kind: kind.to_string(),
            value: value.to_string(),
            total_matches,
            surv_matches,
            surv_escapes,
            surv_wins,
            killer_matches,
            killer_wins,
            avg_bp: if total_matches > 0 {
                bp_sum / total_matches as i64
            } else {
                0
            },
            avg_duration_sec: if dur_cnt > 0 {
                dur_sum / dur_cnt as i64
            } else {
                0
            },
            top_associations,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{KillerInfo, Loadout, MatchInput};

    #[test]
    fn builds_and_matchups_aggregate_correctly() {
        let mut db = Database::open_in_memory(None).unwrap();
        let m1 = MatchInput {
            id: None,
            source_id: Some("a1".into()),
            played_at: Utc::now().to_rfc3339(),
            role: "survivor".into(),
            character: Some("Meg Thomas".into()),
            map: Some("The Game".into()),
            map_realm: None,
            duration_sec: Some(600),
            result: Some("ESCAPED".into()),
            score: Some(30000),
            game_type: Some("Regular".into()),
            loadout: Some(Loadout {
                perks: vec!["Sprint Burst".into(), "Adrenaline".into()],
                ..Default::default()
            }),
            killer_info: Some(KillerInfo {
                killer: Some("The Nurse".into()),
                kills_count: Some(1),
                ..Default::default()
            }),
            participants: vec![],
            raw: None,
        };
        let m2 = MatchInput {
            source_id: Some("a2".into()),
            played_at: (Utc::now() - Duration::minutes(30)).to_rfc3339(),
            ..m1.clone()
        };
        db.ingest_matches(&[m1, m2]).unwrap();

        let builds = db.get_builds("survivor", 2).unwrap();
        assert_eq!(builds.len(), 1);
        assert_eq!(builds[0].count, 2);
        assert_eq!(builds[0].perks, vec!["Adrenaline", "Sprint Burst"]);

        let matchups = db.get_matchups("killer_x_map", 2).unwrap();
        assert_eq!(matchups.len(), 1);
        assert_eq!(matchups[0].primary, "The Nurse");
        assert_eq!(matchups[0].secondary, "The Game");

        let sess = db.get_session_stats(24).unwrap();
        assert_eq!(sess.total_matches, 2);
        assert_eq!(sess.current_streak_count, 2);
        assert_eq!(sess.current_streak_type, "win");
    }
}
