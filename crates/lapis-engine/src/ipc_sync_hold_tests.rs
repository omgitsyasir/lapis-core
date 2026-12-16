//! The at-most-once-a-second hold of `syncStateChanged`, with the clock paused. The notifier
//! is driven directly: what was sent shows in the stream's `sent_at` and `held`.

use std::sync::{Arc, Weak};
use std::time::Duration;

use lapis_rpc::{
    Admitted, ClientMessage, HandlerFuture, IpcServer, Refusal, Reply, RunHandler, Token,
    types::SyncStateChangedNotice,
};
use tokio::time::Instant;
use uuid::Uuid;

use super::{EVERY, SyncNotifier};

#[derive(Debug)]
struct Nobody;

impl RunHandler for Nobody {
    fn hello<'a>(&'a self, _token: &'a Token) -> HandlerFuture<'a, Option<Admitted>> {
        Box::pin(async { None })
    }

    fn handle<'a>(
        &'a self,
        _game_id: Uuid,
        _token: &'a Token,
        _message: ClientMessage,
    ) -> HandlerFuture<'a, Result<Reply, Refusal>> {
        Box::pin(async { Err(Refusal::RUN_OVER) })
    }
}

async fn server() -> Arc<IpcServer> {
    let name = format!("{:032x}", Uuid::new_v4().as_u128());
    let bound = lapis_rpc::bind(&name[..16]).await.unwrap();
    Arc::new(bound.serve(Arc::new(Nobody)))
}

async fn notifier(games: &[Uuid]) -> Arc<SyncNotifier> {
    let notifier = SyncNotifier::new(server().await, Weak::new());
    for game in games {
        notifier.runs().insert(
            *game,
            super::Run {
                token: Token::new(format!("token-{game}")),
                streams: Default::default(),
            },
        );
    }
    notifier
}

fn notice(state: &str) -> SyncStateChangedNotice {
    SyncStateChangedNotice {
        state: state.to_owned(),
        dataset: Some("saves".to_owned()),
        remote: None,
        code: None,
    }
}

fn tell(n: &Arc<SyncNotifier>, game: Uuid, dataset: &'static str, state: &'static str) {
    n.tell(game, dataset, state, notice(state), None);
}

/// (sent_at, state held), for one stream.
fn seen(n: &SyncNotifier, game: Uuid, dataset: &str) -> (Option<Instant>, Option<String>) {
    let runs = n.runs();
    let stream = &runs[&game].streams[dataset];
    (
        stream.sent_at,
        stream.held.as_ref().map(|h| h.state.clone()),
    )
}

const A: Uuid = Uuid::from_u128(1);
const B: Uuid = Uuid::from_u128(2);

#[tokio::test(start_paused = true)]
async fn a_second_state_within_a_second_is_held_and_sent_when_the_second_is_over() {
    let n = notifier(&[A]).await;
    tell(&n, A, "saves", "syncing");
    let (sent, held) = seen(&n, A, "saves");
    let first = sent.unwrap();
    assert_eq!(held, None);

    tokio::time::advance(Duration::from_millis(400)).await;
    tell(&n, A, "saves", "synced");
    let (sent, held) = seen(&n, A, "saves");
    assert_eq!(sent, Some(first), "the second state must not go yet");
    assert_eq!(held.as_deref(), Some("synced"));

    tokio::time::advance(Duration::from_millis(500)).await;
    tokio::task::yield_now().await;
    let (sent, held) = seen(&n, A, "saves");
    assert_eq!((sent, held.as_deref()), (Some(first), Some("synced")));

    tokio::time::advance(Duration::from_millis(101)).await;
    tokio::task::yield_now().await;
    let (sent, held) = seen(&n, A, "saves");
    assert!(sent.unwrap() >= first + EVERY, "sent after the second");
    assert_eq!(held, None);
}

#[tokio::test(start_paused = true)]
async fn the_newest_of_several_states_in_a_second_is_the_one_sent() {
    let n = notifier(&[A]).await;
    tell(&n, A, "saves", "syncing");
    tell(&n, A, "saves", "offline");
    tell(&n, A, "saves", "synced");
    assert_eq!(seen(&n, A, "saves").1.as_deref(), Some("synced"));
    tokio::time::advance(EVERY).await;
    tokio::task::yield_now().await;
    assert_eq!(seen(&n, A, "saves").1, None);
}

#[tokio::test(start_paused = true)]
async fn a_held_state_is_flushed_when_the_run_ends() {
    let n = notifier(&[A]).await;
    tell(&n, A, "saves", "syncing");
    tell(&n, A, "saves", "synced");
    assert_eq!(seen(&n, A, "saves").1.as_deref(), Some("synced"));
    // No time passes: the run's end sends what is held, to that run, and forgets the run.
    n.ended(A);
    assert!(n.runs().get(&A).is_none());
    let sent = n.sent.lock().unwrap();
    let told: Vec<_> = sent
        .iter()
        .map(|(token, notice)| (token.clone(), notice.state.as_str()))
        .collect();
    let token = Token::new(format!("token-{A}"));
    assert_eq!(told, vec![(token.clone(), "syncing"), (token, "synced")]);
}

#[tokio::test(start_paused = true)]
async fn runs_and_datasets_do_not_throttle_each_other() {
    let n = notifier(&[A, B]).await;
    tell(&n, A, "saves", "syncing");
    // Another dataset of the same run, and the same dataset of another run, go at once.
    tell(&n, A, "config", "syncing");
    tell(&n, B, "saves", "syncing");
    for (game, dataset) in [(A, "saves"), (A, "config"), (B, "saves")] {
        let (sent, held) = seen(&n, game, dataset);
        assert!(sent.is_some() && held.is_none(), "{game} {dataset}");
    }
    // Throttling A's saves leaves the others free.
    tell(&n, A, "saves", "synced");
    tell(&n, A, "config", "synced");
    tell(&n, B, "saves", "synced");
    for (game, dataset) in [(A, "saves"), (A, "config"), (B, "saves")] {
        assert_eq!(seen(&n, game, dataset).1.as_deref(), Some("synced"));
    }
    n.ended(A);
    assert_eq!(seen(&n, B, "saves").1.as_deref(), Some("synced"));
}

#[tokio::test(start_paused = true)]
async fn what_a_connection_is_told_on_arrival_counts_as_a_send_of_the_dataset() {
    let n = notifier(&[A]).await;
    // Nothing yet: no state, nothing to tell.
    assert!(n.opening(A).is_empty());
    tell(&n, A, "saves", "syncing");
    tokio::time::advance(Duration::from_secs(5)).await;
    let before = seen(&n, A, "saves").0;

    // Told now: not `synced`, and it takes the dataset's second.
    assert_eq!(n.opening(A).len(), 1);
    let after = seen(&n, A, "saves").0;
    assert!(after > before);
    tell(&n, A, "saves", "synced");
    assert_eq!(seen(&n, A, "saves").1.as_deref(), Some("synced"));

    // The newest state is what a later arrival is told, and a `synced` one is not told.
    assert!(n.opening(A).is_empty());
    assert!(n.opening(B).is_empty());
}
