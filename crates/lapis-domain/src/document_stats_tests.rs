use super::*;

fn game(i: usize, seconds: u64) -> StatsGame {
    StatsGame {
        canonical_id: format!("provider:{i:04}-{}", "i".repeat(100)),
        name: "N".repeat(96),
        seconds,
        last_played_ms: Some(1_700_000_000_000),
        achievements: Some(AchievementCounts {
            unlocked: 3,
            total: 50,
        }),
        rare: (0..5)
            .map(|j| RareUnlock {
                id: format!("ACH_{j}_{}", "r".repeat(100)),
                name: "R".repeat(64),
                percent: 1.5,
            })
            .collect(),
    }
}

fn big(count: usize) -> StatsPayload {
    let mut doc = StatsPayload::empty(Hlc::new(1_700_000_000_000, 0), 1_700_000_000_000);
    doc.games = (0..count).map(|i| game(i, (i as u64 + 1) * 100)).collect();
    doc.total_seconds = doc.games.iter().map(|g| g.seconds).sum();
    doc.recent = doc
        .games
        .iter()
        .take(10)
        .map(|g| g.canonical_id.clone())
        .collect();
    doc
}

fn size(doc: &StatsPayload) -> usize {
    doc.to_payload().unwrap().len()
}

#[test]
fn trim_to() {
    let mut doc = big(200);
    assert!(size(&doc) > MAX_DOCUMENT_PAYLOAD_BYTES);
    let total = doc.total_seconds;
    doc.sort_games();
    let full = doc.clone();
    let before: Vec<String> = doc.games.iter().map(|g| g.canonical_id.clone()).collect();
    let dropped = doc.trim_to(MAX_DOCUMENT_PAYLOAD_BYTES).unwrap();
    assert!(dropped > 0);
    assert!(size(&doc) <= MAX_DOCUMENT_PAYLOAD_BYTES);
    // The least played went, in order; the rest stays in place.
    let kept: Vec<String> = doc.games.iter().map(|g| g.canonical_id.clone()).collect();
    assert_eq!(kept, before[..before.len() - dropped]);
    assert_eq!(doc.games.len(), 200 - dropped);
    // One game fewer would not have been needed: the budget is used.
    let mut one_more = full;
    one_more.games.truncate(doc.games.len() + 1);
    assert!(size(&one_more) > MAX_DOCUMENT_PAYLOAD_BYTES);
    assert_eq!(doc.total_seconds, total);
    assert!(doc.games.iter().all(|g| g.rare.len() <= MAX_STATS_RARE));
    assert!(doc.recent.len() <= MAX_STATS_RECENT);
    doc.check().unwrap();
}

#[test]
fn a_payload_within_the_budget_is_unchanged() {
    let mut sorted = big(3);
    sorted.sort_games();
    let mut doc = sorted.clone();
    assert_eq!(doc.trim_to_budget(), Ok(0));
    assert_eq!(doc, sorted);
    // Games out of order are put in order, nothing else changes.
    let mut unsorted = big(3);
    unsorted.trim_to_budget().unwrap();
    assert_eq!(unsorted, sorted);
}

#[test]
fn a_budget_nothing_fits_is_an_error() {
    let mut doc = big(2);
    assert!(matches!(
        doc.trim_to(10),
        Err(DocumentFormatError::TooLarge { .. })
    ));
}

#[test]
fn check_names_the_member_at_fault() {
    let mut doc = big(201);
    assert_eq!(doc.check(), Err(DocumentFormatError::at("/games")));
    doc.games.truncate(2);
    doc.recent = (0..11).map(|i| format!("p:{i}")).collect();
    assert_eq!(doc.check(), Err(DocumentFormatError::at("/recent")));
    doc.recent.clear();
    let extra = doc.games[0].rare[0].clone();
    doc.games[0].rare.push(extra);
    assert_eq!(doc.check(), Err(DocumentFormatError::at("/games/0/rare")));
    doc.games[0].rare.truncate(5);
    doc.games[1].name = "n".repeat(97);
    doc.games[1].rare[0].name = "n".repeat(65);
    doc.games[1].achievements = Some(AchievementCounts {
        unlocked: 9,
        total: 1,
    });
    assert_eq!(
        doc.check(),
        Err(DocumentFormatError::Invalid {
            paths: vec![
                "/games/1/name".into(),
                "/games/1/achievements".into(),
                "/games/1/rare/0".into()
            ]
        })
    );
}

#[test]
fn rare_is_left_out_when_empty_and_the_payload_round_trips() {
    let mut doc = big(1);
    doc.games[0].rare.clear();
    doc.games[0].achievements = None;
    doc.games[0].last_played_ms = None;
    let text = String::from_utf8(doc.to_payload().unwrap()).unwrap();
    assert!(!text.contains("rare") && !text.contains("achievements"));
    assert_eq!(StatsPayload::from_payload(text.as_bytes()).unwrap(), doc);
    let with_extra = text.replace("\"recent\"", "\"future\":1,\"recent\"");
    assert_eq!(
        StatsPayload::from_payload(with_extra.as_bytes()).unwrap(),
        doc
    );
}
