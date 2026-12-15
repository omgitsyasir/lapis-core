//! The public surfaces: engine methods, events, DTOs and IPC names.

use std::collections::BTreeSet;

use syn::{ImplItem, Item, ItemEnum, Type, Visibility};

use crate::error::CheckError;
use crate::syntax::{camel, is_cfg_test, serde_value};

/// Items of the file and of its non-test inline modules.
fn items(file_items: &[Item]) -> Vec<&Item> {
    let mut out = Vec::new();
    for item in file_items {
        if let Item::Mod(module) = item
            && !is_cfg_test(&module.attrs)
            && let Some((_, inner)) = &module.content
        {
            out.extend(items(inner));
        }
        out.push(item);
    }
    out
}

fn is_lapis_engine(ty: &Type) -> bool {
    match ty {
        Type::Path(path) => path
            .path
            .segments
            .last()
            .is_some_and(|segment| segment.ident == "LapisEngine"),
        _ => false,
    }
}

/// Every `pub fn` of an inherent `impl LapisEngine` (cfg twins collapse into one name).
pub fn engine_methods(file: &syn::File, out: &mut BTreeSet<String>) {
    for item in items(&file.items) {
        let Item::Impl(block) = item else { continue };
        if block.trait_.is_some() || is_cfg_test(&block.attrs) || !is_lapis_engine(&block.self_ty) {
            continue;
        }
        for member in &block.items {
            if let ImplItem::Fn(method) = member
                && matches!(method.vis, Visibility::Public(_))
                && !is_cfg_test(&method.attrs)
            {
                out.insert(method.sig.ident.to_string());
            }
        }
    }
}

fn find_enum<'a>(file: &'a syn::File, name: &str) -> Result<&'a ItemEnum, CheckError> {
    items(&file.items)
        .into_iter()
        .find_map(|item| match item {
            Item::Enum(found) if found.ident == name && !is_cfg_test(&found.attrs) => Some(found),
            _ => None,
        })
        .ok_or_else(|| CheckError::Unsupported(format!("enum {name} not found")))
}

/// The `type` tag of every `EngineEvent` variant, as serde writes it.
pub fn events(file: &syn::File) -> Result<BTreeSet<String>, CheckError> {
    let event = find_enum(file, "EngineEvent")?;
    match serde_value(&event.attrs, "rename_all").as_deref() {
        Some("camelCase") => {}
        other => {
            return Err(CheckError::Unsupported(format!(
                "EngineEvent has rename_all {other:?}; docs-check only knows \"camelCase\""
            )));
        }
    }
    Ok(event
        .variants
        .iter()
        .filter(|variant| !is_cfg_test(&variant.attrs))
        .map(|variant| {
            serde_value(&variant.attrs, "rename")
                .unwrap_or_else(|| camel(&variant.ident.to_string()))
        })
        .collect())
}

/// Every `pub struct` and `pub enum` of a DTO file.
pub fn dtos(file: &syn::File, out: &mut BTreeSet<String>) {
    for item in items(&file.items) {
        let (vis, attrs, ident) = match item {
            Item::Struct(found) => (&found.vis, &found.attrs, &found.ident),
            Item::Enum(found) => (&found.vis, &found.attrs, &found.ident),
            _ => continue,
        };
        if matches!(vis, Visibility::Public(_)) && !is_cfg_test(attrs) {
            out.insert(ident.to_string());
        }
    }
}

/// The wire names of the variants of `name`.
///
/// `lapis-ipc-types` names methods (`method.rs`) as the variant name with its first char
/// lower-cased (`SuspendRequest` is `suspendRequest`), through serde's `camelCase`; this mirrors
/// that.
pub fn wire_names(file: &syn::File, name: &str) -> Result<BTreeSet<String>, CheckError> {
    Ok(find_enum(file, name)?
        .variants
        .iter()
        .map(|variant| camel(&variant.ident.to_string()))
        .collect())
}

#[cfg(test)]
#[path = "surface_tests.rs"]
mod surface_tests;
