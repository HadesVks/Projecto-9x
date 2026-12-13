use thiserror::Error;

pub type P9xResult<T> = Result<T, P9xError>;

#[derive(Debug, Error)]
pub enum P9xError {
    #[error("Not found: {0}")]
    NotFound(String),

    #[error("Bad request: {0}")]
    BadRequest(String),

    #[error("Unauthorized: {0}")]
    Unauthorized(String),

    #[error("Conflict: {0}")]
    Conflict(String),

    #[error("{0}")]
    NotImplemented(String),

    #[error("{0}")]
    BadGateway(String),

    #[error("{0}")]
    FailedDependency(String),

    #[error("Service unavailable: {0}")]
    ServiceUnavailable(String),

    #[error("Rate limited: retry after {retry_after_sec:.1}s ({message})")]
    RateLimited {
        retry_after_sec: f64,
        message: String,
    },

    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("HTTP client error: {0}")]
    Http(#[from] reqwest::Error),

    #[error("URL parse error: {0}")]
    Url(#[from] url::ParseError),

    #[error("Internal error: {0}")]
    Internal(String),
}

impl P9xError {
    pub fn status_code(&self) -> u16 {
        match self {
            P9xError::NotFound(_) => 404,
            P9xError::BadRequest(_) | P9xError::Url(_) => 400,
            P9xError::Unauthorized(_) => 401,
            P9xError::Conflict(_) => 409,
            P9xError::RateLimited { .. } => 429,
            P9xError::NotImplemented(_) => 501,
            P9xError::BadGateway(_) => 502,
            P9xError::FailedDependency(_) => 424,
            P9xError::ServiceUnavailable(_) => 503,
            P9xError::Io(_)
            | P9xError::Json(_)
            | P9xError::Http(_)
            | P9xError::Internal(_) => 500,
        }
    }
}
