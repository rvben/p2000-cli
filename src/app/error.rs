use serde::Serialize;

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Usage,
    Config,
    Network,
    Timeout,
    Http,
    UpstreamUnavailable,
    Feed,
    Io,
}

impl Kind {
    pub const ALL: [Self; 8] = [
        Self::Usage,
        Self::Config,
        Self::Network,
        Self::Timeout,
        Self::Http,
        Self::UpstreamUnavailable,
        Self::Feed,
        Self::Io,
    ];

    pub fn code(self) -> u8 {
        match self {
            Self::Usage => 3,
            Self::Timeout => 5,
            _ => 2,
        }
    }

    pub fn retryable(self) -> bool {
        matches!(
            self,
            Self::Timeout | Self::Network | Self::UpstreamUnavailable
        )
    }

    pub fn error(self, message: impl ToString) -> Error {
        Error {
            kind: self,
            message: message.to_string(),
            exit_code: self.code(),
            retryable: self.retryable(),
        }
    }
}

#[derive(Serialize)]
pub struct Error {
    pub kind: Kind,
    pub message: String,
    pub exit_code: u8,
    pub retryable: bool,
}
