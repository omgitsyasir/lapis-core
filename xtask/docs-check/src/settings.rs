//! Settings keys: the specs of `lapis-domain/src/settings_keys.rs`.
//!
//! Every `const` item whose value is a call to `fixed(..)` or `prefix(..)` declares one; its
//! first argument is the key. A fixed key is documented as itself, a prefix as `<prefix>*`
//! (like `launch.run.*`).

use std::collections::BTreeSet;

use syn::{Expr, Item, Lit};

use crate::error::CheckError;

/// Where the registry is, from the repository root.
pub const REGISTRY: &str = "crates/lapis-domain/src/settings_keys.rs";

/// The documented names of the registry's keys. Fails if it declares none.
pub fn keys(file: &syn::File) -> Result<BTreeSet<String>, CheckError> {
    let mut out = BTreeSet::new();
    for item in &file.items {
        let Item::Const(found) = item else {
            continue;
        };
        if let Some(name) = spec_name(&found.expr) {
            out.insert(name);
        }
    }
    if out.is_empty() {
        return Err(CheckError::Unsupported(format!(
            "{REGISTRY} declares no settings key"
        )));
    }
    Ok(out)
}

fn spec_name(expr: &Expr) -> Option<String> {
    let Expr::Call(call) = expr else {
        return None;
    };
    let Expr::Path(func) = call.func.as_ref() else {
        return None;
    };
    let constructor = func.path.segments.last()?.ident.to_string();
    let Some(Expr::Lit(first)) = call.args.first() else {
        return None;
    };
    let Lit::Str(name) = &first.lit else {
        return None;
    };
    match constructor.as_str() {
        "fixed" => Some(name.value()),
        "prefix" => Some(format!("{}*", name.value())),
        _ => None,
    }
}

#[cfg(test)]
#[path = "settings_tests.rs"]
mod settings_tests;
