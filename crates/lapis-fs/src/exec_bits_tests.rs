use super::*;

#[test]
fn programs_qualify_by_name_and_magic() {
    let elf = b"\x7fELF";
    for name in ["game", "bin/run.sh", "g.x86_64", "G.AppImage", "tool.py"] {
        assert!(qualifies(name, elf), "{name}");
        assert!(qualifies(name, b"#!/b"), "{name}");
        assert!(!qualifies(name, b"MZ\0\0"), "{name}");
    }
    for name in ["lib.so", "lib.so.1", "a.dll", "a.exe", "a.dylib", "a.txt"] {
        assert!(!qualifies(name, elf), "{name}");
    }
}

#[cfg(unix)]
#[test]
fn sets_the_mode_on_programs_and_listed_files() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    for (name, bytes) in [
        ("game", b"\x7fELF"),
        ("lib.so", b"\x7fELF"),
        ("data", b"data"),
    ] {
        crate::test_support::put(dir.path(), name, bytes);
    }
    let changed = restore(dir.path(), &["data".to_owned()]).unwrap();
    assert_eq!(changed, ["data", "game"]);
    let mode = std::fs::metadata(dir.path().join("game"))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o755, 0o755);
}
