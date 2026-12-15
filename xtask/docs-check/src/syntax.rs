//! Parsing helpers shared by the enumerations.

use std::fs;
use std::path::Path;

use syn::punctuated::Punctuated;
use syn::{Attribute, Expr, Lit, Meta, Token};

use crate::error::CheckError;

pub fn parse_source(label: &str, source: &str) -> Result<syn::File, CheckError> {
    syn::parse_file(source).map_err(|error| CheckError::Parse {
        path: label.to_owned(),
        message: error.to_string(),
    })
}

pub fn read_and_parse(path: &Path) -> Result<syn::File, CheckError> {
    let source = fs::read_to_string(path).map_err(|source| CheckError::Read {
        path: path.to_path_buf(),
        source,
    })?;
    parse_source(&path.display().to_string(), &source)
}

/// True for `#[cfg(test)]` and for `all(..)`/`any(..)` predicates that name `test`.
pub fn is_cfg_test(attrs: &[Attribute]) -> bool {
    attrs.iter().any(|attr| {
        attr.path().is_ident("cfg")
            && attr
                .parse_args::<Meta>()
                .map(|meta| mentions_test(&meta))
                .unwrap_or(false)
    })
}

fn mentions_test(meta: &Meta) -> bool {
    match meta {
        Meta::Path(path) => path.is_ident("test"),
        Meta::List(list) if list.path.is_ident("all") || list.path.is_ident("any") => list
            .parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
            .map(|inner| inner.iter().any(mentions_test))
            .unwrap_or(false),
        _ => false,
    }
}

/// The string value of `key = "..."` inside the item's `#[serde(...)]` attributes.
pub fn serde_value(attrs: &[Attribute], key: &str) -> Option<String> {
    attrs
        .iter()
        .filter(|attr| attr.path().is_ident("serde"))
        .filter_map(|attr| {
            attr.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
                .ok()
        })
        .flatten()
        .find_map(|meta| match meta {
            Meta::NameValue(pair) if pair.path.is_ident(key) => match pair.value {
                Expr::Lit(expr) => match expr.lit {
                    Lit::Str(value) => Some(value.value()),
                    _ => None,
                },
                _ => None,
            },
            _ => None,
        })
}

/// `PascalCase` to `camelCase` the way serde does it: only the first char changes.
pub fn camel(name: &str) -> String {
    let mut chars = name.chars();
    match chars.next() {
        Some(first) => first.to_lowercase().chain(chars).collect(),
        None => String::new(),
    }
}

#[cfg(test)]
#[path = "syntax_tests.rs"]
mod syntax_tests;
