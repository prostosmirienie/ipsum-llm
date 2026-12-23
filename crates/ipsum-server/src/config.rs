use std::{net::IpAddr, time::Duration};

use clap::{Args, Parser, Subcommand};

/// A small LLM API simulator that answers with lorem ipsum.
#[derive(Parser)]
#[command(name = "ipsum-llm", version, about)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Command>,
    #[command(flatten)]
    pub config: Config,
}

#[derive(Subcommand)]
pub enum Command {
    /// Exit with 0 if a server on the configured port is healthy.
    Healthcheck,
}

// No `Debug`: this struct holds the API key and the console password.
#[derive(Args, Clone)]
pub struct Config {
    /// Address to listen on. Keep the default unless you know why not.
    #[arg(long, env = "IPSUM_HOST", default_value = "127.0.0.1", global = true)]
    pub host: IpAddr,

    /// Port to listen on.
    #[arg(long, env = "IPSUM_PORT", default_value_t = 8080, global = true)]
    pub port: u16,

    /// API key that clients must send (16+ characters). Generated if not set.
    #[arg(long, env = "IPSUM_API_KEY", hide_env_values = true, value_parser = parse_secret)]
    pub api_key: Option<String>,

    /// User name for the console.
    #[arg(long, env = "IPSUM_CONSOLE_USER", default_value = "admin",
          value_parser = clap::builder::NonEmptyStringValueParser::new())]
    pub console_user: String,

    /// Password for the console (16+ characters). Generated if not set.
    #[arg(long, env = "IPSUM_CONSOLE_PASSWORD", hide_env_values = true, value_parser = parse_secret)]
    pub console_password: Option<String>,

    /// Delay before the first token, in milliseconds.
    #[arg(long, env = "IPSUM_TTFT_MS", default_value_t = 300,
          value_parser = clap::value_parser!(u64).range(0..=60_000))]
    pub ttft_ms: u64,

    /// Output speed in tokens per second. 0 means no delay.
    #[arg(long, env = "IPSUM_TOKENS_PER_SECOND", default_value_t = 40,
          value_parser = clap::value_parser!(u32).range(0..=100_000))]
    pub tokens_per_second: u32,

    /// Completions served at the same time; more get a 503.
    #[arg(long, env = "IPSUM_MAX_CONCURRENT", default_value_t = 128,
          value_parser = clap::value_parser!(u32).range(1..=100_000))]
    pub max_concurrent: u32,
}

impl Config {
    #[must_use]
    pub fn first_token_delay(&self) -> Duration {
        Duration::from_millis(self.ttft_ms)
    }

    #[must_use]
    pub fn token_delay(&self) -> Duration {
        match self.tokens_per_second {
            0 => Duration::ZERO,
            rate => Duration::from_secs(1) / rate,
        }
    }
}

fn parse_secret(value: &str) -> Result<String, String> {
    if value.len() < 16 {
        return Err("must have at least 16 characters".into());
    }
    if !value.bytes().all(|b| b.is_ascii_graphic()) {
        return Err("must contain only printable ASCII characters without spaces".into());
    }
    Ok(value.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_weak_or_unusable_secrets() {
        assert!(parse_secret("short").is_err());
        assert!(parse_secret("sixteen chars or more").is_err());
        assert!(parse_secret("sk-ipsum-local-demo").is_ok());
    }

    #[test]
    fn zero_speed_means_no_delay() {
        let cli = Cli::try_parse_from(["ipsum-llm", "--tokens-per-second", "0"]);
        assert_eq!(
            cli.map(|c| c.config.token_delay()).ok(),
            Some(Duration::ZERO)
        );
    }
}
