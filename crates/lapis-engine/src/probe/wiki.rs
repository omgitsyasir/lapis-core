//! The PCGamingWiki lookups the engine needs, behind a trait so tests stay offline.

use std::collections::HashMap;
use std::fmt::Debug;
use std::sync::{Mutex, PoisonError};

use crate::EngineError;

/// Which page to look for.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum CargoQuery {
    BySteamAppId(u64),
    ByTitle(String),
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WikiError {
    #[error("PCGamingWiki could not be reached: {0}")]
    Unavailable(String),
    #[error("PCGamingWiki sent something unexpected: {0}")]
    BadResponse(String),
    #[error("PCGamingWiki has no page '{0}'")]
    NotFound(String),
}

impl From<WikiError> for EngineError {
    fn from(error: WikiError) -> Self {
        let code = match &error {
            WikiError::Unavailable(_) => "wiki.unavailable",
            WikiError::BadResponse(_) => "wiki.badResponse",
            WikiError::NotFound(_) => "wiki.notFound",
        };
        Self {
            code,
            message: error.to_string(),
            notices: Vec::new(),
            data: None,
        }
    }
}

/// Both calls block and return raw JSON bodies: `{"cargoquery":[{"title":{"Page":..}}]}` for
/// a page lookup, and the `action=parse` result (formatversion 2) for wikitext.
pub trait WikiClient: Send + Sync + Debug {
    fn cargo_query(&self, query: &CargoQuery) -> Result<String, WikiError>;
    fn page_wikitext(&self, page: &str) -> Result<String, WikiError>;
}

pub(crate) const EMPTY_CARGO: &str = r#"{"cargoquery":[]}"#;

/// Canned answers. A query it was not given finds no page; a page it was not given is
/// [`WikiError::NotFound`].
#[derive(Debug, Default)]
pub struct FixtureWiki {
    cargo: HashMap<CargoQuery, String>,
    pages: HashMap<String, String>,
    asked: Mutex<Vec<CargoQuery>>,
}

impl FixtureWiki {
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn with_cargo(mut self, query: CargoQuery, json: impl Into<String>) -> Self {
        self.cargo.insert(query, json.into());
        self
    }

    #[must_use]
    pub fn with_page(mut self, page: impl Into<String>, json: impl Into<String>) -> Self {
        self.pages.insert(page.into(), json.into());
        self
    }

    /// The page lookups made so far, in order.
    pub fn queries(&self) -> Vec<CargoQuery> {
        let asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
        asked.clone()
    }
}

impl WikiClient for FixtureWiki {
    fn cargo_query(&self, query: &CargoQuery) -> Result<String, WikiError> {
        let mut asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
        asked.push(query.clone());
        Ok(self
            .cargo
            .get(query)
            .cloned()
            .unwrap_or_else(|| EMPTY_CARGO.to_owned()))
    }

    fn page_wikitext(&self, page: &str) -> Result<String, WikiError> {
        self.pages
            .get(page)
            .cloned()
            .ok_or_else(|| WikiError::NotFound(page.to_owned()))
    }
}
