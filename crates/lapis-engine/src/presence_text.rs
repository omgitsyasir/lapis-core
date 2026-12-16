//! Finding the texts of a game (`presenceText`): the providers in registry order, the
//! device-local cache, and one fetch at a time for each (provider, externalId, language).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::Utc;
use lapis_domain::{PresenceText, validate_language_tag};
use lapis_extensions::PresenceTextRequest;
use lapis_store::PresenceCacheRow;
use lapis_transfers::CancelSignal;
use tokio::sync::watch;
use uuid::Uuid;

use crate::engine::Inner;
use crate::library_error::game_not_found;
use crate::presence_text_dto::PresenceTextDto;
use crate::remote_registry::locked;
use crate::remote_scrub::Scrubber;
use crate::service_game::provider_ids;
use crate::{Result, blocking_count};

/// How long a first fetch is waited for. It finishes into the cache all the same.
const FIRST_FETCH_WAIT: Duration = Duration::from_secs(10);

/// A metadata provider that may know the game.
struct Provider {
    /// The metadata namespace, which keys the cache and names the provider in answers.
    namespace: String,
    extension_id: String,
    external_id: String,
}

/// (namespace, externalId, language), the namespace and language in lower case.
type Key = (String, String, String);
/// `None` while the fetch runs; then `Some(None)` for no result, or the answer.
type Outcome = Option<Option<PresenceText>>;

/// The fetches under way, so that a second caller joins the first.
#[derive(Debug, Default)]
pub(crate) struct Flights(Mutex<HashMap<Key, watch::Receiver<Outcome>>>);

/// The texts for the game, or `None`. See [`LapisEngine::presence_text`].
///
/// [`LapisEngine::presence_text`]: crate::LapisEngine::presence_text
pub(crate) async fn lookup(
    inner: &Arc<Inner>,
    game_id: Uuid,
    language: &str,
) -> Result<Option<PresenceTextDto>> {
    validate_language_tag(language)?;
    let shared = Arc::clone(inner);
    let providers = blocking_count::spawn(move || providers_of(&shared, game_id)).await??;
    Ok(first_with_tokens(inner, providers, language).await)
}

/// The answer of the first provider whose texts are not empty.
async fn first_with_tokens(
    inner: &Arc<Inner>,
    providers: Vec<Provider>,
    language: &str,
) -> Option<PresenceTextDto> {
    for provider in providers {
        let found = resolve(inner, &provider, language).await;
        if let Some(text) = found.filter(PresenceText::has_tokens) {
            return Some(PresenceTextDto::of(&provider.namespace, text));
        }
    }
    None
}

/// The providers of the game's ids that are in the registry now, in registry order.
fn providers_of(inner: &Inner, game_id: Uuid) -> Result<Vec<Provider>> {
    let game = inner
        .store
        .game(game_id)?
        .ok_or_else(|| game_not_found(game_id))?;
    let ids = provider_ids(&game);
    let connectivity = inner.connectivity.borrow().clone();
    let registry = inner.manager.registry(&connectivity)?;
    let mut found: Vec<Provider> = Vec::new();
    for descriptor in registry.metadata {
        let Some(namespace) = descriptor.key.strip_prefix("metadata:") else {
            continue;
        };
        let known = ids
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(namespace));
        let taken = found
            .iter()
            .any(|p| p.namespace.eq_ignore_ascii_case(namespace));
        if let (Some((_, external_id)), false) = (known, taken) {
            found.push(Provider {
                namespace: namespace.to_owned(),
                extension_id: descriptor.extension_id,
                external_id: external_id.clone(),
            });
        }
    }
    Ok(found)
}

fn key_of(provider: &Provider, language: &str) -> Key {
    (
        provider.namespace.to_ascii_lowercase(),
        provider.external_id.clone(),
        language.to_ascii_lowercase(),
    )
}

/// What the cache or a fetch has for the provider. A fresh row is served as it is; an
/// expired one is served too while one background fetch runs; with no row the fetch is
/// waited for, but not past [`FIRST_FETCH_WAIT`].
async fn resolve(inner: &Arc<Inner>, provider: &Provider, language: &str) -> Option<PresenceText> {
    let row = cached(inner, provider, language).await;
    if let Some(row) = row {
        let age = Utc::now().timestamp_millis() - row.stored_at_ms;
        let good_for = i64::try_from(row.max_age_seconds)
            .unwrap_or(i64::MAX)
            .saturating_mul(1000);
        if age >= good_for {
            drop(join_or_start(inner, provider, language));
        }
        return Some(row.text);
    }
    let mut running = join_or_start(inner, provider, language);
    let waited = tokio::time::timeout(FIRST_FETCH_WAIT, running.wait_for(Option::is_some)).await;
    match waited {
        Ok(Ok(outcome)) => outcome.clone().flatten(),
        _ => None,
    }
}

async fn cached(
    inner: &Arc<Inner>,
    provider: &Provider,
    language: &str,
) -> Option<PresenceCacheRow> {
    let (shared, namespace, external_id, language) = (
        Arc::clone(inner),
        provider.namespace.clone(),
        provider.external_id.clone(),
        language.to_owned(),
    );
    let read = blocking_count::spawn(move || {
        shared
            .store
            .presence_text(&namespace, &external_id, &language)
    })
    .await;
    read.ok()?.ok().flatten()
}

/// The fetch for the key, started when none runs.
fn join_or_start(
    inner: &Arc<Inner>,
    provider: &Provider,
    language: &str,
) -> watch::Receiver<Outcome> {
    let key = key_of(provider, language);
    let mut flights = locked(&inner.services.presence.0);
    if let Some(running) = flights.get(&key) {
        return running.clone();
    }
    // Holding off shutdown, as every operation does.
    let Ok(permit) = inner.enter() else {
        return watch::channel(Some(None)).1;
    };
    let (sender, receiver) = watch::channel(None);
    flights.insert(key.clone(), receiver.clone());
    drop(flights);
    let shared = Arc::clone(inner);
    let (extension_id, namespace, external_id) = (
        provider.extension_id.clone(),
        provider.namespace.clone(),
        provider.external_id.clone(),
    );
    let language = language.to_owned();
    tokio::spawn(async move {
        let _permit = permit;
        let asked = Provider {
            namespace,
            extension_id,
            external_id,
        };
        let outcome = fetch(&shared, &asked, &language).await;
        sender.send_replace(Some(outcome));
        locked(&shared.services.presence.0).remove(&key_of(&asked, &language));
    });
    receiver
}

/// Asks the provider and stores what it says. A failure, or a provider that does not know
/// the method, stores nothing, so a stale row keeps serving and a later update is tried.
async fn fetch(inner: &Arc<Inner>, provider: &Provider, language: &str) -> Option<PresenceText> {
    let (cancel, signal) = CancelSignal::new();
    let mut stopping = inner.stopping.subscribe();
    let capability = format!("metadata:{}", provider.namespace);
    let request = PresenceTextRequest {
        external_id: provider.external_id.clone(),
        language: language.to_owned(),
    };
    let answer = tokio::select! {
        answer = inner.sidecars.run_presence_text(&capability, request, signal) => answer,
        _ = stopping.wait_for(|stopping| *stopping) => {
            cancel.send_replace(true);
            return None;
        }
    };
    let text = answer.ok()?;
    let scrubber = Scrubber::for_extension(inner, &provider.extension_id).await;
    let text = scrubbed(&scrubber, text);
    let row = PresenceCacheRow {
        provider: provider.namespace.clone(),
        external_id: provider.external_id.clone(),
        language: language.to_owned(),
        text: text.clone(),
        stored_at_ms: Utc::now().timestamp_millis(),
        max_age_seconds: text.max_age_seconds,
    };
    let shared = Arc::clone(inner);
    // A row that can't be written is a missed cache, not a failure.
    let _ = blocking_count::spawn(move || shared.store.put_presence_text(&row)).await;
    Some(text)
}

/// The answer with every secret of the extension hidden. One that no longer fits the limits
/// is an empty answer.
fn scrubbed(scrubber: &Scrubber, mut text: PresenceText) -> PresenceText {
    let hide = |s: &str| scrubber.text(s, usize::MAX);
    let table = |tokens: &std::collections::BTreeMap<String, String>| {
        tokens.iter().map(|(n, v)| (hide(n), hide(v))).collect()
    };
    text.format = hide(&text.format);
    text.language = hide(&text.language);
    text.tokens = table(&text.tokens);
    if let Some(fallback) = &mut text.fallback {
        fallback.language = hide(&fallback.language);
        fallback.tokens = table(&fallback.tokens);
    }
    if !text.within_limits() {
        text.tokens.clear();
        text.fallback = None;
    }
    text
}

#[cfg(test)]
#[path = "presence_text_tests.rs"]
mod tests;
