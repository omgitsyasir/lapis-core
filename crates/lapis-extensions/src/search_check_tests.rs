use serde_json::{Value, json};

use super::*;

fn items(list: Value) -> Items {
    list.as_array()
        .unwrap()
        .iter()
        .map(|item| item.as_object().unwrap().clone())
        .collect()
}

fn candidates(list: Value, limit: u32) -> Vec<SearchCandidate> {
    sanitize_candidates(items(list), "steam", limit)
}

fn game(id: u64) -> Value {
    json!({"canonicalId": format!("steam:{id}"), "title": format!("Game {id}")})
}

#[test]
fn a_candidate_keeps_what_is_valid() {
    let read = candidates(
        json!([{
            "canonicalId": "steam:70", "title": "  Half-Life ", "releaseYear": 1998,
            "tags": ["FPS", "  ", 7, " Classic "], "shortDescription": " Gordon ",
            "artwork": {"capsuleUrl": "https://a/c.png", "heroUrl": "HTTP://a/h.png"},
            "unknown": true,
        }]),
        10,
    );
    assert_eq!(read.len(), 1);
    let one = &read[0];
    assert_eq!(one.canonical_id.to_string(), "steam:70");
    assert_eq!(one.title, "Half-Life");
    assert_eq!(one.release_year, Some(1998));
    assert_eq!(one.tags, ["FPS", "Classic"]);
    assert_eq!(one.short_description.as_deref(), Some("Gordon"));
    assert_eq!(one.artwork.capsule_url.as_deref(), Some("https://a/c.png"));
    assert_eq!(one.artwork.hero_url.as_deref(), Some("HTTP://a/h.png"));
    assert_eq!(one.artwork.cover_url, None);
}

#[test]
fn a_bad_id_or_another_namespace_or_no_title_drops_the_candidate() {
    let read = candidates(
        json!([
            {"canonicalId": "nonsense", "title": "A"},
            {"canonicalId": 7, "title": "B"},
            {"canonicalId": "gog:5", "title": "C"},
            {"canonicalId": "steam:1", "title": "   "},
            {"canonicalId": "steam:2"},
            {"title": "D"},
            game(3),
        ]),
        10,
    );
    assert_eq!(read.len(), 1);
    assert_eq!(read[0].title, "Game 3");
}

#[test]
fn a_repeated_id_keeps_the_first_and_the_count_is_capped() {
    let repeated = candidates(
        json!([
            {"canonicalId": "steam:1", "title": "First"},
            {"canonicalId": "steam:1", "title": "Second"},
            game(2),
        ]),
        10,
    );
    assert_eq!(repeated.len(), 2);
    assert_eq!(repeated[0].title, "First");

    let many: Vec<Value> = (1..=150).map(game).collect();
    assert_eq!(candidates(json!(many), 3).len(), 3);
    assert_eq!(candidates(json!(many), 50).len(), 50);
    assert_eq!(candidates(json!(many), u32::MAX).len(), 100);
}

#[test]
fn texts_are_cut_on_a_character_boundary() {
    let read = candidates(
        json!([{
            "canonicalId": "steam:1", "title": "é".repeat(300),
            "shortDescription": "ü".repeat(2000),
            "tags": ["ß".repeat(100)],
        }]),
        10,
    );
    assert_eq!(read[0].title.chars().count(), 256);
    assert_eq!(
        read[0].short_description.as_ref().unwrap().chars().count(),
        1024
    );
    assert_eq!(read[0].tags[0].chars().count(), 64);
}

#[test]
fn at_most_32_tags_and_a_short_description_that_is_empty_is_none() {
    let tags: Vec<String> = (0..40).map(|n| format!("t{n}")).collect();
    let read = candidates(
        json!([{"canonicalId": "steam:1", "title": "A", "tags": tags, "shortDescription": " "}]),
        10,
    );
    assert_eq!(read[0].tags.len(), 32);
    assert_eq!(read[0].short_description, None);
}

#[test]
fn a_year_outside_1900_to_2200_is_dropped() {
    for (year, kept) in [
        (1899, None),
        (1900, Some(1900)),
        (2200, Some(2200)),
        (2201, None),
    ] {
        let read = candidates(
            json!([{"canonicalId": "steam:1", "title": "A", "releaseYear": year}]),
            10,
        );
        assert_eq!(read[0].release_year, kept, "{year}");
    }
    let read = candidates(
        json!([{"canonicalId": "steam:1", "title": "A", "releaseYear": "1999"}]),
        10,
    );
    assert_eq!(read[0].release_year, None);
}

#[test]
fn a_bad_address_is_removed_and_the_candidate_kept() {
    let long = format!("https://a/{}", "x".repeat(2048));
    let exact = format!("https://a/{}", "x".repeat(2048 - 10));
    let read = candidates(
        json!([{
            "canonicalId": "steam:1", "title": "A",
            "artwork": {
                "capsuleUrl": "ftp://a/c.png",
                "coverUrl": "https://a/\u{7}x",
                "headerUrl": long,
                "heroUrl": exact,
            },
        }]),
        10,
    );
    assert_eq!(read.len(), 1);
    let art = &read[0].artwork;
    assert_eq!(
        (&art.capsule_url, &art.cover_url, &art.header_url),
        (&None, &None, &None)
    );
    assert_eq!(art.hero_url.as_deref(), Some(exact.as_str()));
    let odd = candidates(
        json!([{"canonicalId": "steam:1", "title": "A", "artwork": {"coverUrl": "javascript:1", "heroUrl": 7}}]),
        10,
    );
    assert_eq!(odd[0].artwork, CandidateArtwork::default());
}

fn groups(list: Value) -> Vec<TagGroup> {
    sanitize_groups(items(list))
}

fn tag(id: &str) -> Value {
    json!({"id": id, "name": id})
}

#[test]
fn a_group_keeps_what_is_valid() {
    let read = groups(json!([{
        "id": "moods", "title": " Moods ", "kind": "mood",
        "tags": [
            {"id": "cozy", "name": " Cozy ", "gameCount": 12, "artUrls": [
                "https://a/1", "ftp://a/2", "https://a/\n3", "https://a/4", "https://a/5",
                "https://a/6", "https://a/7"]},
            {"id": "bad id", "name": "Bad"},
            {"id": "x", "name": " "},
            {"id": "y"},
            "nope",
        ],
    }]));
    assert_eq!(read.len(), 1);
    assert_eq!(
        (read[0].id.as_str(), read[0].title.as_str()),
        ("moods", "Moods")
    );
    assert_eq!(read[0].kind, TagKind::Mood);
    assert_eq!(read[0].tags.len(), 1);
    let cozy = &read[0].tags[0];
    assert_eq!((cozy.name.as_str(), cozy.game_count), ("Cozy", Some(12)));
    assert_eq!(
        cozy.art_urls,
        ["https://a/1", "https://a/4", "https://a/5", "https://a/6"]
    );
}

#[test]
fn an_unknown_kind_reads_as_other_and_bad_groups_are_dropped() {
    let read = groups(json!([
        {"id": "a", "title": "A", "kind": "platform", "tags": [tag("t")]},
        {"id": "b", "title": "B", "tags": [tag("t")]},
        {"id": "c", "title": "C", "kind": "genre", "tags": [tag("t")]},
        {"id": "bad id", "title": "D", "tags": [tag("t")]},
        {"id": "e", "title": "  ", "tags": [tag("t")]},
        {"id": "f", "title": "F", "tags": [{"id": "!", "name": "n"}]},
        {"id": "g", "title": "G", "tags": []},
        {"id": "h", "title": "H"},
        {"title": "I", "tags": [tag("t")]},
    ]));
    let found: Vec<_> = read.iter().map(|g| (g.id.as_str(), g.kind)).collect();
    assert_eq!(
        found,
        [
            ("a", TagKind::Other),
            ("b", TagKind::Other),
            ("c", TagKind::Genre)
        ]
    );
}

#[test]
fn ids_names_and_titles_are_checked_and_cut() {
    assert!(is_tag_id("a.B_c:d-1"));
    assert!(!is_tag_id("a b"));
    assert!(!is_tag_id("a/b"));
    assert!(is_tag_id("a.B:c-1"));
    assert!(is_tag_id(&"a".repeat(128)));
    assert!(!is_tag_id(&"a".repeat(129)));
    assert!(!is_tag_id(""));
    let read = groups(json!([{
        "id": "g", "title": "é".repeat(200), "tags": [{"id": "t", "name": "ü".repeat(200)}],
    }]));
    assert_eq!(read[0].title.chars().count(), 128);
    assert_eq!(read[0].tags[0].name.chars().count(), 128);
}

#[test]
fn groups_are_capped_at_64_and_tags_at_500_in_all() {
    let many: Vec<Value> = (0..70)
        .map(|n| json!({"id": format!("g{n}"), "title": "G", "tags": [tag("t")]}))
        .collect();
    assert_eq!(groups(json!(many)).len(), 64);

    let big = |name: &str, count: usize| {
        let tags: Vec<Value> = (0..count).map(|n| tag(&format!("{name}{n}"))).collect();
        json!({"id": name, "title": name, "tags": tags})
    };
    let read = groups(json!([big("a", 300), big("b", 300), big("c", 5)]));
    let counts: Vec<_> = read.iter().map(|g| g.tags.len()).collect();
    assert_eq!(
        counts,
        [300, 200],
        "later tags and emptied groups are dropped"
    );
}
