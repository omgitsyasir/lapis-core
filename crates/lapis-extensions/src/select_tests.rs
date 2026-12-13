use super::*;
use crate::test_support::at;

const ASSET: &str = "lapis-extension-windows.zip";

fn release(tag: &str, published: u32, assets: &[&str]) -> Release {
    Release {
        tag: tag.into(),
        draft: false,
        prerelease: false,
        published_at: at(published),
        assets: assets
            .iter()
            .map(|name| ReleaseAsset {
                name: (*name).into(),
                size: 1,
                api_url: String::new(),
                browser_url: String::new(),
            })
            .collect(),
    }
}

fn selector() -> Selector<'static> {
    Selector {
        tag: None,
        tag_prefix: None,
        asset_pattern: None,
        os: Os::Windows,
    }
}

fn chosen(selector: Selector<'_>, releases: &[Release]) -> String {
    match selector.select(releases) {
        Ok((release, asset)) => format!("{} {}", release.tag, asset.name),
        Err(e) => e.to_string(),
    }
}

#[test]
fn the_highest_version_wins_over_the_latest_publication() {
    let releases = [
        release("v1.10.0", 1, &[ASSET]),
        release("1.9.0", 9, &[ASSET]),
        release("nightly", 30, &[ASSET]),
        release("v2.0.0", 2, &["lapis-extension-linux.zip"]),
    ];
    assert_eq!(chosen(selector(), &releases), format!("v1.10.0 {ASSET}"));
}

#[test]
fn without_versions_the_latest_publication_wins() {
    let releases = [
        release("first", 1, &[ASSET]),
        release("second", 2, &[ASSET]),
    ];
    assert_eq!(chosen(selector(), &releases), format!("second {ASSET}"));
}

#[test]
fn drafts_and_prereleases_are_skipped_unless_a_prerelease_is_named() {
    let mut releases = [
        release("1.0.0", 1, &[ASSET]),
        release("2.0.0-rc.1", 2, &[ASSET]),
        release("3.0.0", 3, &[ASSET]),
    ];
    releases[1].prerelease = true;
    releases[2].draft = true;
    assert_eq!(chosen(selector(), &releases), format!("1.0.0 {ASSET}"));

    let named = Selector {
        tag: Some("2.0.0-rc.1"),
        ..selector()
    };
    assert_eq!(chosen(named, &releases), format!("2.0.0-rc.1 {ASSET}"));
    let draft = Selector {
        tag: Some("3.0.0"),
        ..selector()
    };
    assert!(draft.select(&releases).is_err());
}

#[test]
fn a_prefix_takes_only_its_own_versions() {
    let releases = [
        release("steam-1.0.0", 1, &[ASSET]),
        release("steam-deck-9.0.0", 2, &[ASSET]),
        release("steam-next", 3, &[ASSET]),
        release("epic-5.0.0", 4, &[ASSET]),
    ];
    let steam = Selector {
        tag_prefix: Some("steam-"),
        ..selector()
    };
    assert_eq!(chosen(steam, &releases), format!("steam-1.0.0 {ASSET}"));

    let outside = Selector {
        tag: Some("epic-5.0.0"),
        ..steam
    };
    assert!(outside.select(&releases).is_err());
    let unversioned = Selector {
        tag: Some("steam-next"),
        ..steam
    };
    assert_eq!(
        chosen(unversioned, &releases),
        format!("steam-next {ASSET}")
    );
}

#[test]
fn a_pattern_must_match_exactly_one_asset() {
    let releases = [release(
        "1.0.0",
        1,
        &["Steam-Windows.zip", "epic-windows.zip", "epic-linux.zip"],
    )];
    let with = |asset_pattern| Selector {
        asset_pattern: Some(asset_pattern),
        ..selector()
    };
    assert_eq!(
        chosen(with("steam-{platform}.zip"), &releases),
        "1.0.0 Steam-Windows.zip"
    );
    assert!(matches!(
        with("*-{platform}.zip").select(&releases),
        Err(ExtensionError::AssetAmbiguous(_))
    ));
    assert!(matches!(
        with("gog-*.zip").select(&releases),
        Err(ExtensionError::AssetNotFound(_))
    ));
}
