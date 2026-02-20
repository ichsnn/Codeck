use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("failed to read config file: {0}")]
    ReadFile(#[from] std::io::Error),
    #[error("failed to parse config: {0}")]
    Parse(#[from] toml::de::Error),
    #[error("failed to serialize config: {0}")]
    Serialize(#[from] toml::ser::Error),
    #[error("could not determine home directory")]
    NoHomeDir,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DaemonConfig {
    #[serde(default = "default_host")]
    pub host: String,
    #[serde(default = "default_port")]
    pub port: u16,
    #[serde(default = "default_true")]
    pub enable_ble: bool,
    #[serde(default = "default_true")]
    pub enable_mdns: bool,
    #[serde(default)]
    pub auto_approve_rules: Vec<AutoApproveRule>,
    #[serde(default = "default_permission_timeout")]
    pub permission_timeout_secs: u64,
    #[serde(default)]
    pub project_paths: Vec<String>,
    #[serde(default = "default_db_path")]
    pub db_path: String,
    #[serde(default)]
    pub totp_secret: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AutoApproveRule {
    pub pattern: String,
    pub action: ApproveAction,
    pub risk_level_max: RiskLevelConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ApproveAction {
    Allow,
    Deny,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum RiskLevelConfig {
    Low,
    Medium,
    High,
    Critical,
}

impl RiskLevelConfig {
    pub fn severity(&self) -> u8 {
        match self {
            RiskLevelConfig::Low => 0,
            RiskLevelConfig::Medium => 1,
            RiskLevelConfig::High => 2,
            RiskLevelConfig::Critical => 3,
        }
    }
}

fn default_host() -> String {
    "0.0.0.0".to_string()
}

fn default_port() -> u16 {
    7878
}

fn default_true() -> bool {
    true
}

fn default_permission_timeout() -> u64 {
    300
}

fn default_db_path() -> String {
    "~/.codeck/codeck.db".to_string()
}

impl Default for DaemonConfig {
    fn default() -> Self {
        Self {
            host: default_host(),
            port: default_port(),
            enable_ble: true,
            enable_mdns: true,
            auto_approve_rules: Vec::new(),
            permission_timeout_secs: default_permission_timeout(),
            project_paths: Vec::new(),
            db_path: default_db_path(),
            totp_secret: None,
        }
    }
}

impl DaemonConfig {
    /// Returns the path to the codeck config directory (~/.codeck/)
    pub fn config_dir() -> Result<PathBuf, ConfigError> {
        let home = dirs::home_dir().ok_or(ConfigError::NoHomeDir)?;
        Ok(home.join(".codeck"))
    }

    /// Returns the path to the config file (~/.codeck/config.toml)
    pub fn config_path() -> Result<PathBuf, ConfigError> {
        Ok(Self::config_dir()?.join("config.toml"))
    }

    /// Load config from ~/.codeck/config.toml, creating default if missing
    pub fn load() -> Result<Self, ConfigError> {
        let path = Self::config_path()?;

        if !path.exists() {
            let config = Self::default();
            config.save()?;
            return Ok(config);
        }

        let contents = std::fs::read_to_string(&path)?;
        let config: Self = toml::from_str(&contents)?;
        Ok(config)
    }

    /// Save config to ~/.codeck/config.toml
    pub fn save(&self) -> Result<(), ConfigError> {
        let dir = Self::config_dir()?;
        std::fs::create_dir_all(&dir)?;

        let path = dir.join("config.toml");
        let contents = toml::to_string_pretty(self)?;
        std::fs::write(&path, contents)?;
        Ok(())
    }
}
