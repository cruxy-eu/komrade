//! Shared tracing/logging setup for komrade binaries.

use std::fmt;
use std::str::FromStr;

use serde::Deserialize;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::prelude::*;

pub const KOMRADE_LOG_FORMAT_ENV: &str = "KOMRADE_LOG_FORMAT";
pub const KOMRADE_LOG_LEVEL_ENV: &str = "KOMRADE_LOG_LEVEL";

#[derive(Default, Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LoggingFormat {
    #[default]
    Text,
    Json,
}

impl FromStr for LoggingFormat {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_lowercase().as_str() {
            "text" => Ok(LoggingFormat::Text),
            "json" => Ok(LoggingFormat::Json),
            other => Err(format!(
                "invalid logging format: '{other}', expected 'json' or 'text'"
            )),
        }
    }
}

impl fmt::Display for LoggingFormat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LoggingFormat::Text => write!(f, "text"),
            LoggingFormat::Json => write!(f, "json"),
        }
    }
}

pub struct LoggingConfig {
    pub format: LoggingFormat,
    pub level: String,
}

impl Default for LoggingConfig {
    fn default() -> Self {
        Self {
            format: LoggingFormat::Text,
            level: "info".to_string(),
        }
    }
}

/// Initialize logging from environment variables.
///
/// Shorthand for `LoggingConfig::from_env().init()`.
pub fn init() {
    LoggingConfig::from_env().init();
}

impl LoggingConfig {
    /// Read logging configuration from environment variables.
    ///
    /// - `KOMRADE_LOG_FORMAT`: "text" (default) or "json"
    /// - `KOMRADE_LOG_LEVEL`: "error", "warn", "info" (default), "debug", "trace"
    pub fn from_env() -> Self {
        let format = std::env::var(KOMRADE_LOG_FORMAT_ENV)
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or_default();

        let level = std::env::var(KOMRADE_LOG_LEVEL_ENV).unwrap_or_else(|_| "info".to_string());

        Self { format, level }
    }

    /// Initialize the global tracing subscriber.
    ///
    /// If `RUST_LOG` is set, it takes full precedence over `KOMRADE_LOG_LEVEL`.
    /// Otherwise builds a filter: `{level},hyper=warn`.
    pub fn init(self) {
        let filter = EnvFilter::try_from_default_env()
            .unwrap_or_else(|_| EnvFilter::new(format!("{},hyper=warn", self.level)));

        match self.format {
            LoggingFormat::Text => {
                let format = tracing_subscriber::fmt::layer()
                    .with_level(true)
                    .with_target(false)
                    .with_thread_ids(false)
                    .with_thread_names(false);
                let _ = tracing_subscriber::registry()
                    .with(filter)
                    .with(format)
                    .try_init();
            }
            LoggingFormat::Json => {
                let format = tracing_subscriber::fmt::layer().json().flatten_event(true);
                let _ = tracing_subscriber::registry()
                    .with(filter)
                    .with(format)
                    .try_init();
            }
        }
    }
}
