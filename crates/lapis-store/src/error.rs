use lapis_domain::CoreError;

pub type Result<T, E = StoreError> = std::result::Result<T, E>;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("database error: {0}")]
    Sqlite(#[from] rusqlite::Error),

    #[error("invalid JSON: {0}")]
    Json(#[from] serde_json::Error),

    #[error(transparent)]
    Domain(#[from] CoreError),

    #[error("no {entity} with id {id}")]
    NotFound { entity: &'static str, id: String },

    #[error("records.db is schema version {found}; this build supports up to {supported}")]
    UnsupportedSchema { found: i64, supported: usize },

    #[error("unreadable value in {column}: '{value}'")]
    Corrupt { column: &'static str, value: String },
}

impl StoreError {
    pub(crate) fn corrupt(column: &'static str, value: impl ToString) -> Self {
        Self::Corrupt {
            column,
            value: value.to_string(),
        }
    }

    pub(crate) fn not_found(entity: &'static str, id: impl ToString) -> Self {
        Self::NotFound {
            entity,
            id: id.to_string(),
        }
    }
}
