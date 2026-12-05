use crate::normalize::{extract_auth_token, find_matches};
use chrono::Utc;
use dbd_core::models::{MatchInput, OfficialSectionsInput, SnapshotInput};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::Duration;

const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CollectorStatus {
    pub message: String,
    pub logged_in: bool,
    pub collecting: bool,
    pub last_run: Option<String>,
    pub user_email: Option<String>,
}

impl Default for CollectorStatus {
    fn default() -> Self {
        Self {
            message: "Iniciando coletor...".to_string(),
            logged_in: false,
            collecting: false,
            last_run: None,
            user_email: None,
        }
    }
}

#[derive(Debug)]
pub struct CollectOutcome {
    pub unauthorized: bool,
    pub user_email: Option<String>,
    pub matches: Vec<MatchInput>,
    pub official_sections: Vec<OfficialSectionsInput>,
    pub snapshots: Vec<SnapshotInput>,
    pub error_message: Option<String>,
}

pub struct BhvrApiClient {
    http: reqwest::Client,
}

impl BhvrApiClient {
    pub fn new() -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(15))
            .build()
            .unwrap_or_default();
        Self { http }
    }

    pub async fn fetch_profile_email(&self, token: &str) -> Result<Option<String>, reqwest::StatusCode> {
        let resp = self
            .http
            .get("https://account-backend.bhvr.com/players/me")
            .header("Authorization", format!("Bearer {token}"))
            .header("Accept", "application/json")
            .header("User-Agent", USER_AGENT)
            .send()
            .await
            .map_err(|_| reqwest::StatusCode::SERVICE_UNAVAILABLE)?;

        if resp.status() == reqwest::StatusCode::UNAUTHORIZED {
            return Err(reqwest::StatusCode::UNAUTHORIZED);
        }
        if !resp.status().is_success() {
            return Ok(None);
        }
        let body: Value = resp.json().await.unwrap_or(Value::Null);
        Ok(body
            .get("email")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty()))
    }

    pub async fn collect_once(
        &self,
        auth_store: &Value,
        provider: &str,
        needs_full_sync: bool,
        known_email: Option<&str>,
    ) -> CollectOutcome {
        let mut outcome = CollectOutcome {
            unauthorized: false,
            user_email: None,
            matches: Vec::new(),
            official_sections: Vec::new(),
            snapshots: Vec::new(),
            error_message: None,
        };

        let Some(token) = extract_auth_token(auth_store) else {
            outcome.unauthorized = true;
            outcome.error_message = Some("Sessão expirada ou desconectada. Abra o login uma vez.".to_string());
            return outcome;
        };

        if known_email.is_none() || needs_full_sync {
            match self.fetch_profile_email(&token).await {
                Ok(email) => outcome.user_email = email,
                Err(status) if status == reqwest::StatusCode::UNAUTHORIZED => {
                    outcome.unauthorized = true;
                    outcome.error_message = Some("Sessão expirada. Abra o login uma vez.".to_string());
                    return outcome;
                }
                Err(_) => {}
            }
        }

        let history_limit = if needs_full_sync { 100 } else { 15 };
        let history_url = format!(
            "https://account-backend.bhvr.com/player-stats/match-history/games/dbd/providers/{provider}?lang=en&limit={history_limit}"
        );

        match self.get_json(&history_url, &token).await {
            Ok(Some(payload)) => {
                outcome.matches = find_matches(&payload);
                outcome.snapshots.push(SnapshotInput {
                    source_url: history_url,
                    kind: "match-history".to_string(),
                    captured_at: Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                    raw: payload,
                });
            }
            Ok(None) => {}
            Err(status) if status == reqwest::StatusCode::UNAUTHORIZED => {
                outcome.unauthorized = true;
                outcome.error_message = Some("Sessão expirada. Abra o login uma vez.".to_string());
                return outcome;
            }
            Err(status) => {
                tracing::warn!("Falha ao buscar histórico BHVR: HTTP {status}");
            }
        }

        // Fetch Overview + Regular Trials if full sync or new matches found
        if needs_full_sync || !outcome.matches.is_empty() {
            let overview_url = format!(
                "https://account-backend.bhvr.com/player-stats/games/dbd/providers/{provider}?lang=en"
            );
            if let Ok(Some(payload)) = self.get_json(&overview_url, &token).await {
                if let Some(data) = payload.get("data").cloned() {
                    let now = Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
                    outcome.official_sections.push(OfficialSectionsInput {
                        section: "overview".to_string(),
                        captured_at: now.clone(),
                        data,
                    });
                    outcome.snapshots.push(SnapshotInput {
                        source_url: overview_url,
                        kind: "statistics".to_string(),
                        captured_at: now,
                        raw: payload,
                    });
                }
            }

            let regular_url = format!(
                "https://account-backend.bhvr.com/player-stats/games/dbd/providers/{provider}?lang=en&matchCategory=Regular"
            );
            if let Ok(Some(payload)) = self.get_json(&regular_url, &token).await {
                if let Some(data) = payload.get("data").cloned() {
                    let now = Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
                    outcome.official_sections.push(OfficialSectionsInput {
                        section: "regular-trials".to_string(),
                        captured_at: now.clone(),
                        data,
                    });
                    outcome.snapshots.push(SnapshotInput {
                        source_url: regular_url,
                        kind: "regular-trials".to_string(),
                        captured_at: now,
                        raw: payload,
                    });
                }
            }
        }

        outcome
    }

    async fn get_json(&self, url: &str, token: &str) -> Result<Option<Value>, reqwest::StatusCode> {
        let resp = self
            .http
            .get(url)
            .header("Authorization", format!("Bearer {token}"))
            .header("Accept", "application/json")
            .header("User-Agent", USER_AGENT)
            .send()
            .await
            .map_err(|_| reqwest::StatusCode::SERVICE_UNAVAILABLE)?;

        if resp.status() == reqwest::StatusCode::UNAUTHORIZED {
            return Err(reqwest::StatusCode::UNAUTHORIZED);
        }
        if !resp.status().is_success() {
            return Ok(None);
        }
        let body: Value = resp
            .json()
            .await
            .map_err(|_| reqwest::StatusCode::BAD_GATEWAY)?;
        Ok(Some(body))
    }
}

impl Default for BhvrApiClient {
    fn default() -> Self {
        Self::new()
    }
}
