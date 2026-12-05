use chrono::{DateTime, TimeZone, Utc};
use dbd_core::db::infer_game_type;
use dbd_core::models::{KillerInfo, Loadout, MatchInput, Participant};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

pub fn extract_auth_token(auth_store: &Value) -> Option<String> {
    let state = auth_store.get("state").unwrap_or(auth_store);
    let auth_token = state.get("authToken")?;
    let token = auth_token.get("token")?.as_str()?.trim();
    if token.is_empty() {
        return None;
    }

    if auth_token
        .get("expired")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
    {
        return None;
    }

    if let Some(exp) = auth_token.get("expirationDate").and_then(|v| v.as_i64()) {
        // Handle both ms and seconds timestamps defensively
        let exp_ms = if exp < 10_000_000_000 { exp * 1000 } else { exp };
        let now_ms = Utc::now().timestamp_millis();
        if now_ms >= exp_ms - 30_000 {
            return None;
        }
    }

    Some(token.to_string())
}

pub fn text_from_value(value: Option<&Value>) -> Option<String> {
    let v = value?;
    match v {
        Value::String(s) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        }
        Value::Object(obj) => {
            for key in ["name", "label", "title", "displayName", "id"] {
                if let Some(t) = text_from_value(obj.get(key)) {
                    return Some(t);
                }
            }
            None
        }
        _ => None,
    }
}

pub fn number_from_value(value: Option<&Value>) -> Option<f64> {
    let v = value?;
    match v {
        Value::Number(n) => n.as_f64().filter(|f| f.is_finite()),
        Value::String(s) => {
            let cleaned: String = s
                .chars()
                .filter(|c| c.is_ascii_digit() || *c == '.' || *c == '-')
                .collect();
            if cleaned.is_empty() {
                None
            } else {
                cleaned.parse::<f64>().ok().filter(|f| f.is_finite())
            }
        }
        _ => None,
    }
}

pub fn names_from_value(value: Option<&Value>) -> Vec<String> {
    let Some(Value::Array(arr)) = value else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| text_from_value(Some(item)))
        .collect()
}

pub fn parse_role(value: Option<&Value>) -> Option<String> {
    let raw = text_from_value(value)?;
    let lower = raw.to_ascii_lowercase();
    if lower.contains("ve_slasher") || lower.contains("killer") || lower.contains("assass") {
        Some("killer".to_string())
    } else if lower.contains("ve_camper")
        || lower.contains("survivor")
        || lower.contains("sobreviv")
    {
        Some("survivor".to_string())
    } else {
        None
    }
}

pub fn parse_iso_date(value: Option<&Value>) -> Option<String> {
    let v = value?;
    match v {
        Value::Number(n) => {
            let num = n.as_f64()?;
            let ms = if num < 10_000_000_000.0 {
                (num * 1000.0).round() as i64
            } else {
                num.round() as i64
            };
            Utc.timestamp_millis_opt(ms)
                .single()
                .map(|dt| dt.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
        }
        Value::String(s) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                return None;
            }
            if let Ok(dt) = DateTime::parse_from_rfc3339(trimmed) {
                return Some(
                    dt.with_timezone(&Utc)
                        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                );
            }
            if let Ok(num) = trimmed.parse::<f64>() {
                let ms = if num < 10_000_000_000.0 {
                    (num * 1000.0).round() as i64
                } else {
                    num.round() as i64
                };
                return Utc
                    .timestamp_millis_opt(ms)
                    .single()
                    .map(|dt| dt.to_rfc3339_opts(chrono::SecondsFormat::Millis, true));
            }
            None
        }
        _ => None,
    }
}

pub fn format_status(value: Option<&Value>) -> Option<String> {
    let raw = text_from_value(value)?;
    let lower = raw.to_ascii_lowercase();
    if lower.contains("ve_escaped") {
        Some("ESCAPED".to_string())
    } else if lower.contains("ve_sacrificed") {
        Some("SACRIFICED".to_string())
    } else if lower.contains("ve_killed") {
        Some("DEAD".to_string())
    } else if lower.contains("ve_surrenderloss") {
        Some("DEFEAT".to_string())
    } else if lower.contains("ve_manuallyleftmatch") || lower.contains("ve_disconnected") {
        Some("DISCONNECTED".to_string())
    } else {
        Some(raw)
    }
}

fn official_loadout(player: &Value) -> Loadout {
    let cl = player.get("characterLoadout");
    Loadout {
        perks: names_from_value(cl.and_then(|c| c.get("perks"))),
        item: text_from_value(cl.and_then(|c| c.get("power"))),
        addons: names_from_value(cl.and_then(|c| c.get("addOns"))),
        offering: text_from_value(cl.and_then(|c| c.get("offering"))),
    }
}

fn official_participant(player: &Value) -> Participant {
    let lo = official_loadout(player);
    Participant {
        character: text_from_value(player.get("characterName")),
        role: parse_role(player.get("playerRole")).unwrap_or_else(|| "survivor".to_string()),
        result: format_status(player.get("playerStatus")),
        score: number_from_value(player.get("bloodpointsEarned")).map(|n| n.round() as i64),
        perks: lo.perks,
        item: lo.item,
        addons: lo.addons,
        offering: lo.offering,
        character_image: None,
    }
}

pub fn normalize_official_match(source: &Value) -> Option<MatchInput> {
    let match_stat = source.get("matchStat")?;
    let player = source.get("playerStat")?;
    let opponent_arr = source.get("opponentStat")?.as_array()?;

    let player_role = parse_role(player.get("playerRole"))?;
    let played_at = parse_iso_date(match_stat.get("matchStartTime"))?;
    let start_raw = match_stat
        .get("matchStartTime")
        .and_then(|v| {
            v.as_i64()
                .map(|n| n.to_string())
                .or_else(|| v.as_str().map(|s| s.to_string()))
        })
        .unwrap_or_else(|| played_at.clone());

    let opponents: Vec<Participant> = opponent_arr.iter().map(official_participant).collect();

    let killer_val: Option<&Value> = if player_role == "survivor" {
        opponent_arr
            .iter()
            .find(|item| parse_role(item.get("playerRole")).as_deref() == Some("killer"))
    } else {
        Some(player)
    };

    let mut survivors: Vec<&Value> = if player_role == "killer" {
        opponent_arr.iter().collect()
    } else {
        let mut v = vec![player];
        v.extend(
            opponent_arr
                .iter()
                .filter(|item| parse_role(item.get("playerRole")).as_deref() == Some("survivor")),
        );
        v
    };

    let kills = survivors
        .drain(..)
        .filter(|item| {
            let st = format_status(item.get("playerStatus"))
                .unwrap_or_default()
                .to_ascii_uppercase();
            st.contains("SACRIFICED")
                || st.contains("KILLED")
                || st.contains("MORI")
                || st.contains("DEAD")
                || st.contains("DEFEAT")
        })
        .count() as i64;

    let killer_info = killer_val.map(|k| {
        let cl = k.get("characterLoadout");
        KillerInfo {
            killer: text_from_value(k.get("characterName")),
            kills_count: Some(kills),
            perks: names_from_value(cl.and_then(|c| c.get("perks"))),
            addons: names_from_value(cl.and_then(|c| c.get("addOns"))),
            offering: text_from_value(cl.and_then(|c| c.get("offering"))),
        }
    });

    let game_type = infer_game_type(None, Some(source), Some(kills), &opponents);

    Some(MatchInput {
        id: None,
        source_id: Some(format!("official-{start_raw}")),
        played_at,
        role: player_role.clone(),
        character: text_from_value(player.get("characterName")),
        map: text_from_value(match_stat.get("map"))
            .or_else(|| text_from_value(match_stat.get("mapName"))),
        map_realm: None,
        duration_sec: Some(
            number_from_value(match_stat.get("matchDuration"))
                .unwrap_or(0.0)
                .round() as i64,
        ),
        result: if player_role == "killer" {
            Some(format!("{kills}K"))
        } else {
            format_status(player.get("playerStatus"))
        },
        score: number_from_value(player.get("bloodpointsEarned")).map(|n| n.round() as i64),
        game_type: Some(game_type),
        loadout: Some(official_loadout(player)),
        killer_info,
        participants: opponents,
        raw: Some(source.clone()),
    })
}

fn pick_alias<'a>(obj: &'a serde_json::Map<String, Value>, keys: &[&str]) -> Option<&'a Value> {
    keys.iter()
        .filter_map(|k| obj.get(*k))
        .find(|v| !v.is_null())
}

fn generic_loadout(obj: &serde_json::Map<String, Value>) -> Loadout {
    Loadout {
        perks: names_from_value(pick_alias(obj, &["perks", "perkNames", "perk_names"])),
        item: text_from_value(pick_alias(obj, &["item", "itemName"])),
        addons: names_from_value(pick_alias(obj, &["addons", "addOns", "add_ons"])),
        offering: text_from_value(pick_alias(obj, &["offering", "offeringName"])),
    }
}

pub fn normalize_match(value: &Value) -> Option<MatchInput> {
    let obj = value.as_object()?;
    if let Some(official) = normalize_official_match(value) {
        return Some(official);
    }

    let played_at = parse_iso_date(pick_alias(
        obj,
        &["playedAt", "played_at", "date", "createdAt", "timestamp", "startTime"],
    ))?;
    let player_role = parse_role(pick_alias(obj, &["role", "playerRole", "player_role"]))?;

    let killer_val = pick_alias(obj, &["killer", "killerName", "killer_name"]);
    let killer_obj = killer_val.and_then(|v| v.as_object());
    let killer_name = text_from_value(killer_val).or_else(|| {
        killer_obj.and_then(|ko| {
            text_from_value(pick_alias(
                ko,
                &["character", "characterName", "character_name", "playerCharacter"],
            ))
        })
    });

    let participants = pick_alias(obj, &["participants", "players", "survivors"])
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|item| item.as_object())
                .map(|p| {
                    let lo = generic_loadout(p);
                    Participant {
                        character: text_from_value(pick_alias(
                            p,
                            &["character", "characterName", "character_name", "playerCharacter"],
                        )),
                        role: parse_role(pick_alias(p, &["role", "playerRole", "player_role"]))
                            .unwrap_or_else(|| "survivor".to_string()),
                        result: text_from_value(pick_alias(p, &["result", "outcome", "status"])),
                        score: number_from_value(pick_alias(
                            p,
                            &["score", "bloodpoints", "points"],
                        ))
                        .map(|n| n.round() as i64),
                        perks: lo.perks,
                        item: lo.item,
                        addons: lo.addons,
                        offering: lo.offering,
                        character_image: None,
                    }
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    let kills_count = number_from_value(pick_alias(
        killer_obj.unwrap_or(obj),
        &["kills", "killsCount", "kills_count"],
    ))
    .map(|n| n.round() as i64);

    let killer_info = if killer_name.is_some() || killer_obj.is_some() {
        let lo = killer_obj.map(generic_loadout).unwrap_or_default();
        Some(KillerInfo {
            killer: killer_name,
            kills_count,
            perks: lo.perks,
            addons: lo.addons,
            offering: lo.offering,
        })
    } else {
        None
    };

    let game_type = infer_game_type(None, Some(value), kills_count, &participants);

    Some(MatchInput {
        id: None,
        source_id: text_from_value(pick_alias(
            obj,
            &["id", "matchId", "match_id", "trialId", "trial_id"],
        )),
        played_at,
        role: player_role,
        character: text_from_value(pick_alias(
            obj,
            &["character", "characterName", "character_name", "playerCharacter"],
        )),
        map: text_from_value(pick_alias(obj, &["map", "mapName", "map_name"])),
        map_realm: text_from_value(pick_alias(obj, &["realm", "mapRealm", "map_realm"])),
        duration_sec: number_from_value(pick_alias(
            obj,
            &["durationSec", "duration_sec", "duration", "matchDuration"],
        ))
        .map(|n| n.round() as i64),
        result: text_from_value(pick_alias(obj, &["result", "outcome", "status"])),
        score: number_from_value(pick_alias(obj, &["score", "bloodpoints", "points"]))
            .map(|n| n.round() as i64),
        game_type: Some(game_type),
        loadout: Some(generic_loadout(obj)),
        killer_info,
        participants,
        raw: Some(value.clone()),
    })
}

fn completeness_score(m: &MatchInput) -> i32 {
    let mut s = 0;
    if m.map.as_deref().map(|x| !x.is_empty() && x != "?").unwrap_or(false) {
        s += 1;
    }
    if m.duration_sec.unwrap_or(0) > 0 {
        s += 1;
    }
    if m.score.unwrap_or(0) > 0 {
        s += 1;
    }
    if m.killer_info.is_some() {
        s += 1;
    }
    if m.participants.len() > 1 {
        s += 2;
    }
    s
}

pub fn find_matches(payload: &Value) -> Vec<MatchInput> {
    let mut found = Vec::new();
    let mut visited: HashSet<usize> = HashSet::new();

    fn walk(value: &Value, depth: usize, visited: &mut HashSet<usize>, out: &mut Vec<MatchInput>) {
        if depth > 8 {
            return;
        }
        let ptr = value as *const Value as usize;
        if !visited.insert(ptr) {
            return;
        }
        if let Some(m) = normalize_match(value) {
            out.push(m);
            return;
        }
        match value {
            Value::Array(arr) => {
                for item in arr {
                    walk(item, depth + 1, visited, out);
                }
            }
            Value::Object(obj) => {
                for item in obj.values() {
                    walk(item, depth + 1, visited, out);
                }
            }
            _ => {}
        }
    }

    walk(payload, 0, &mut visited, &mut found);

    let mut dedup: HashMap<String, MatchInput> = HashMap::new();
    for m in found {
        if m.played_at.is_empty() || m.role.is_empty() {
            continue;
        }
        let key = m
            .source_id
            .clone()
            .unwrap_or_else(|| format!("{}|{}", m.played_at, m.role));
        match dedup.get(&key) {
            Some(existing) if completeness_score(m_ref(&m)) < completeness_score(existing) => {}
            _ => {
                dedup.insert(key, m);
            }
        }
    }
    dedup.into_values().collect()
}

fn m_ref(m: &MatchInput) -> &MatchInput {
    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn normalizes_official_2v8_match() {
        let payload = json!({
            "matches": [
                {
                    "matchStat": {
                        "matchStartTime": 1796400000,
                        "matchDuration": 640.4,
                        "mapName": "Rotten Fields",
                        "gameType": { "id": "2v8" }
                    },
                    "playerStat": {
                        "playerRole": "VE_Slasher",
                        "characterName": "The Trapper",
                        "playerStatus": "VE_None",
                        "bloodpointsEarned": 48500,
                        "characterLoadout": {
                            "perks": [],
                            "addOns": [],
                            "offering": null
                        }
                    },
                    "opponentStat": [
                        { "playerRole": "VE_Camper", "characterName": "Dwight", "playerStatus": "VE_Sacrificed", "bloodpointsEarned": 12000 },
                        { "playerRole": "VE_Camper", "characterName": "Meg", "playerStatus": "VE_Sacrificed", "bloodpointsEarned": 14000 },
                        { "playerRole": "VE_Camper", "characterName": "Claudette", "playerStatus": "VE_Killed", "bloodpointsEarned": 15000 },
                        { "playerRole": "VE_Camper", "characterName": "Jake", "playerStatus": "VE_Sacrificed", "bloodpointsEarned": 16000 },
                        { "playerRole": "VE_Camper", "characterName": "Nea", "playerStatus": "VE_Sacrificed", "bloodpointsEarned": 11000 },
                        { "playerRole": "VE_Camper", "characterName": "Ace", "playerStatus": "VE_Sacrificed", "bloodpointsEarned": 18000 },
                        { "playerRole": "VE_Camper", "characterName": "Feng", "playerStatus": "VE_Escaped", "bloodpointsEarned": 22000 },
                        { "playerRole": "VE_Camper", "characterName": "Kate", "playerStatus": "VE_Escaped", "bloodpointsEarned": 21000 }
                    ]
                }
            ]
        });

        let matches = find_matches(&payload);
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].role, "killer");
        assert_eq!(matches[0].result.as_deref(), Some("6K"));
        assert_eq!(matches[0].game_type.as_deref(), Some("2v8"));
        assert_eq!(matches[0].duration_sec, Some(640));
    }
}
