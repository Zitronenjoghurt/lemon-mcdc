use reqwest::header::CONTENT_TYPE;
use serde::Deserialize;
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use tokio::sync::Mutex;
use tracing::{debug, warn};

const CACHE_TTL: Duration = Duration::from_secs(60 * 60);

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Provider {
    Visage,
    Mineatar,
    Minotar,
}

impl Provider {
    pub fn parse_list(value: &str) -> anyhow::Result<Vec<Self>> {
        value
            .split(',')
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(|name| match name.to_ascii_lowercase().as_str() {
                "visage" => Ok(Self::Visage),
                "mineatar" => Ok(Self::Mineatar),
                "minotar" => Ok(Self::Minotar),
                other => Err(anyhow::anyhow!("Unknown avatar provider: {other}")),
            })
            .collect()
    }

    /// Visage and mineatar only take uuids, minotar also takes names.
    fn url(self, name: &str, uuid: Option<&str>) -> Option<String> {
        match self {
            Self::Visage => {
                uuid.map(|uuid| format!("https://visage.surgeplay.com/face/128/{uuid}"))
            }
            Self::Mineatar => {
                uuid.map(|uuid| format!("https://api.mineatar.io/face/{uuid}?scale=16"))
            }
            Self::Minotar => Some(format!("https://minotar.net/helm/{name}/128")),
        }
    }
}

#[derive(Deserialize)]
struct UserCacheEntry {
    name: String,
    uuid: String,
}

pub struct Avatars {
    providers: Vec<Provider>,
    usercache_path: PathBuf,
    client: reqwest::Client,
    cache: Mutex<HashMap<String, (String, Instant)>>,
    accounts: Mutex<HashMap<String, String>>,
}

impl Avatars {
    pub fn new(providers: Vec<Provider>, usercache_path: PathBuf) -> Self {
        let client = reqwest::Client::builder()
            .user_agent(concat!("lemon-mcdc/", env!("CARGO_PKG_VERSION")))
            .timeout(Duration::from_secs(5))
            .build()
            .expect("failed to build http client");
        Self {
            providers,
            usercache_path,
            client,
            cache: Mutex::new(HashMap::new()),
            accounts: Mutex::new(HashMap::new()),
        }
    }

    /// Remembers which account a nickname belongs to, from the login line before its join.
    pub async fn set_account(&self, player: &str, account: Option<String>) {
        let mut accounts = self.accounts.lock().await;
        match account {
            Some(account) if account != player => {
                accounts.insert(player.to_string(), account);
            }
            _ => {
                accounts.remove(player);
            }
        }
    }

    /// The first provider that serves an image for this player. Discord fetches the url
    /// itself, so it's checked here first to be able to fall back to the next one.
    pub async fn url(&self, player: &str) -> Option<String> {
        let account = self.accounts.lock().await.get(player).cloned();
        let player = account.as_deref().unwrap_or(player);
        if !is_username(player) {
            debug!("No avatar for {player}, not an account name");
            return None;
        }
        if let Some((url, at)) = self.cache.lock().await.get(player)
            && at.elapsed() < CACHE_TTL
        {
            return Some(url.clone());
        }

        let uuid = self.uuid(player).await;
        let urls: Vec<String> = self
            .providers
            .iter()
            .filter_map(|provider| provider.url(player, uuid.as_deref()))
            .collect();

        for url in &urls {
            if self.serves_image(url).await {
                self.cache
                    .lock()
                    .await
                    .insert(player.to_string(), (url.clone(), Instant::now()));
                return Some(url.clone());
            }
            debug!("No avatar from {url}");
        }

        warn!("No avatar provider worked for {player}");
        urls.last().cloned()
    }

    async fn uuid(&self, player: &str) -> Option<String> {
        match tokio::fs::read(&self.usercache_path).await {
            Ok(data) => find_uuid(&data, player),
            Err(err) => {
                debug!("Could not read {}: {err}", self.usercache_path.display());
                None
            }
        }
    }

    async fn serves_image(&self, url: &str) -> bool {
        let Ok(response) = self.client.get(url).send().await else {
            return false;
        };
        response.status().is_success()
            && response
                .headers()
                .get(CONTENT_TYPE)
                .and_then(|value| value.to_str().ok())
                .is_some_and(|value| value.starts_with("image/"))
    }
}

fn is_username(name: &str) -> bool {
    (1..=16).contains(&name.len()) && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn find_uuid(usercache: &[u8], player: &str) -> Option<String> {
    let entries: Vec<UserCacheEntry> = serde_json::from_slice(usercache).ok()?;
    entries
        .into_iter()
        .find(|entry| entry.name.eq_ignore_ascii_case(player))
        .map(|entry| entry.uuid.replace('-', ""))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_provider_list() {
        assert_eq!(
            Provider::parse_list("visage, Mineatar,minotar").unwrap(),
            vec![Provider::Visage, Provider::Mineatar, Provider::Minotar]
        );
        assert!(Provider::parse_list("visage,crafatar").is_err());
    }

    #[test]
    fn finds_uuid_in_usercache() {
        let usercache = br#"[{"name":"lavaclara","uuid":"f729d913-69c7-418e-ad49-fec9f3fbcc56","expiresOn":"2027-01-06 12:11:25 +0000"}]"#;
        assert_eq!(
            find_uuid(usercache, "lavaclara").as_deref(),
            Some("f729d91369c7418ead49fec9f3fbcc56")
        );
        assert_eq!(find_uuid(usercache, "Steve"), None);
        assert_eq!(find_uuid(b"not json", "lavaclara"), None);
    }

    #[test]
    fn nicknames_are_not_account_names() {
        assert!(is_username("xfirekingx123"));
        assert!(!is_username("Ghost of Achilles"));
        assert!(!is_username(""));
    }

    #[test]
    fn uuid_only_providers_skip_without_uuid() {
        assert_eq!(Provider::Visage.url("Steve", None), None);
        assert_eq!(Provider::Mineatar.url("Steve", None), None);
        assert_eq!(
            Provider::Minotar.url("Steve", None).as_deref(),
            Some("https://minotar.net/helm/Steve/128")
        );
    }
}
