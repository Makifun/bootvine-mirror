use std::{fmt, path::PathBuf, time::Duration};

use zeroize::Zeroizing;

#[derive(Clone, PartialEq, Eq)]
pub struct Passphrase(Zeroizing<String>);

impl Passphrase {
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl From<Zeroizing<String>> for Passphrase {
    fn from(text: Zeroizing<String>) -> Self {
        Self(text)
    }
}

impl From<&str> for Passphrase {
    fn from(text: &str) -> Self {
        Self(Zeroizing::new(text.to_owned()))
    }
}

impl fmt::Debug for Passphrase {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Passphrase(<hidden>)")
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PasswordRequest {
    pub file: PathBuf,
    pub message: String,
    pub socket: PathBuf,
    pub typing_display: TypingDisplay,
    pub not_after: PromptDeadline,
    pub asker: PromptAsker,
    pub hint: RequestHint,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PasswordAnswer {
    pub socket: PathBuf,
    pub passphrase: Passphrase,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PromptDeadline {
    Never,
    At(Duration),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PromptAsker {
    Process(i32),
    Unnamed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TypingDisplay {
    Masked,
    Plain,
    Silent,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum RequestHint {
    Shown(String),
    Hidden,
}
