//! Deterministic scoring of executable candidates.

use std::collections::BTreeSet;

use lapis_domain::ExeCandidate;

use crate::markers::normalize;
use crate::probe::pe_header::Subsystem;

const KEEP: usize = 16;

/// What the walk and the PE reader know about one executable.
#[derive(Debug, Clone)]
pub(crate) struct RankInput {
    pub path: String,
    pub size: u64,
    pub depth: usize,
    pub data_dir: bool,
    pub subsystem: Option<Subsystem>,
    pub product_name: Option<String>,
    pub file_version: Option<String>,
}

fn tokens(s: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut word = String::new();
    let mut prev_lower = false;
    for c in s.chars() {
        let boundary = !c.is_alphanumeric() || (c.is_uppercase() && prev_lower);
        if boundary && !word.is_empty() {
            out.insert(std::mem::take(&mut word));
        }
        if c.is_alphanumeric() {
            word.extend(c.to_lowercase());
        }
        prev_lower = c.is_lowercase();
    }
    if !word.is_empty() {
        out.insert(word);
    }
    out
}

fn similarity(name: &str, title: &str) -> (i32, &'static str) {
    let (n, t) = (normalize(name), normalize(title));
    if n.is_empty() || t.is_empty() {
        return (0, "");
    }
    if n == t {
        (50, "name-exact")
    } else if n.contains(&t) || t.contains(&n) {
        (30, "name-contains")
    } else {
        (0, "")
    }
}

fn jaccard_points(name: &str, title: &str) -> i32 {
    let (a, b) = (tokens(name), tokens(title));
    let union = a.union(&b).count();
    if union == 0 {
        return 0;
    }
    (20 * a.intersection(&b).count() / union) as i32
}

fn file_stem(path: &str) -> &str {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.rsplit_once('.').map_or(name, |(stem, _)| stem)
}

fn unreal_shipping(stem: &str) -> Option<&str> {
    let lower = stem.to_ascii_lowercase();
    ["-win64-shipping", "-win32-shipping", "-wingdk-shipping"]
        .iter()
        .find(|s| lower.ends_with(*s))
        .map(|s| &stem[..stem.len() - s.len()])
}

fn in_unreal_binaries(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    ["binaries/win64/", "binaries/win32/"]
        .iter()
        .any(|m| lower.starts_with(m) || lower.contains(&format!("/{m}")))
}

fn is_launcher(stem: &str) -> bool {
    stem.to_ascii_lowercase().contains("launcher")
}

struct Score {
    total: i32,
    reasons: Vec<String>,
}

impl Score {
    fn add(&mut self, code: &str, points: i32) {
        if points != 0 {
            self.total += points;
            self.reasons.push(format!("{code} {points:+}"));
        }
    }
}

fn score(input: &RankInput, title: &str, penalise_launcher: bool) -> Score {
    let mut s = Score {
        total: 0,
        reasons: Vec::new(),
    };
    let stem = file_stem(&input.path);
    let shipping = unreal_shipping(stem);
    let name = shipping.unwrap_or(stem);
    let (points, code) = similarity(name, title);
    s.add(code, points);
    s.add("name-tokens", jaccard_points(name, title));
    if input.data_dir {
        s.add("unity-data", 40);
    }
    if shipping.is_some() && in_unreal_binaries(&input.path) {
        s.add("unreal-shipping", 45);
    } else if in_unreal_binaries(&input.path) {
        s.add("unreal-binaries", 10);
    }
    match input.subsystem {
        Some(Subsystem::Gui) => s.add("gui-subsystem", 10),
        Some(Subsystem::Console) => s.add("console-subsystem", -15),
        _ => {}
    }
    if let Some(product) = &input.product_name
        && similarity(product, title).0 > 0
    {
        s.add("product-name", 25);
    }
    if let Some(log) = (input.size >> 20).checked_ilog2() {
        s.add("size", log.min(10) as i32);
    }
    if !in_unreal_binaries(&input.path) {
        s.add("depth", -4 * input.depth as i32);
    }
    if penalise_launcher && is_launcher(stem) {
        s.add("launcher-helper", -25);
    }
    s
}

/// Scores and orders `inputs`, best first, keeping the top 16.
pub(crate) fn rank(inputs: Vec<RankInput>, title: &str) -> Vec<ExeCandidate> {
    let other_exists = inputs.iter().any(|i| !is_launcher(file_stem(&i.path)));
    let mut out: Vec<ExeCandidate> = inputs
        .into_iter()
        .map(|input| {
            let s = score(&input, title, other_exists);
            ExeCandidate {
                path: input.path,
                score: s.total,
                reasons: s.reasons,
                product_name: input.product_name,
                file_version: input.file_version,
                size_bytes: input.size,
            }
        })
        .collect();
    out.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.path.cmp(&b.path)));
    out.truncate(KEEP);
    out
}
