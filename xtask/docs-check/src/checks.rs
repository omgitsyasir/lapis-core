//! Gathers what each checked reference file must document.

use std::collections::BTreeSet;
use std::path::Path;

use crate::codes;
use crate::error::CheckError;
use crate::headings::Scope;
use crate::settings;
use crate::surface;
use crate::syntax::read_and_parse;
use crate::walk;

/// One comparison: a reference file, the headings it is judged by, and the expected names.
#[derive(Debug)]
pub struct Check {
    /// Path below `docs/reference/`.
    pub file: &'static str,
    /// A folder below `docs/reference/` whose `*.md` files are read along with `file`.
    pub dir: Option<&'static str>,
    pub scope: Scope<'static>,
    pub expected: BTreeSet<String>,
}

pub fn gather(root: &Path) -> Result<Vec<Check>, CheckError> {
    let engine = root.join("crates/lapis-engine/src");
    let crates = root.join("crates");
    let sources: Vec<_> = walk::sources(root)?
        .built
        .into_iter()
        .filter(|path| path.starts_with(&crates))
        .collect();

    let mut methods = BTreeSet::new();
    let mut dtos = BTreeSet::new();
    let mut codes = BTreeSet::from([codes::INTERNAL.to_owned()]);
    for path in &sources {
        let file = read_and_parse(path)?;
        codes::collect(&file, &mut codes);
        if path.starts_with(&engine) {
            surface::engine_methods(&file, &mut methods);
            if is_dto_file(&engine, path) {
                surface::dtos(&file, &mut dtos);
            }
        }
    }

    let events = surface::events(&read_and_parse(&engine.join("events.rs"))?)?;
    let methods_file = root.join("crates/lapis-ipc-types/src/method.rs");
    let protocol = read_and_parse(&methods_file)?;
    let ipc_methods = surface::wire_names(&protocol, "Method")?;
    let notifications = surface::wire_names(&protocol, "NotificationMethod")?;
    let settings_keys = settings::keys(&read_and_parse(&root.join(settings::REGISTRY))?)?;

    Ok(vec![
        check("engine-methods.md", Some("engine"), Scope::Any, methods),
        check("events.md", None, Scope::Any, events),
        check("dtos.md", None, Scope::Section("Engine DTOs"), dtos),
        check("errors.md", Some("errors"), Scope::Any, codes),
        check("ipc.md", None, Scope::Section("Methods"), ipc_methods),
        check(
            "ipc.md",
            None,
            Scope::Section("Notifications"),
            notifications,
        ),
        check(
            "store.md",
            None,
            Scope::Section("Settings keys"),
            settings_keys,
        ),
    ])
}

fn check(
    file: &'static str,
    dir: Option<&'static str>,
    scope: Scope<'static>,
    expected: BTreeSet<String>,
) -> Check {
    Check {
        file,
        dir,
        scope,
        expected,
    }
}

/// `dto.rs` and `*_dto.rs` directly in `lapis-engine/src`.
fn is_dto_file(engine: &Path, path: &Path) -> bool {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    path.parent() == Some(engine) && (name == "dto.rs" || name.ends_with("_dto.rs"))
}
