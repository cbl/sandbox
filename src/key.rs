//! A model endpoint's key. It is never printed, and never read from a
//! project's file, which goes into repositories.

use std::fmt;

/// The variable a key may also come from.
pub const KEY_VARIABLE: &str = "SANDBOX_API_KEY";

#[derive(Clone, PartialEq, Eq)]
pub struct Key(String);

impl fmt::Debug for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Key(..)")
    }
}

impl Key {
    #[must_use]
    pub fn new(key: String) -> Self {
        Self(key)
    }

    /// The key in `SANDBOX_API_KEY`, when it is set and not empty.
    #[must_use]
    pub fn from_env() -> Option<Self> {
        std::env::var(KEY_VARIABLE)
            .ok()
            .filter(|key| !key.is_empty())
            .map(Self)
    }

    /// The key itself, to send.
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }
}
