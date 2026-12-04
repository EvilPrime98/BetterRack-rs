use reqwest::StatusCode;
use std::time::SystemTime;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The token was rejected, or cannot be sent as a header.
    #[error("Metron rejected the API token")]
    Auth,
    #[error("not found on Metron")]
    NotFound,
    /// The limit was not waited out; do not call again before `retry_at`.
    #[error("Metron rate limit reached")]
    RateLimited { retry_at: SystemTime },
    #[error("Metron answered {status}: {body}")]
    Status { status: StatusCode, body: String },
    #[error("could not reach Metron: {0}")]
    Network(#[from] reqwest::Error),
    #[error("unexpected response from Metron: {0}")]
    Decode(#[from] serde_json::Error),
}
