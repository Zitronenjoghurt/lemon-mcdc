use crate::avatar::Provider;
use serenity::all::ChannelId;
use std::env;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub struct Config {
    pub bot_token: String,
    pub mc_channel_id: ChannelId,
    pub webhook_url: String,
    pub rcon_host: String,
    pub rcon_port: String,
    pub rcon_password: String,
    pub mc_log_path: String,
    pub avatar_providers: Vec<Provider>,
    pub mc_usercache_path: PathBuf,
}

impl Config {
    pub fn from_env() -> anyhow::Result<Arc<Self>> {
        let mc_log_path = env::var("MC_LOG_PATH")?;
        let avatar_providers = Provider::parse_list(
            &env::var("AVATAR_PROVIDERS").unwrap_or_else(|_| "visage,mineatar,minotar".to_string()),
        )?;
        let mc_usercache_path = match env::var("MC_USERCACHE_PATH") {
            Ok(path) => PathBuf::from(path),
            Err(_) => Path::new(&mc_log_path)
                .parent()
                .and_then(Path::parent)
                .unwrap_or(Path::new("."))
                .join("usercache.json"),
        };

        Ok(Arc::new(Self {
            bot_token: env::var("BOT_TOKEN")?,
            mc_channel_id: env::var("MC_CHANNEL_ID")?.parse()?,
            webhook_url: env::var("WEBHOOK_URL")?,
            rcon_host: env::var("RCON_HOST")?,
            rcon_port: env::var("RCON_PORT")?,
            rcon_password: env::var("RCON_PASSWORD")?,
            mc_log_path,
            avatar_providers,
            mc_usercache_path,
        }))
    }

    pub fn rcon_url(&self) -> String {
        format!("{}:{}", self.rcon_host, self.rcon_port)
    }
}
