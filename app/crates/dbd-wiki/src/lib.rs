use chrono::{DateTime, Utc};
use regex::{Captures, Regex};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use tokio::sync::RwLock;

const TRICKY_BASE: &str = "https://dbd.tricky.lol/api";
const BHVR_ASSET_BASE: &str = "https://assets.live.bhvraccount.com";
const CACHE_TTL_MS: i64 = 24 * 60 * 60 * 1000;
const EMBEDDED_PT_BR_JSON: &str = include_str!("../data/pt-br.json");
const EMBEDDED_PT_BR_DESCS_JSON: &str = include_str!("../data/pt-br-descriptions.json");

#[derive(Debug, Clone, Default)]
pub struct PtBrDictionary {
    pub names: HashMap<String, String>,
    pub descriptions: HashMap<String, String>,
    pub by_kind_names: HashMap<String, HashMap<String, String>>,
    pub by_kind_descs: HashMap<String, HashMap<String, String>>,
}

impl PtBrDictionary {
    pub fn load(override_path: Option<&std::path::Path>) -> Self {
        let mut dict = Self::default();
        if let Ok(val) = serde_json::from_str::<Value>(EMBEDDED_PT_BR_JSON) {
            dict.merge_value(&val);
        }
        if let Ok(val) = serde_json::from_str::<Value>(EMBEDDED_PT_BR_DESCS_JSON) {
            dict.merge_descriptions_value(&val);
        }
        if let Some(p) = override_path {
            if let Ok(raw) = fs::read_to_string(p) {
                if let Ok(val) = serde_json::from_str::<Value>(&raw) {
                    dict.merge_value(&val);
                }
            }
        }
        dict
    }

    fn merge_descriptions_value(&mut self, val: &Value) {
        let Some(obj) = val.as_object() else {
            return;
        };
        let categories = [
            ("perks", "perk"),
            ("addons", "addon"),
            ("items", "item"),
            ("offerings", "offering"),
            ("characters", "character"),
            ("powers", "power"),
        ];
        for (plural, singular) in categories {
            if let Some(map_obj) = obj.get(plural).and_then(|v| v.as_object()) {
                for (k, v) in map_obj {
                    let nk = normalize_search_text(k);
                    if nk.is_empty() {
                        continue;
                    }
                    if let Some(s) = v.as_str() {
                        let clean = s.trim();
                        if !clean.is_empty() {
                            self.by_kind_descs
                                .entry(singular.to_string())
                                .or_default()
                                .insert(nk.clone(), clean.to_string());
                            self.descriptions.insert(nk, clean.to_string());
                        }
                    }
                }
            }
        }
    }

    fn merge_value(&mut self, val: &Value) {
        let Some(obj) = val.as_object() else {
            return;
        };
        let categories = [
            ("perks", "perk"),
            ("addons", "addon"),
            ("items", "item"),
            ("offerings", "offering"),
            ("characters", "character"),
            ("powers", "power"),
        ];
        let mut matched_structured = false;
        for (plural, singular) in categories {
            if let Some(map_obj) = obj.get(plural).and_then(|v| v.as_object()) {
                matched_structured = true;
                for (k, v) in map_obj {
                    let nk = normalize_search_text(k);
                    if nk.is_empty() {
                        continue;
                    }
                    if let Some(s) = v.as_str() {
                        let clean = s.trim();
                        if !clean.is_empty() {
                            self.by_kind_names
                                .entry(singular.to_string())
                                .or_default()
                                .insert(nk.clone(), clean.to_string());
                            self.names.insert(nk, clean.to_string());
                        }
                    } else if let Some(entry_obj) = v.as_object() {
                        if let Some(n) = entry_obj.get("name").and_then(|x| x.as_str()) {
                            let clean = n.trim();
                            if !clean.is_empty() {
                                self.by_kind_names
                                    .entry(singular.to_string())
                                    .or_default()
                                    .insert(nk.clone(), clean.to_string());
                                self.names.insert(nk.clone(), clean.to_string());
                            }
                        }
                        if let Some(d) = entry_obj.get("description").and_then(|x| x.as_str()) {
                            let clean = d.trim();
                            if !clean.is_empty() {
                                self.by_kind_descs
                                    .entry(singular.to_string())
                                    .or_default()
                                    .insert(nk.clone(), clean.to_string());
                                self.descriptions.insert(nk, clean.to_string());
                            }
                        }
                    }
                }
            }
        }
        // Fallback: flat key -> string JSON (e.g. raw exported Game.locres dictionary)
        if !matched_structured {
            for (k, v) in obj {
                if let Some(s) = v.as_str() {
                    let nk = normalize_search_text(k);
                    let clean = s.trim();
                    if !nk.is_empty() && !clean.is_empty() {
                        self.names.insert(nk, clean.to_string());
                    }
                }
            }
        }
    }

    pub fn lookup_name(&self, kind: &str, id: &str, name_en: &str) -> Option<String> {
        let k_id = normalize_search_text(id);
        let k_name = normalize_search_text(name_en);
        if let Some(kind_map) = self.by_kind_names.get(kind) {
            if let Some(v) = kind_map.get(&k_id).or_else(|| kind_map.get(&k_name)) {
                return Some(v.clone());
            }
        }
        self.names
            .get(&k_id)
            .or_else(|| self.names.get(&k_name))
            .cloned()
    }

    pub fn lookup_description(&self, kind: &str, id: &str, name_en: &str) -> Option<String> {
        let k_id = normalize_search_text(id);
        let k_name = normalize_search_text(name_en);
        if let Some(kind_map) = self.by_kind_descs.get(kind) {
            if let Some(v) = kind_map.get(&k_id).or_else(|| kind_map.get(&k_name)) {
                return Some(v.clone());
            }
        }
        self.descriptions
            .get(&k_id)
            .or_else(|| self.descriptions.get(&k_name))
            .cloned()
    }
}

pub fn normalize_search_text(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut prev_space = true;
    for ch in input.chars() {
        let c = match ch {
            '\u{00a0}' | '\t' | '\n' | '\r' => ' ',
            'Á' | 'À' | 'Â' | 'Ã' | 'Ä' | 'Å' | 'á' | 'à' | 'â' | 'ã' | 'ä' | 'å' => 'a',
            'É' | 'È' | 'Ê' | 'Ë' | 'é' | 'è' | 'ê' | 'ë' => 'e',
            'Í' | 'Ì' | 'Î' | 'Ï' | 'í' | 'ì' | 'î' | 'ï' => 'i',
            'Ó' | 'Ò' | 'Ô' | 'Õ' | 'Ö' | 'Ō' | 'ó' | 'ò' | 'ô' | 'õ' | 'ö' | 'ō' => 'o',
            'Ú' | 'Ù' | 'Û' | 'Ü' | 'ú' | 'ù' | 'û' | 'ü' => 'u',
            'Ç' | 'ç' => 'c',
            'Ñ' | 'ñ' => 'n',
            other => {
                for lc in other.to_lowercase() {
                    if lc.is_alphanumeric() {
                        out.push(lc);
                        prev_space = false;
                    } else if !prev_space {
                        out.push(' ');
                        prev_space = true;
                    }
                }
                continue;
            }
        };
        if c == ' ' {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(c);
            prev_space = false;
        }
    }
    out.trim().to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct WikiCatalogData {
    #[serde(default)]
    pub perks: HashMap<String, Value>,
    #[serde(default)]
    pub addons: HashMap<String, Value>,
    #[serde(default)]
    pub items: HashMap<String, Value>,
    #[serde(default)]
    pub offerings: HashMap<String, Value>,
    #[serde(default)]
    pub characters: HashMap<String, Value>,
    #[serde(rename = "updatedAt", default)]
    pub updated_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WikiSearchItem {
    pub id: String,
    pub kind: String,
    pub name: String,
    #[serde(default)]
    pub name_pt: Option<String>,
    pub role: Option<String>,
    pub owner: Option<String>,
    #[serde(default)]
    pub owner_pt: Option<String>,
    pub rarity: Option<String>,
    pub description: String,
    pub image: Option<String>,
}

fn keyword_translation(kw: &str) -> &str {
    match kw.to_ascii_lowercase().as_str() {
        "exhausted" => "Exausto (Exhausted)",
        "haste" => "Pressa (Haste)",
        "undetectable" => "Indetectável (Undetectable)",
        "exposed" => "Exposto (Exposed)",
        "broken" => "Quebrado (Broken)",
        "oblivious" => "Alheio (Oblivious)",
        "hindered" => "Entorpecido (Hindered)",
        "endurance" => "Resistência (Endurance)",
        "deepwound" | "deep_wound" => "Ferida Profunda (Deep Wound)",
        "hemorrhage" | "haemorrhage" => "Hemorragia (Hemorrhage)",
        "mangled" => "Dilacerado (Mangled)",
        "blindness" => "Cegueira (Blindness)",
        "incapacitated" => "Incapacitado (Incapacitated)",
        "madness" => "Loucura (Madness)",
        "cursed" => "Amaldiçoado (Cursed)",
        "blessed" => "Abençoado (Blessed)",
        "bloodlust" => "Sede de Sangue (Bloodlust)",
        _ => kw,
    }
}

pub fn format_wiki_description(raw: Option<&str>, tunables: Option<&Value>) -> String {
    let Some(raw_str) = raw else {
        return String::new();
    };
    let mut text = raw_str.to_string();

    let mut tunable_map: HashMap<String, String> = HashMap::new();
    let mut values_list: Vec<String> = Vec::new();
    if let Some(t) = tunables {
        if let Some(obj) = t.as_object() {
            for (k, v) in obj {
                let val_str = format_tunable_val(v);
                let clean_k = k.trim().to_ascii_lowercase();
                tunable_map.insert(clean_k.clone(), val_str.clone());
                tunable_map.insert(clean_k.trim_end_matches('%').to_string(), val_str.clone());
                values_list.push(val_str);
            }
        } else if let Some(arr) = t.as_array() {
            for v in arr {
                values_list.push(format_tunable_val(v));
            }
        }
    }

    static RE_TUNABLE: OnceLock<Regex> = OnceLock::new();
    let re_tunable =
        RE_TUNABLE.get_or_init(|| Regex::new(r"(?i)\{Tunable\.([^}]+)\}").unwrap());
    text = re_tunable
        .replace_all(&text, |caps: &Captures| {
            let inner = &caps[1];
            let raw_key = inner.split('.').last().unwrap_or(inner).trim().to_ascii_lowercase();
            let without_pct = raw_key.trim_end_matches('%');
            let val = tunable_map
                .get(&raw_key)
                .or_else(|| tunable_map.get(without_pct))
                .or_else(|| tunable_map.get(&format!("{without_pct}%")));
            if let Some(v) = val.filter(|s| !s.is_empty()) {
                format!("<strong class=\"wiki-tunable\">{v}</strong>")
            } else {
                "<strong class=\"wiki-tunable\">?</strong>".to_string()
            }
        })
        .into_owned();

    if !values_list.is_empty() {
        static RE_POS: OnceLock<Regex> = OnceLock::new();
        let re_pos = RE_POS.get_or_init(|| Regex::new(r"\{(\d+)\}").unwrap());
        text = re_pos
            .replace_all(&text, |caps: &Captures| {
                if let Ok(idx) = caps[1].parse::<usize>() {
                    if let Some(v) = values_list.get(idx) {
                        return format!("<strong class=\"wiki-tunable\">{v}</strong>");
                    }
                }
                caps[0].to_string()
            })
            .into_owned();
    }

    static RE_KW: OnceLock<Regex> = OnceLock::new();
    let re_kw = RE_KW.get_or_init(|| Regex::new(r"(?i)\{Keyword\.([^}]+)\}").unwrap());
    text = re_kw
        .replace_all(&text, |caps: &Captures| {
            let clean = caps[1].trim();
            let mapped = keyword_translation(clean);
            format!("<strong class=\"wiki-keyword\">{mapped}</strong>")
        })
        .into_owned();

    static RE_INPUT: OnceLock<Regex> = OnceLock::new();
    let re_input = RE_INPUT.get_or_init(|| Regex::new(r"(?i)\{Input\.([^}]+)\}").unwrap());
    text = re_input
        .replace_all(&text, "<strong class=\"wiki-input\">Botão de Habilidade Ativa</strong>")
        .into_owned();

    text
}

fn format_tunable_val(v: &Value) -> String {
    match v {
        Value::Array(arr) => arr
            .iter()
            .map(format_scalar)
            .collect::<Vec<_>>()
            .join("/"),
        _ => format_scalar(v),
    }
}

fn format_scalar(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

pub fn normalize_wiki_data(
    perks: &Value,
    addons: &Value,
    items: &Value,
    offerings: &Value,
    characters: &Value,
) -> WikiCatalogData {
    let mut char_by_index: HashMap<i64, String> = HashMap::new();
    let mut norm_chars: HashMap<String, Value> = HashMap::new();

    if let Some(obj) = characters.as_object() {
        for (key, ch) in obj {
            let Some(ch_obj) = ch.as_object() else {
                continue;
            };
            let name = ch_obj
                .get("name")
                .or_else(|| ch_obj.get("id"))
                .and_then(|v| v.as_str())
                .unwrap_or(key)
                .to_string();
            if let Ok(num_key) = key.parse::<i64>() {
                char_by_index.insert(num_key, name.clone());
            }
            let char_id = ch_obj
                .get("id")
                .and_then(|v| v.as_str())
                .unwrap_or(key)
                .to_string();
            let role = ch_obj.get("role").and_then(|v| v.as_str());
            let role_folder = if role == Some("killer") {
                "killers"
            } else {
                "survivors"
            };
            let entry = serde_json::json!({
                "id": char_id,
                "name": name,
                "role": role,
                "difficulty": ch_obj.get("difficulty").cloned().unwrap_or(Value::Null),
                "bio": ch_obj.get("bio").cloned().unwrap_or(Value::Null),
                "perks": ch_obj.get("perks").cloned().unwrap_or_else(|| Value::Array(vec![])),
                "image": format!("{BHVR_ASSET_BASE}/characters/{role_folder}/{char_id}.png"),
            });
            norm_chars.insert(key.clone(), entry.clone());
            if let Some(id_s) = ch_obj.get("id").and_then(|v| v.as_str()) {
                norm_chars.insert(id_s.to_string(), entry.clone());
            }
            norm_chars.insert(name, entry);
        }
    }

    let mut norm_perks = HashMap::new();
    if let Some(obj) = perks.as_object() {
        for (id, p) in obj {
            let Some(po) = p.as_object() else { continue };
            let owner = po
                .get("character")
                .and_then(|v| v.as_i64())
                .and_then(|idx| char_by_index.get(&idx).cloned());
            let desc = format_wiki_description(
                po.get("description").and_then(|v| v.as_str()),
                po.get("tunables"),
            );
            norm_perks.insert(
                id.clone(),
                serde_json::json!({
                    "id": id,
                    "kind": "perk",
                    "name": po.get("name").and_then(|v| v.as_str()).unwrap_or(id),
                    "role": po.get("role").and_then(|v| v.as_str()).unwrap_or("shared"),
                    "owner": owner,
                    "teachable": po.get("teachable").cloned().unwrap_or(Value::Null),
                    "categories": po.get("categories").cloned().unwrap_or_else(|| Value::Array(vec![])),
                    "description": desc,
                    "tunables": po.get("tunables").cloned().unwrap_or(Value::Null),
                    "image": format!("{BHVR_ASSET_BASE}/perks/{id}.png"),
                }),
            );
        }
    }

    let mut norm_addons = HashMap::new();
    if let Some(obj) = addons.as_object() {
        for (id, a) in obj {
            let Some(ao) = a.as_object() else { continue };
            let desc =
                format_wiki_description(ao.get("description").and_then(|v| v.as_str()), None);
            norm_addons.insert(
                id.clone(),
                serde_json::json!({
                    "id": id,
                    "kind": "addon",
                    "name": ao.get("name").and_then(|v| v.as_str()).unwrap_or(id),
                    "role": ao.get("role").cloned().unwrap_or(Value::Null),
                    "rarity": ao.get("rarity").and_then(|v| v.as_str()).unwrap_or("common"),
                    "item_type": ao.get("item_type").or_else(|| ao.get("type")).cloned().unwrap_or(Value::Null),
                    "parents": ao.get("parents").cloned().unwrap_or_else(|| Value::Array(vec![])),
                    "description": desc,
                    "image": format!("{BHVR_ASSET_BASE}/add-ons/{id}.png"),
                }),
            );
        }
    }

    let mut norm_items = HashMap::new();
    if let Some(obj) = items.as_object() {
        for (id, it) in obj {
            let Some(io) = it.as_object() else { continue };
            let desc =
                format_wiki_description(io.get("description").and_then(|v| v.as_str()), None);
            norm_items.insert(
                id.clone(),
                serde_json::json!({
                    "id": id,
                    "kind": "item",
                    "name": io.get("name").and_then(|v| v.as_str()).unwrap_or(id),
                    "role": io.get("role").and_then(|v| v.as_str()).unwrap_or("survivor"),
                    "rarity": io.get("rarity").and_then(|v| v.as_str()).unwrap_or("common"),
                    "item_type": io.get("item_type").or_else(|| io.get("type")).and_then(|v| v.as_str()).unwrap_or("item"),
                    "description": desc,
                    "image": format!("{BHVR_ASSET_BASE}/items/{id}.png"),
                }),
            );
        }
    }

    let mut norm_offerings = HashMap::new();
    if let Some(obj) = offerings.as_object() {
        for (id, ofr) in obj {
            let Some(oo) = ofr.as_object() else { continue };
            let desc =
                format_wiki_description(oo.get("description").and_then(|v| v.as_str()), None);
            norm_offerings.insert(
                id.clone(),
                serde_json::json!({
                    "id": id,
                    "kind": "offering",
                    "name": oo.get("name").and_then(|v| v.as_str()).unwrap_or(id),
                    "role": oo.get("role").and_then(|v| v.as_str()).unwrap_or("shared"),
                    "rarity": oo.get("rarity").and_then(|v| v.as_str()).unwrap_or("common"),
                    "tags": oo.get("tags").cloned().unwrap_or_else(|| Value::Array(vec![])),
                    "description": desc,
                    "image": format!("{BHVR_ASSET_BASE}/offerings/{id}.png"),
                }),
            );
        }
    }

    WikiCatalogData {
        perks: norm_perks,
        addons: norm_addons,
        items: norm_items,
        offerings: norm_offerings,
        characters: norm_chars,
        updated_at: Some(Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)),
    }
}

pub struct WikiCatalog {
    cache_path: PathBuf,
    data: Arc<RwLock<WikiCatalogData>>,
    pt_br: PtBrDictionary,
    http: reqwest::Client,
}

impl WikiCatalog {
    pub fn new(cache_path: PathBuf) -> Self {
        let mut initial = load_from_disk(&cache_path).unwrap_or_default();
        let override_path = cache_path.parent().map(|p| p.join("pt-br-override.json"));
        let pt_br = PtBrDictionary::load(override_path.as_deref());
        enrich_catalog_with_pt_br(&mut initial, &pt_br);
        let http = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(20))
            .build()
            .unwrap_or_default();
        Self {
            cache_path,
            data: Arc::new(RwLock::new(initial)),
            pt_br,
            http,
        }
    }

    pub fn official_pt_name(&self, kind: &str, id: &str, name_en: &str) -> Option<String> {
        self.pt_br
            .lookup_name(kind, id, name_en)
            .or_else(|| {
                if kind == "power" {
                    self.pt_br.lookup_name("item", id, name_en)
                } else {
                    None
                }
            })
    }

    pub fn official_pt_entry(
        &self,
        kind: &str,
        id: &str,
        name_en: &str,
    ) -> (Option<String>, Option<String>) {
        let n = self.official_pt_name(kind, id, name_en);
        let d = self
            .pt_br
            .lookup_description(kind, id, name_en)
            .or_else(|| {
                if kind == "power" {
                    self.pt_br.lookup_description("item", id, name_en)
                } else {
                    None
                }
            });
        (n, d)
    }

    pub async fn expand_search_terms(&self, query: &str) -> Vec<String> {
        let nq = normalize_search_text(query);
        if nq.is_empty() {
            return Vec::new();
        }
        let guard = self.data.read().await;
        let mut terms: Vec<String> = Vec::new();
        let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
        let buckets: &[(&str, &HashMap<String, Value>)] = &[
            ("perk", &guard.perks),
            ("character", &guard.characters),
            ("item", &guard.items),
            ("addon", &guard.addons),
            ("offering", &guard.offerings),
        ];
        for (kind, map) in buckets {
            for (id, entry) in *map {
                let name = entry
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or(id)
                    .replace('\u{00a0}', " ")
                    .trim()
                    .to_string();
                if let Some(pt_name) = self.pt_br.lookup_name(kind, id, &name) {
                    let n_pt = normalize_search_text(&pt_name);
                    if nq.split_whitespace().all(|t| n_pt.contains(t)) {
                        let key = name.to_ascii_lowercase();
                        if seen.insert(key) {
                            terms.push(name);
                        }
                    }
                }
            }
        }
        terms
    }

    pub async fn get_data(&self) -> WikiCatalogData {
        self.data.read().await.clone()
    }

    pub async fn is_cache_fresh(&self) -> bool {
        let guard = self.data.read().await;
        if guard.perks.is_empty() {
            return false;
        }
        let Some(ts) = guard.updated_at.as_deref() else {
            return false;
        };
        let Ok(dt) = DateTime::parse_from_rfc3339(ts) else {
            return false;
        };
        let age_ms = Utc::now()
            .signed_duration_since(dt.with_timezone(&Utc))
            .num_milliseconds();
        (0..CACHE_TTL_MS).contains(&age_ms)
    }

    pub async fn refresh(&self, force: bool) -> WikiCatalogData {
        if !force && self.is_cache_fresh().await {
            return self.get_data().await;
        }

        let fetch_ep = |ep: &'static str| {
            let client = self.http.clone();
            async move {
                let r = client
                    .get(format!("{TRICKY_BASE}/{ep}"))
                    .header("Accept", "application/json")
                    .header("User-Agent", "DBD-Tracker-Overlay")
                    .send()
                    .await?;
                if !r.status().is_success() {
                    anyhow::bail!("HTTP {} on {ep}", r.status());
                }
                let val: Value = r.json().await?;
                Ok::<Value, anyhow::Error>(val)
            }
        };

        let res = tokio::try_join!(
            fetch_ep("perks"),
            fetch_ep("addons"),
            fetch_ep("items"),
            fetch_ep("offerings"),
            fetch_ep("characters"),
        );

        match res {
            Ok((perks, addons, items, offerings, characters)) => {
                let mut normalized =
                    normalize_wiki_data(&perks, &addons, &items, &offerings, &characters);
                enrich_catalog_with_pt_br(&mut normalized, &self.pt_br);
                let _ = save_to_disk(&self.cache_path, &normalized);
                *self.data.write().await = normalized.clone();
                normalized
            }
            Err(err) => {
                tracing::warn!("Aviso ao atualizar Wiki Catalog: {err}");
                self.get_data().await
            }
        }
    }

    pub async fn translate_description_to_pt(&self, html_desc: &str) -> anyhow::Result<String> {
        let mut tags: Vec<String> = Vec::new();
        static RE_HTML_TAG: OnceLock<Regex> = OnceLock::new();
        let re_tag = RE_HTML_TAG.get_or_init(|| Regex::new(r"<[^>]+>").unwrap());
        let masked_desc = re_tag
            .replace_all(html_desc, |caps: &Captures| {
                let idx = tags.len();
                tags.push(caps[0].to_string());
                format!(" [[{idx}]] ")
            })
            .into_owned();

        let raw_desc_pt = self.translate_segment(&masked_desc).await?;

        static RE_PLACEHOLDER: OnceLock<Regex> = OnceLock::new();
        let re_ph = RE_PLACEHOLDER.get_or_init(|| Regex::new(r"\[\[\s*(\d+)\s*\]\]").unwrap());
        let restored_desc = re_ph
            .replace_all(&raw_desc_pt, |caps: &Captures| {
                if let Ok(idx) = caps[1].parse::<usize>() {
                    if let Some(tag) = tags.get(idx) {
                        return tag.clone();
                    }
                }
                String::new()
            })
            .into_owned();

        Ok(polish_dbd_pt_glossary(restored_desc.trim()))
    }

    pub async fn translate_to_pt(
        &self,
        name: &str,
        html_desc: &str,
    ) -> anyhow::Result<(String, String)> {
        let polished_desc = self.translate_description_to_pt(html_desc).await?;
        let polished_name = match self.translate_segment(name).await {
            Ok(n) => polish_dbd_pt_glossary(n.trim()),
            Err(_) => name.trim().to_string(),
        };
        Ok((polished_name, polished_desc))
    }

    async fn translate_segment(&self, text: &str) -> anyhow::Result<String> {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Ok(String::new());
        }
        // Primary: Google Translate gtx endpoint
        if let Ok(out) = self.translate_via_google(trimmed).await {
            return Ok(out);
        }
        // Fallback: MyMemory API if Google rate-limits or fails
        self.translate_via_mymemory(trimmed).await
    }

    async fn translate_via_google(&self, trimmed: &str) -> anyhow::Result<String> {
        let resp = self
            .http
            .get("https://translate.googleapis.com/translate_a/single")
            .query(&[
                ("client", "gtx"),
                ("sl", "en"),
                ("tl", "pt"),
                ("dt", "t"),
                ("q", trimmed),
            ])
            .header("User-Agent", "DBD-Tracker-Overlay")
            .timeout(std::time::Duration::from_secs(6))
            .send()
            .await?;

        if !resp.status().is_success() {
            anyhow::bail!("Google Translate HTTP {}", resp.status());
        }

        let val: Value = resp.json().await?;
        let mut out = String::new();
        if let Some(sentences) = val.get(0).and_then(|v| v.as_array()) {
            for s in sentences {
                if let Some(part) = s.get(0).and_then(|v| v.as_str()) {
                    out.push_str(part);
                }
            }
        }
        if out.trim().is_empty() {
            anyhow::bail!("Google Translate retornou vazio");
        }
        Ok(out)
    }

    async fn translate_via_mymemory(&self, trimmed: &str) -> anyhow::Result<String> {
        let resp = self
            .http
            .get("https://api.mymemory.translated.net/get")
            .query(&[("q", trimmed), ("langpair", "en|pt-BR")])
            .header("User-Agent", "DBD-Tracker-Overlay")
            .timeout(std::time::Duration::from_secs(6))
            .send()
            .await?;

        if !resp.status().is_success() {
            anyhow::bail!("MyMemory HTTP {}", resp.status());
        }

        let val: Value = resp.json().await?;
        let out = val
            .get("responseData")
            .and_then(|v| v.get("translatedText"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if out.is_empty() {
            anyhow::bail!("MyMemory retornou vazio");
        }
        Ok(out)
    }

    pub async fn search(
        &self,
        query: &str,
        kind_filter: Option<&str>,
        role_filter: Option<&str>,
        limit: usize,
    ) -> Vec<WikiSearchItem> {
        let guard = self.data.read().await;
        let q = normalize_search_text(query);
        let mut results = Vec::new();
        let mut seen_chars: std::collections::HashSet<String> = std::collections::HashSet::new();

        let is_power_entry = |entry: &Value| -> bool {
            let role_k = entry
                .get("role")
                .and_then(|v| v.as_str())
                .map(|r| r.eq_ignore_ascii_case("killer"))
                .unwrap_or(false);
            let type_p = entry
                .get("item_type")
                .or_else(|| entry.get("type"))
                .and_then(|v| v.as_str())
                .map(|t| t.eq_ignore_ascii_case("power"))
                .unwrap_or(false);
            role_k || type_p
        };

        let buckets: &[(&str, &HashMap<String, Value>)] = match kind_filter {
            Some("perk") => &[("perk", &guard.perks)],
            Some("addon") => &[("addon", &guard.addons)],
            Some("item") => &[("item", &guard.items)],
            Some("power") => &[("power", &guard.items)],
            Some("offering") => &[("offering", &guard.offerings)],
            Some("character") => &[("character", &guard.characters)],
            _ => &[
                ("perk", &guard.perks),
                ("addon", &guard.addons),
                ("item", &guard.items),
                ("offering", &guard.offerings),
                ("character", &guard.characters),
            ],
        };

        for (kind, map) in buckets {
            for (id, entry) in *map {
                if *kind == "power" && !is_power_entry(entry) {
                    continue;
                }
                if *kind == "item" && kind_filter == Some("item") && is_power_entry(entry) {
                    continue;
                }
                let name = entry
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or(id)
                    .replace('\u{00a0}', " ")
                    .trim()
                    .to_string();
                if *kind == "character" {
                    let dedup_key = name.trim().to_ascii_lowercase();
                    if dedup_key.is_empty() || !seen_chars.insert(dedup_key) {
                        continue;
                    }
                }
                let name_pt = self.pt_br.lookup_name(kind, id, &name);
                let role = entry
                    .get("role")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string());
                if let Some(rf) = role_filter.filter(|r| *r != "all") {
                    if role.as_deref() != Some(rf) {
                        continue;
                    }
                }
                let mut owner = entry
                    .get("owner")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string());
                if owner.is_none() && *kind == "power" {
                    owner = resolve_killer_by_power_id(id, &guard.characters);
                }
                if owner.is_none() && *kind == "addon" {
                    if let Some(parents) = entry.get("parents").and_then(|v| v.as_array()) {
                        for p in parents {
                            if let Some(pid) = p.as_str() {
                                if let Some(kname) = resolve_killer_by_power_id(pid, &guard.characters) {
                                    owner = Some(kname);
                                    break;
                                }
                            }
                        }
                    }
                }
                let owner_pt = owner
                    .as_deref()
                    .and_then(|o| self.pt_br.lookup_name("character", o, o));
                let desc = entry
                    .get("description")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();

                if !q.is_empty() {
                    let hay = normalize_search_text(&format!(
                        "{} {} {} {} {} {}",
                        name,
                        name_pt.as_deref().unwrap_or(""),
                        id,
                        owner.as_deref().unwrap_or(""),
                        owner_pt.as_deref().unwrap_or(""),
                        desc
                    ));
                    if !q.split_whitespace().all(|term| hay.contains(term)) {
                        continue;
                    }
                }

                results.push(WikiSearchItem {
                    id: id.clone(),
                    kind: (*kind).to_string(),
                    name,
                    name_pt,
                    role,
                    owner,
                    owner_pt,
                    rarity: entry
                        .get("rarity")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string()),
                    description: desc,
                    image: entry
                        .get("image")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string()),
                });
            }
        }

        results.sort_by(|a, b| a.name.cmp(&b.name));
        results.truncate(limit.clamp(1, 2000));
        results
    }
}

fn resolve_killer_by_power_id(power_id: &str, characters: &HashMap<String, Value>) -> Option<String> {
    let static_name = match power_id {
        "Item_Slasher_Beartrap" => Some("The Trapper"),
        "Item_Slasher_CloakBell" => Some("The Wraith"),
        "Item_Slasher_Chainsaw" => Some("The Hillbilly"),
        "Item_Slasher_Blinker" => Some("The Nurse"),
        "Item_Slasher_Stalker" => Some("The Shape"),
        "Item_Slasher_PhantomTrap" => Some("The Hag"),
        "Item_Slasher_Killer07Item" => Some("The Doctor"),
        "Item_Slasher_Hatchet" => Some("The Huntress"),
        "Item_Slasher_LFChainsaw" => Some("The Cannibal"),
        "Item_Slasher_DreamInducer" => Some("The Nightmare"),
        "Item_Slasher_ReverseBearTrap" => Some("The Pig"),
        "Item_Slasher_GasBomb" => Some("The Clown"),
        "Item_Slasher_PhaseWalker" => Some("The Spirit"),
        "Item_Slasher_Frenzy" => Some("The Legion"),
        "Item_Slasher_PlaguePower" => Some("The Plague"),
        "Item_Slasher_GhostPower" => Some("The Ghost Face"),
        "Item_Slasher_QatarKillerPower" => Some("The Demogorgon"),
        "Item_Slasher_Kanobo" => Some("The Oni"),
        "Item_Slasher_HarpoonRifle" => Some("The Deathslinger"),
        "Item_Slasher_TormentMode" => Some("The Executioner"),
        "Item_Slasher_K21Power" => Some("The Blight"),
        "Item_Slasher_K22Power" => Some("The Twins"),
        "Item_Slasher_ThrowingKnives" => Some("The Trickster"),
        "Item_Slasher_K24Power" => Some("The Nemesis"),
        "Item_Slasher_K25Power" => Some("The Cenobite"),
        "Item_Slasher_K26Power" => Some("The Artist"),
        "Item_Slasher_K27Power" => Some("The Onryō"),
        "Item_Slasher_K28Power" => Some("The Dredge"),
        "Item_Slasher_K29Power" => Some("The Mastermind"),
        "Item_Slasher_K30Power" => Some("The Knight"),
        "Item_Slasher_K31Power" => Some("The Skull Merchant"),
        "Item_Slasher_K32Power" => Some("The Singularity"),
        "Item_Slasher_K33Power" => Some("The Xenomorph"),
        "Item_Slasher_K34Power" => Some("The Good Guy"),
        "Item_Slasher_K35Power" => Some("The Unknown"),
        "Item_Slasher_K36Power" => Some("The Lich"),
        "Item_Slasher_K37Power" => Some("The Dark Lord"),
        "Item_Slasher_K38Power" => Some("The Houndmaster"),
        "Item_Slasher_K39Power" => Some("The Ghoul"),
        "Item_Slasher_K40Power" => Some("The Animatronic"),
        "Item_Slasher_K41Power" => Some("The Krasue"),
        "Item_Slasher_K42Power" => Some("The First"),
        "Item_K43Power" | "Item_Slasher_K43Power" => Some("The Slasher"),
        "Item_K44Power" | "Item_Slasher_K44Power" => Some("The Judgment"),
        "Item_K45Power" | "Item_Slasher_K45Power" => Some("The Terrifier"),
        _ => None,
    };
    if let Some(name) = static_name {
        return Some(name.to_string());
    }
    // Fallback for future killers (K46+): match Item_K<N>Power / Item_Slasher_K<N>Power
    static RE_KPOWER: OnceLock<Regex> = OnceLock::new();
    let re = RE_KPOWER.get_or_init(|| Regex::new(r"Item_(?:Slasher_)?(K\d+)Power").unwrap());
    if let Some(caps) = re.captures(power_id) {
        let kid = &caps[1];
        if let Some(ch) = characters.get(kid) {
            if let Some(n) = ch.get("name").and_then(|v| v.as_str()) {
                return Some(n.to_string());
            }
        }
    }
    None
}

fn enrich_catalog_with_pt_br(data: &mut WikiCatalogData, pt_br: &PtBrDictionary) {
    let buckets: [(&str, &mut HashMap<String, Value>); 5] = [
        ("perk", &mut data.perks),
        ("addon", &mut data.addons),
        ("item", &mut data.items),
        ("offering", &mut data.offerings),
        ("character", &mut data.characters),
    ];
    for (kind, map) in buckets {
        for (id, entry) in map.iter_mut() {
            if let Some(obj) = entry.as_object_mut() {
                let entry_id = obj
                    .get("id")
                    .and_then(|v| v.as_str())
                    .unwrap_or(id)
                    .to_string();
                let name_en = obj
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or(id)
                    .replace('\u{00a0}', " ")
                    .trim()
                    .to_string();
                if let Some(pt_name) = pt_br.lookup_name(kind, &entry_id, &name_en) {
                    obj.insert("name_pt".to_string(), Value::String(pt_name));
                }
                if let Some(pt_desc) = pt_br
                    .lookup_description(kind, &entry_id, &name_en)
                    .or_else(|| pt_br.lookup_description(kind, id, &name_en))
                {
                    obj.insert("description_pt".to_string(), Value::String(pt_desc));
                }
            }
        }
    }
}

fn load_from_disk(path: &PathBuf) -> Option<WikiCatalogData> {
    let raw = fs::read_to_string(path).ok()?;
    let mut parsed: WikiCatalogData = serde_json::from_str(&raw).ok()?;
    if parsed.perks.is_empty() {
        return None;
    }
    for (c_id, ch) in &mut parsed.characters {
        if let Some(obj) = ch.as_object_mut() {
            if !obj.contains_key("image") {
                let role_folder = if obj.get("role").and_then(|v| v.as_str()) == Some("killer") {
                    "killers"
                } else {
                    "survivors"
                };
                obj.insert(
                    "image".to_string(),
                    Value::String(format!("{BHVR_ASSET_BASE}/characters/{role_folder}/{c_id}.png")),
                );
            }
        }
    }
    Some(parsed)
}

fn save_to_disk(path: &PathBuf, data: &WikiCatalogData) -> anyhow::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, serde_json::to_string(data)?)?;
    fs::rename(&tmp, path)?;
    Ok(())
}

fn polish_dbd_pt_glossary(input: &str) -> String {
    let mut s = input.to_string();
    const REPLACEMENTS: &[(&str, &str)] = &[
        ("Verificação de Habilidade", "Teste de Perícia"),
        ("verificação de habilidade", "Teste de Perícia"),
        ("Verificações de Habilidade", "Testes de Perícia"),
        ("verificações de habilidade", "Testes de Perícia"),
        ("Teste de Habilidade", "Teste de Perícia"),
        ("teste de habilidade", "Teste de Perícia"),
        ("Estado Moribundo", "Estado Morrendo"),
        ("estado moribundo", "Estado Morrendo"),
        ("Estado de Morte", "Estado Morrendo"),
        ("estado de morte", "Estado Morrendo"),
        ("Ferimento Profundo", "Ferida Profunda"),
        ("ferimento profundo", "Ferida Profunda"),
        ("Gancho de Flagelo", "Gancho do Tormento"),
        ("Gancho do Flagelo", "Gancho do Tormento"),
        ("Totem Hex", "Totem Enfeitiçado"),
        ("Totem de Bênção", "Totem de Bênção"),
        ("Raio de terror", "Raio de Terror"),
        ("Sede de sangue", "Sede de Sangue"),
        ("Marcas de arranhões", "Marcas de Arranhões"),
        ("Poças de sangue", "Poças de Sangue"),
        ("Portão de saída", "Portão de Saída"),
        ("Portões de saída", "Portões de Saída"),
        ("efeito de status", "Efeito de Status"),
        ("Efeito de status", "Efeito de Status"),
        ("complemento", "Add-on"),
        ("Complemento", "Add-on"),
    ];
    for (from, to) in REPLACEMENTS {
        if s.contains(from) {
            s = s.replace(from, to);
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn formats_tunables_and_keywords() {
        let desc = "When {Keyword.Exhausted}, gain {Tunable.Speed%} speed and {0}s.";
        let tunables = json!({ "Speed%": ["50%", "60%"] });
        let formatted = format_wiki_description(Some(desc), Some(&tunables));
        assert!(formatted.contains("Exausto (Exhausted)"));
        assert!(formatted.contains("50%/60%"));
    }

    #[test]
    fn searches_and_resolves_official_pt_br_names_without_accents() {
        let tmp = tempfile::tempdir().unwrap();
        let cache = tmp.path().join("wiki.json");
        let data = normalize_wiki_data(
            &json!({
                "DeadHard": { "name": "Dead Hard", "role": "survivor", "description": "Dash." },
                "OpenHanded": { "name": "Open-Handed", "role": "survivor", "description": "Aura." }
            }),
            &json!({}),
            &json!({}),
            &json!({}),
            &json!({
                "0": { "id": "Huntress", "name": "The Huntress", "role": "killer" }
            }),
        );
        save_to_disk(&cache, &data).unwrap();
        let catalog = WikiCatalog::new(cache);

        let res = tokio::runtime::Runtime::new()
            .unwrap()
            .block_on(catalog.search("mao aberta", Some("perk"), None, 10));
        assert_eq!(res.len(), 1);
        assert_eq!(res[0].name, "Open-Handed");
        assert_eq!(res[0].name_pt.as_deref(), Some("Mão Aberta"));

        let res_killer = tokio::runtime::Runtime::new()
            .unwrap()
            .block_on(catalog.search("cacadora", Some("character"), None, 10));
        assert_eq!(res_killer.len(), 1);
        assert_eq!(res_killer[0].name, "The Huntress");
        assert_eq!(res_killer[0].name_pt.as_deref(), Some("A Caçadora"));

        let expanded = tokio::runtime::Runtime::new()
            .unwrap()
            .block_on(catalog.expand_search_terms("duro na queda"));
        assert!(expanded.contains(&"Dead Hard".to_string()));
    }
}
