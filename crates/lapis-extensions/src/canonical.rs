//! The bytes a publisher signs: one tab-separated field per line. `validate()` keeps line
//! breaks and tabs out of every value written here.

use lapis_domain::{ExtensionKind, ExtensionManifest};

/// The signed form of a valid manifest.
pub fn canonical_bytes(manifest: &ExtensionManifest) -> Vec<u8> {
    let mut out = String::from("lapis-ext-v1\n");
    let mut line = |fields: &[&str]| {
        out.push_str(&fields.join("\t"));
        out.push('\n');
    };

    line(&["id", &manifest.id]);
    line(&["version", &manifest.version]);
    line(&["kind", kind_name(manifest.kind)]);
    line(&["name", &manifest.display_name]);
    line(&[
        "publisher",
        manifest.publisher_key.as_deref().unwrap_or_default(),
    ]);

    for platform in sorted(manifest.platforms.iter().map(|p| p.to_lowercase())) {
        line(&["platform", &platform]);
    }
    for entry in sorted(manifest.entry_points.iter()) {
        line(&["entry", entry]);
    }
    let mut files: Vec<_> = manifest.files.iter().collect();
    files.sort_by(|a, b| a.path.cmp(&b.path));
    for file in files {
        let hash = file.blake3.to_ascii_lowercase();
        line(&["file", &file.size.to_string(), &hash, &file.path]);
    }

    // Written only when present, so older manifests keep the bytes they were signed with.
    for capability in sorted(manifest.provides.iter()) {
        line(&["provides", capability]);
    }
    for permission in sorted(manifest.permissions.iter().map(|p| p.name())) {
        line(&["permission", permission]);
    }
    let mut rules: Vec<_> = manifest.overlay.iter().flat_map(|o| &o.replace).collect();
    rules.sort_by(|a, b| a.target.cmp(&b.target));
    for rule in rules {
        line(&["replace", &rule.target, &rule.source]);
    }
    let added = manifest.overlay.iter().flat_map(|o| &o.add);
    for (path, source, beside) in sorted(added.map(|r| {
        let beside = r.beside.as_deref().unwrap_or_default();
        (r.path.as_str(), r.source.as_str(), beside)
    })) {
        line(&["add", path, source, beside]);
    }

    out.into_bytes()
}

fn sorted<T: Ord>(values: impl Iterator<Item = T>) -> Vec<T> {
    let mut values: Vec<T> = values.collect();
    values.sort();
    values
}

fn kind_name(kind: ExtensionKind) -> &'static str {
    match kind {
        ExtensionKind::Overlay => "overlay",
        ExtensionKind::Discover => "discover",
        ExtensionKind::ManifestSource => "manifestsource",
        ExtensionKind::Acquisition => "acquisition",
        ExtensionKind::SaveSync => "savesync",
        ExtensionKind::Preset => "preset",
        ExtensionKind::MetadataProvider => "metadataprovider",
        ExtensionKind::Companion => "companion",
    }
}

#[cfg(test)]
#[path = "canonical_tests.rs"]
mod tests;
