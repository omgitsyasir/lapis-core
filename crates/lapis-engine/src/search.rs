//! Asking a metadata provider to search its catalogue or list it by tag. Nothing is written
//! to the library.

use std::future::Future;
use std::sync::Arc;

use lapis_extensions::{
    DiscoverMode, DiscoverRequest, Discovery, MAX_SEARCH_LIMIT, SearchCandidate, SearchRequest,
    is_tag_id,
};
use lapis_transfers::{CancelSignal, ProviderError};

use crate::engine::Inner;
use crate::error::LibraryError;
use crate::library_error::provider_failure;
use crate::{EngineError, LapisEngine, LibraryCandidate, Result, SearchResult, TagCatalog};

const LANGUAGE: &str = "en";
const MAX_QUERY_CHARS: usize = 200;

/// The provider that serves a namespace.
pub(crate) struct Provider {
    pub(crate) capability: String,
    pub(crate) extension: String,
}

impl LapisEngine {
    /// Searches the catalogue of the metadata provider for `namespace` (`steam`, ...). Each
    /// candidate says which library game, if any, already has its canonical id.
    pub async fn search_games(
        &self,
        namespace: &str,
        query: &str,
        limit: u32,
    ) -> Result<SearchResult> {
        let query = query.trim().to_owned();
        if query.is_empty() || query.chars().count() > MAX_QUERY_CHARS {
            return Err(LibraryError::InvalidQuery("a query has 1 to 200 characters").into());
        }
        let (namespace, limit) = (namespace.to_ascii_lowercase(), clamp(limit));
        self.run(move |inner| async move {
            let provider = provider(&inner, &namespace).await?;
            let request = SearchRequest {
                query,
                limit,
                language: LANGUAGE.to_owned(),
            };
            let found = ask(&inner, &provider, |cancel| {
                inner
                    .sidecars
                    .run_search(&provider.capability, request, cancel)
            })
            .await?;
            result(&inner, provider, found).await
        })
        .await
    }

    /// The tag groups of the metadata provider for `namespace`.
    pub async fn discover_tags(&self, namespace: &str) -> Result<TagCatalog> {
        let namespace = namespace.to_ascii_lowercase();
        self.run(move |inner| async move {
            let provider = provider(&inner, &namespace).await?;
            let request = discovery(DiscoverMode::Tags);
            let Discovery::Tags(groups) = discover(&inner, &provider, request).await? else {
                return Err(wrong_answer());
            };
            Ok(TagCatalog {
                provider: provider.extension,
                groups,
            })
        })
        .await
    }

    /// The games of one tag, as [`search_games`](Self::search_games) answers.
    pub async fn list_by_tag(
        &self,
        namespace: &str,
        tag_id: &str,
        limit: u32,
    ) -> Result<SearchResult> {
        if !is_tag_id(tag_id) {
            return Err(LibraryError::InvalidQuery("a tag id is malformed").into());
        }
        let mode = DiscoverMode::ByTag {
            tag_id: tag_id.to_owned(),
            limit: clamp(limit),
        };
        let namespace = namespace.to_ascii_lowercase();
        self.run(move |inner| async move {
            let provider = provider(&inner, &namespace).await?;
            let Discovery::Candidates(found) = discover(&inner, &provider, discovery(mode)).await?
            else {
                return Err(wrong_answer());
            };
            result(&inner, provider, found).await
        })
        .await
    }
}

fn clamp(limit: u32) -> u32 {
    limit.clamp(1, MAX_SEARCH_LIMIT)
}

fn discovery(mode: DiscoverMode) -> DiscoverRequest {
    DiscoverRequest {
        mode,
        language: LANGUAGE.to_owned(),
    }
}

fn wrong_answer() -> EngineError {
    LibraryError::MetadataInvalid("the answer is not of the kind asked for".to_owned()).into()
}

async fn discover(
    inner: &Inner,
    provider: &Provider,
    request: DiscoverRequest,
) -> Result<Discovery> {
    ask(inner, provider, |cancel| {
        inner
            .sidecars
            .run_discover(&provider.capability, request, cancel)
    })
    .await
}

/// Finds the enabled, approved provider of `metadata:{namespace}`.
pub(crate) async fn provider(inner: &Arc<Inner>, namespace: &str) -> Result<Provider> {
    let (shared, namespace) = (Arc::clone(inner), namespace.to_owned());
    tokio::task::spawn_blocking(move || {
        let capability = format!("metadata:{namespace}");
        let connectivity = shared.connectivity.borrow().clone();
        let registry = shared.manager.registry(&connectivity)?;
        let found = registry.metadata.into_iter().find(|d| d.key == capability);
        let extension = found
            .ok_or(LibraryError::NoMetadataProvider(namespace))?
            .extension_id;
        Ok(Provider {
            capability,
            extension,
        })
    })
    .await?
}

/// Runs the provider's call, and has it cancelled when the engine shuts down.
pub(crate) async fn ask<T, F: Future<Output = std::result::Result<T, ProviderError>>>(
    inner: &Inner,
    provider: &Provider,
    start: impl FnOnce(CancelSignal) -> F,
) -> Result<T> {
    let answer = ask_raw(inner, start).await?;
    answer.map_err(|e| provider_failure(e, &provider.extension))
}

/// As [`ask`], leaving the provider's failure for the caller to name.
pub(crate) async fn ask_raw<T, F: Future<Output = std::result::Result<T, ProviderError>>>(
    inner: &Inner,
    start: impl FnOnce(CancelSignal) -> F,
) -> Result<std::result::Result<T, ProviderError>> {
    let (cancel, signal) = CancelSignal::new();
    let mut stopping = inner.stopping.subscribe();
    let work = start(signal);
    tokio::pin!(work);
    let answer = tokio::select! {
        answer = &mut work => answer,
        _ = async { let _ = stopping.wait_for(|stopping| *stopping).await; } => {
            cancel.send_replace(true);
            // It is killed once it has had its grace, and nothing it says is used.
            let _ = work.await;
            return Err(EngineError::shutting_down());
        }
    };
    Ok(answer)
}

async fn result(
    inner: &Arc<Inner>,
    provider: Provider,
    found: Vec<SearchCandidate>,
) -> Result<SearchResult> {
    let shared = Arc::clone(inner);
    let candidates = tokio::task::spawn_blocking(move || {
        let mut marked = Vec::with_capacity(found.len());
        for candidate in found {
            let game = shared.store.game_by_canonical_id(&candidate.canonical_id)?;
            marked.push(LibraryCandidate {
                candidate,
                in_library: game.map(|game| game.id),
            });
        }
        Ok::<_, EngineError>(marked)
    })
    .await??;
    Ok(SearchResult {
        provider: provider.extension,
        candidates,
    })
}

#[cfg(test)]
#[path = "search_tests.rs"]
mod tests;
