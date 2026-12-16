use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use super::*;
use crate::test_support::Bed;

fn put(path: &Path, bytes: usize) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, vec![b'x'; bytes]).unwrap();
}

/// False where this user may not make links.
fn link(to: &Path, at: &Path) -> bool {
    #[cfg(unix)]
    let made = std::os::unix::fs::symlink(to, at);
    #[cfg(windows)]
    let made = std::os::windows::fs::symlink_file(to, at);
    made.is_ok()
}

#[test]
fn tree_size_counts_files_and_skips_links() {
    let dir = tempfile::tempdir().unwrap();
    put(&dir.path().join("a/one"), 10);
    put(&dir.path().join("a/b/two"), 20);
    put(&dir.path().join("outside/big"), 1000);
    let never = AtomicBool::new(false);
    assert_eq!(tree_size(&dir.path().join("a"), &never), Some((30, 2)));

    // A link to a file and one to a folder add nothing.
    let linked = link(&dir.path().join("outside/big"), &dir.path().join("a/link"));
    #[cfg(unix)]
    let _ = std::os::unix::fs::symlink(dir.path().join("outside"), dir.path().join("a/dir"));
    #[cfg(windows)]
    let _ = std::os::windows::fs::symlink_dir(dir.path().join("outside"), dir.path().join("a/dir"));
    assert!(linked || cfg!(windows), "links can be made here");
    assert_eq!(tree_size(&dir.path().join("a"), &never), Some((30, 2)));
    // A file is its own size; a link as the root is nothing.
    assert_eq!(tree_size(&dir.path().join("a/one"), &never), Some((10, 1)));
    if linked {
        assert_eq!(tree_size(&dir.path().join("a/link"), &never), Some((0, 0)));
    }
}

#[test]
fn tree_size_stops_when_asked() {
    let dir = tempfile::tempdir().unwrap();
    put(&dir.path().join("a/one"), 10);
    let stop = AtomicBool::new(false);
    stop.store(true, Ordering::Relaxed);
    assert_eq!(tree_size(dir.path(), &stop), None);
}

#[test]
fn a_missing_root_is_empty() {
    let dir = tempfile::tempdir().unwrap();
    let never = AtomicBool::new(false);
    assert_eq!(tree_size(&dir.path().join("nope"), &never), Some((0, 0)));
}

#[tokio::test]
async fn measure_puts_each_folder_in_its_category() {
    let bed = Bed::new();
    bed.game(1);
    let (engine, _) = bed.open().await;
    let data = bed.path("data");
    let base = measure(&engine.shared()).unwrap().categories;
    // The game: 2 + 6 + 10 bytes, its overlay folder, and the processed executables.
    put(&bed.path("games/1/.lapis-vanilla/orig"), 4);
    put(&data.join("exe-cache/a.exe"), 100);
    // Snapshots: the profile file of the game (8 bytes) and the three folders.
    put(&data.join("save-snapshots/x"), 5);
    put(&data.join("blobs/ab/cd"), 6);
    put(&data.join("config-sessions/s"), 7);
    put(&data.join("extension-data/e/f"), 2);
    put(&data.join("media/m/x"), 30);
    put(&data.join("cache/c"), 40);

    let after = measure(&engine.shared()).unwrap().categories;

    // The game's 18 bytes were there before; the rest came since.
    assert_eq!(
        base.games,
        StorageCategory {
            bytes: 18,
            items: 1
        }
    );
    assert_eq!(
        after.games,
        StorageCategory {
            bytes: 122,
            items: 1
        }
    );
    assert_eq!(after.snapshots.bytes - base.snapshots.bytes, 5 + 6 + 7);
    assert_eq!(after.extensions.bytes - base.extensions.bytes, 2);
    assert_eq!(
        after.media,
        StorageCategory {
            bytes: 30,
            items: 1
        }
    );
    assert_eq!(after.transfers, StorageCategory::default());
    assert_eq!(after.library.bytes - base.library.bytes, 40);
    // records.db is in the library row, and only there.
    let database = fs::metadata(data.join("records.db")).unwrap().len();
    assert!(base.library.bytes >= database);
    assert_eq!(after.library.items, 1);
    engine.shutdown().await;
}

#[tokio::test]
async fn an_install_dir_two_games_share_is_counted_once() {
    let bed = Bed::new();
    bed.game(1);
    let shared = bed.path("games/1");
    let other = bed.seed(2, |game| game.install_dir = Some(shared.clone()));
    // The second seed wrote its own files into games/2 as well; the folder is games/1's.
    assert!(!other.is_nil());
    let (engine, _) = bed.open().await;
    let before = measure(&engine.shared()).unwrap().categories.games;
    assert_eq!(before.bytes, 18);
    assert_eq!(before.items, 2);
    engine.shutdown().await;
}
