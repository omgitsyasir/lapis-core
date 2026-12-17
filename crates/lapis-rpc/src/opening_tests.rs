//! What a connection is told on arrival comes right after its `hello` answer, before any
//! notification sent to the run, and only to that connection.

use uuid::Uuid;

use crate::test_support::{Client, game, name, token};
use crate::types::SyncStateChangedNotice;
use crate::{
    Admitted, ClientMessage, HandlerFuture, Notification, Refusal, Reply, RunHandler, Token, bind,
};

#[derive(Debug)]
struct Opening;

fn syncing(dataset: &str) -> Notification {
    Notification::SyncStateChanged(SyncStateChangedNotice {
        state: "syncing".into(),
        dataset: Some(dataset.into()),
        remote: None,
        code: None,
    })
}

impl RunHandler for Opening {
    fn hello<'a>(&'a self, _token: &'a Token) -> HandlerFuture<'a, Option<Admitted>> {
        let admitted = Admitted {
            game_id: game(1),
            platform: None,
        };
        Box::pin(async move { Some(admitted) })
    }

    fn opening(&self, _game_id: Uuid, _token: &Token) -> Vec<Notification> {
        vec![syncing("saves"), syncing("library")]
    }

    fn handle<'a>(
        &'a self,
        _game_id: Uuid,
        _token: &'a Token,
        _message: ClientMessage,
    ) -> HandlerFuture<'a, Result<Reply, Refusal>> {
        Box::pin(async { Ok(Reply::Empty) })
    }
}

#[tokio::test]
async fn the_opening_notifications_follow_the_hello_answer_and_go_to_that_connection_only() {
    let bound = bind(&name()).await.unwrap();
    let endpoint = bound.endpoint().to_owned();
    let server = bound.serve(std::sync::Arc::new(Opening));

    let mut first = Client::connect(&endpoint).await;
    let answer = first.ask(&Client::hello_line(1)).await;
    assert_eq!(answer["result"]["protocolMinor"], 4, "{answer}");
    let datasets = [first.receive().await, first.receive().await];
    let datasets = datasets.map(|told| told.unwrap()["params"]["dataset"].clone());
    assert_eq!(datasets, ["saves", "library"]);

    // A later connection is told its own opening; the first one hears only what is sent to
    // the run, and not that opening again.
    let mut second = Client::connect(&endpoint).await;
    server.notify(&token(1), &Notification::Resumed);
    let answer = second.ask(&Client::hello_line(1)).await;
    assert!(answer["result"].is_object(), "{answer}");
    let told = [second.receive().await, second.receive().await];
    assert_eq!(told[0].as_ref().unwrap()["params"]["dataset"], "saves");
    assert_eq!(told[1].as_ref().unwrap()["params"]["dataset"], "library");

    let next = first.receive().await.unwrap();
    assert_eq!(next["method"], "resumed", "{next}");
    server.shutdown().await;
}

/// A handler whose snapshot is taken after a hook has told the run something: the change that
/// happens between the connection being subscribed and the snapshot.
#[derive(Debug)]
struct Racing {
    server: std::sync::Arc<std::sync::OnceLock<std::sync::Arc<crate::IpcServer>>>,
    in_the_window: Vec<Notification>,
    snapshot: Vec<Notification>,
}

impl RunHandler for Racing {
    fn hello<'a>(&'a self, _token: &'a Token) -> HandlerFuture<'a, Option<Admitted>> {
        let admitted = Admitted {
            game_id: game(1),
            platform: None,
        };
        Box::pin(async move { Some(admitted) })
    }

    fn opening(&self, _game_id: Uuid, token: &Token) -> Vec<Notification> {
        if let Some(server) = self.server.get() {
            self.in_the_window
                .iter()
                .for_each(|told| server.notify(token, told));
        }
        self.snapshot.clone()
    }

    fn handle<'a>(
        &'a self,
        _game_id: Uuid,
        _token: &'a Token,
        _message: ClientMessage,
    ) -> HandlerFuture<'a, Result<Reply, Refusal>> {
        Box::pin(async { Ok(Reply::Empty) })
    }
}

/// The states a connection is told, from its first line after `hello` up to a marker.
async fn told_until_marker(
    in_the_window: Vec<Notification>,
    snapshot: Vec<Notification>,
) -> Vec<String> {
    let bound = bind(&name()).await.unwrap();
    let endpoint = bound.endpoint().to_owned();
    let slot = std::sync::Arc::default();
    let handler = Racing {
        server: std::sync::Arc::clone(&slot),
        in_the_window,
        snapshot,
    };
    let server = std::sync::Arc::new(bound.serve(std::sync::Arc::new(handler)));
    let _ = slot.set(std::sync::Arc::clone(&server));

    let mut client = Client::connect(&endpoint).await;
    let answer = client.ask(&Client::hello_line(1)).await;
    assert!(answer["result"].is_object(), "{answer}");
    // Whatever was held is out before anything sent now: the marker closes the list.
    server.notify(&token(1), &Notification::Resumed);
    let mut told = Vec::new();
    while let Some(line) = client.receive().await {
        if line["method"] == "resumed" {
            break;
        }
        let sync = line["method"] == "syncStateChanged";
        let said = if sync {
            &line["params"]["state"]
        } else {
            &line["method"]
        };
        told.push(said.as_str().unwrap().to_owned());
    }
    server.shutdown().await;
    told
}

fn notice(state: &str) -> Notification {
    let Notification::SyncStateChanged(mut notice) = syncing("saves") else {
        unreachable!()
    };
    notice.state = state.into();
    Notification::SyncStateChanged(notice)
}

#[tokio::test]
async fn a_change_between_subscribing_and_the_snapshot_arrives_once_and_after_the_snapshot() {
    let told = told_until_marker(vec![notice("synced")], vec![notice("syncing")]).await;
    assert_eq!(told, ["syncing", "synced"]);
}

#[tokio::test]
async fn an_event_equal_to_the_snapshot_is_dropped() {
    let told = told_until_marker(vec![notice("syncing")], vec![notice("syncing")]).await;
    assert_eq!(told, ["syncing"]);
    let told = told_until_marker(
        vec![notice("syncing"), notice("synced")],
        vec![notice("syncing")],
    )
    .await;
    assert_eq!(told, ["syncing", "synced"]);
}

#[tokio::test]
async fn other_notifications_in_the_window_are_kept_in_order_after_the_snapshot() {
    let told = told_until_marker(vec![Notification::Suspended], vec![notice("error")]).await;
    assert_eq!(told, ["error", "suspended"]);
}
