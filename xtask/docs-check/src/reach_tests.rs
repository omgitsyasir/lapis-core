use std::fs;
use std::path::Path;

use super::{normal, reached, roots};

fn put(root: &Path, name: &str, text: &str) {
    let path = root.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn names(src: &Path) -> Vec<String> {
    let found = reached(&roots(src)).unwrap();
    found
        .iter()
        .map(|path| {
            let rel = path.strip_prefix(normal(src)).unwrap();
            rel.to_string_lossy().replace('\\', "/")
        })
        .collect()
}

#[test]
fn every_way_a_file_is_declared_is_followed() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path();
    put(
        src,
        "lib.rs",
        "mod a;\nmod b;\n#[cfg(test)]\n#[path = \"a_tests.rs\"]\nmod tests;\nmod inline { mod deep; }\n",
    );
    put(src, "a.rs", "mod child;\n");
    put(src, "a/child.rs", "");
    put(src, "a_tests.rs", "");
    put(
        src,
        "b/mod.rs",
        "#[path = \"../renamed.rs\"]\nmod renamed;\nmod sub;\n",
    );
    put(src, "b/sub.rs", "");
    put(src, "renamed.rs", "");
    put(src, "inline/deep.rs", "");
    put(src, "bin/tool.rs", "mod helper;\n");
    put(src, "bin/helper.rs", "");
    put(src, "orphan.rs", "");
    put(src, "orphan_tests.rs", "");
    let mut got = names(src);
    got.sort();
    assert_eq!(
        got,
        [
            "a.rs",
            "a/child.rs",
            "a_tests.rs",
            "b/mod.rs",
            "b/sub.rs",
            "bin/helper.rs",
            "bin/tool.rs",
            "inline/deep.rs",
            "lib.rs",
            "renamed.rs",
        ]
    );
}

#[test]
fn a_mod_whose_file_is_missing_is_skipped() {
    let dir = tempfile::tempdir().unwrap();
    put(dir.path(), "main.rs", "#[cfg(windows)]\nmod gone;\n");
    assert_eq!(names(dir.path()), ["main.rs"]);
}

#[test]
fn dots_fold_away() {
    assert_eq!(normal(Path::new("a/./b/../c.rs")), Path::new("a/c.rs"));
}
