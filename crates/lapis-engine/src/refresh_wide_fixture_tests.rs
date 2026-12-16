//! `protocol/v1/fixtures/rules/too-wide.json` is the published copy of the too-wide list: it
//! must say exactly what the engine does.

use lapis_domain::SavePathRule;
use serde_json::Value;

use super::{TOO_WIDE, too_wide};
use crate::wide_anchor::{WINDOWS, XDG, anchor_folder};

const FIXTURE: &str = include_str!("../../../protocol/v1/fixtures/rules/too-wide.json");

fn fixture() -> Value {
    serde_json::from_str(FIXTURE).expect("too-wide.json is JSON")
}

fn strings(value: &Value) -> Vec<String> {
    let items = value.as_array().expect("an array");
    items
        .iter()
        .map(|s| s.as_str().expect("a string").to_owned())
        .collect()
}

#[test]
fn the_published_folders_are_the_engine_s() {
    let published = strings(&fixture()["folders"]);
    let engine: Vec<String> = TOO_WIDE.iter().map(|s| (*s).to_owned()).collect();
    assert_eq!(published, engine);
}

#[test]
fn the_published_anchors_are_the_engine_s() {
    let fixture = fixture();
    let windows = fixture["windowsAnchors"].as_object().expect("an object");
    assert_eq!(windows.len(), WINDOWS.len());
    for (name, folder) in WINDOWS {
        assert_eq!(windows[*name], *folder, "{name}");
        assert_eq!(anchor_folder(&format!("%{name}%")), *folder, "{name}");
    }
    let unix = fixture["unixAnchors"].as_object().expect("an object");
    assert_eq!(unix.len(), XDG.len() + 2);
    for (name, folder) in XDG {
        assert_eq!(unix[&format!("${name}")], *folder, "{name}");
    }
    for (anchor, folder) in unix {
        assert_eq!(
            anchor_folder(anchor),
            folder.as_str().expect("a string"),
            "{anchor}"
        );
    }
}

#[test]
fn every_published_case_is_judged_as_the_engine_judges_it() {
    let fixture = fixture();
    let cases = fixture["cases"].as_array().expect("an array");
    assert!(!cases.is_empty());
    for case in cases {
        let path = case["path"].as_str().expect("a path");
        let mut rule = SavePathRule::file(path, vec![]);
        rule.working_dir = case["workingDir"].as_str().map(Into::into);
        if let Some(include) = case.get("include") {
            rule.include = strings(include);
        }
        let expected = case["tooWide"].as_bool().expect("tooWide");
        assert_eq!(too_wide(&rule), expected, "{case}");
    }
}
