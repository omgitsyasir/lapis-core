//! Follows `mod` declarations from each crate root, so only files the compiler sees count.
//!
//! A `.rs` file no `mod` reaches is never built: its items and tests silently don't exist.
//! Every `mod` is followed whatever its `cfg`, so a file built only for tests or for one
//! platform still counts as reached.

use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};

use syn::{Expr, Item, Lit, Meta};

use crate::error::CheckError;
use crate::syntax::read_and_parse;

/// The roots of a crate's targets below `src`: `lib.rs`, `main.rs` and `bin/*.rs`.
pub fn roots(src: &Path) -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = ["lib.rs", "main.rs"]
        .iter()
        .map(|name| src.join(name))
        .filter(|path| path.is_file())
        .collect();
    if let Ok(entries) = std::fs::read_dir(src.join("bin")) {
        let mut bins: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
        bins.sort();
        for path in bins {
            if path.is_file() && path.extension().is_some_and(|ext| ext == "rs") {
                roots.push(path);
            } else if path.join("main.rs").is_file() {
                roots.push(path.join("main.rs"));
            }
        }
    }
    roots
}

/// Every file reached from `roots`, the roots included.
pub fn reached(roots: &[PathBuf]) -> Result<BTreeSet<PathBuf>, CheckError> {
    let mut seen = BTreeSet::new();
    for root in roots {
        let dir = parent(root);
        visit(root, &dir, &mut seen)?;
    }
    Ok(seen)
}

/// Reads `file`, whose child modules live in `mod_dir`, and follows its `mod` items.
fn visit(file: &Path, mod_dir: &Path, seen: &mut BTreeSet<PathBuf>) -> Result<(), CheckError> {
    if !seen.insert(normal(file)) {
        return Ok(());
    }
    let parsed = read_and_parse(file)?;
    follow(&parsed.items, &parent(file), mod_dir, seen)
}

/// `file_dir` is where `#[path]` is relative to; `mod_dir` where plain `mod x;` looks.
fn follow(
    items: &[Item],
    file_dir: &Path,
    mod_dir: &Path,
    seen: &mut BTreeSet<PathBuf>,
) -> Result<(), CheckError> {
    for item in items {
        let Item::Mod(module) = item else { continue };
        let name = module.ident.to_string();
        let path = path_attr(&module.attrs);
        match &module.content {
            Some((_, inner)) => {
                let dir = mod_dir.join(&name);
                let base = path.map(|path| file_dir.join(path)).unwrap_or(dir);
                follow(inner, &base, &base, seen)?;
            }
            None => {
                if let Some(path) = path {
                    // A `#[path]` file counts as a `mod.rs`: its children sit beside it.
                    let target = file_dir.join(path);
                    if target.is_file() {
                        let dir = parent(&target);
                        visit(&target, &dir, seen)?;
                    }
                } else if let Some(target) = child(mod_dir, &name) {
                    let dir = match target.file_name().is_some_and(|f| f == "mod.rs") {
                        true => parent(&target),
                        false => mod_dir.join(&name),
                    };
                    visit(&target, &dir, seen)?;
                }
            }
        }
    }
    Ok(())
}

/// `dir/name.rs`, else `dir/name/mod.rs`; none when neither exists (a `cfg` may hide it).
fn child(dir: &Path, name: &str) -> Option<PathBuf> {
    [
        dir.join(format!("{name}.rs")),
        dir.join(name).join("mod.rs"),
    ]
    .into_iter()
    .find(|path| path.is_file())
}

/// The value of `#[path = "..."]`, if the item has one.
fn path_attr(attrs: &[syn::Attribute]) -> Option<String> {
    attrs.iter().find_map(|attr| match &attr.meta {
        Meta::NameValue(pair) if pair.path.is_ident("path") => match &pair.value {
            Expr::Lit(lit) => match &lit.lit {
                Lit::Str(text) => Some(text.value()),
                _ => None,
            },
            _ => None,
        },
        _ => None,
    })
}

/// `path` with `.` and `..` folded away, so one file has one spelling.
pub fn normal(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

fn parent(path: &Path) -> PathBuf {
    path.parent().map(Path::to_path_buf).unwrap_or_default()
}

#[cfg(test)]
#[path = "reach_tests.rs"]
mod reach_tests;
