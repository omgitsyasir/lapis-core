//! Error, notice and diagnostic codes: dotted string literals with a known prefix.
//!
//! A literal is a code iff its prefix is in [`PREFIXES`], the rest is `[a-z][a-zA-Z_]*`, the rest
//! is not a file extension in [`EXTENSIONS`], and it does not initialise a `const`/`static`
//! whose name ends in one of [`KEY_SUFFIXES`] (those are settings keys). Literals under
//! `#[cfg(test)]` and inside attributes (doc comments, serde) are never looked at; literals
//! inside macro invocations are.

use std::collections::BTreeSet;

use proc_macro2::{TokenStream, TokenTree};
use syn::visit::{self, Visit};
use syn::{Attribute, Ident, ImplItem, Item, LitStr, Local, Macro, TraitItem};

use crate::syntax::is_cfg_test;

/// The code that is always expected, though it has no dotted prefix.
pub const INTERNAL: &str = "internal";

pub const PREFIXES: [&str; 43] = [
    "commit",
    "destination",
    "engine",
    "game",
    "transfer",
    "extension",
    "ipc",
    "saves",
    "launch",
    "store",
    "library",
    "media",
    "metadata",
    "overlay",
    "processor",
    "staging",
    "script",
    "sidecar",
    "uninstall",
    "install",
    "companion",
    "delivery",
    "finalize",
    "job",
    "playtime",
    "provider",
    "recovery",
    "tree",
    "version",
    "wiki",
    "rules",
    "achievements",
    "saveManifest",
    "sync",
    "remote",
    "settings",
    "run",
    "identity",
    "join",
    "document",
    "avatar",
    "friends",
    "invite",
];

pub const EXTENSIONS: [&str; 17] = [
    "exe", "sav", "dat", "ini", "dll", "so", "sh", "txt", "json", "png", "jpg", "jpeg", "db",
    "lock", "toml", "zip", "log",
];

pub const KEY_SUFFIXES: [&str; 2] = ["_KEY", "_PREFIX"];

/// Whether `value` looks like a code (rules (a) and (b) of the module docs).
pub fn is_code(value: &str) -> bool {
    let Some((prefix, rest)) = value.split_once('.') else {
        return false;
    };
    let mut chars = rest.chars();
    PREFIXES.contains(&prefix)
        && chars.next().is_some_and(|first| first.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_alphabetic() || c == '_')
        && !EXTENSIONS.contains(&rest)
}

fn is_key_name(ident: &Ident) -> bool {
    let name = ident.to_string();
    KEY_SUFFIXES.iter().any(|suffix| name.ends_with(suffix))
}

/// Adds every code in `file` to `out`.
pub fn collect(file: &syn::File, out: &mut BTreeSet<String>) {
    let mut visitor = Codes { out };
    visitor.visit_file(file);
}

#[derive(Debug)]
struct Codes<'a> {
    out: &'a mut BTreeSet<String>,
}

impl Codes<'_> {
    fn candidate(&mut self, value: String) {
        if is_code(&value) {
            self.out.insert(value);
        }
    }

    fn tokens(&mut self, tokens: TokenStream) {
        for tree in tokens {
            match tree {
                TokenTree::Group(group) => self.tokens(group.stream()),
                TokenTree::Literal(literal) => {
                    if let Ok(lit) = syn::parse_str::<LitStr>(&literal.to_string()) {
                        self.candidate(lit.value());
                    }
                }
                TokenTree::Ident(_) | TokenTree::Punct(_) => {}
            }
        }
    }
}

impl<'ast> Visit<'ast> for Codes<'_> {
    fn visit_attribute(&mut self, _: &'ast Attribute) {}

    fn visit_item(&mut self, item: &'ast Item) {
        let skip = match item {
            Item::Const(found) => is_cfg_test(&found.attrs) || is_key_name(&found.ident),
            Item::Static(found) => is_cfg_test(&found.attrs) || is_key_name(&found.ident),
            Item::Fn(found) => is_cfg_test(&found.attrs),
            Item::Impl(found) => is_cfg_test(&found.attrs),
            Item::Mod(found) => is_cfg_test(&found.attrs),
            Item::Struct(found) => is_cfg_test(&found.attrs),
            Item::Enum(found) => is_cfg_test(&found.attrs),
            Item::Trait(found) => is_cfg_test(&found.attrs),
            Item::Macro(found) => is_cfg_test(&found.attrs),
            Item::Use(found) => is_cfg_test(&found.attrs),
            _ => false,
        };
        if !skip {
            visit::visit_item(self, item);
        }
    }

    fn visit_impl_item(&mut self, item: &'ast ImplItem) {
        let skip = match item {
            ImplItem::Const(found) => is_cfg_test(&found.attrs) || is_key_name(&found.ident),
            ImplItem::Fn(found) => is_cfg_test(&found.attrs),
            ImplItem::Macro(found) => is_cfg_test(&found.attrs),
            _ => false,
        };
        if !skip {
            visit::visit_impl_item(self, item);
        }
    }

    fn visit_trait_item(&mut self, item: &'ast TraitItem) {
        let skip = match item {
            TraitItem::Const(found) => is_cfg_test(&found.attrs) || is_key_name(&found.ident),
            TraitItem::Fn(found) => is_cfg_test(&found.attrs),
            _ => false,
        };
        if !skip {
            visit::visit_trait_item(self, item);
        }
    }

    fn visit_local(&mut self, local: &'ast Local) {
        if !is_cfg_test(&local.attrs) {
            visit::visit_local(self, local);
        }
    }

    fn visit_lit_str(&mut self, lit: &'ast LitStr) {
        self.candidate(lit.value());
    }

    fn visit_macro(&mut self, mac: &'ast Macro) {
        self.tokens(mac.tokens.clone());
    }
}

#[cfg(test)]
#[path = "codes_tests.rs"]
mod codes_tests;
