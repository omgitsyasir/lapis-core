//! Talks to the real PCGamingWiki. Run by hand: `cargo test -p lapis-engine -- --ignored`.

use super::pcgw_parse::{parse_entries, parse_page};
use super::wiki::{CargoQuery, WikiClient};
use super::wiki_http::HttpWiki;

#[test]
#[ignore = "needs the network"]
fn a_well_known_app_id_and_title_find_their_pages() {
    let wiki = HttpWiki::new();
    // Steam AppID 70 is Half-Life.
    let body = wiki.cargo_query(&CargoQuery::BySteamAppId(70)).unwrap();
    assert_eq!(parse_page(&body).unwrap().as_deref(), Some("Half-Life"));
    let body = wiki
        .cargo_query(&CargoQuery::ByTitle("Celeste".into()))
        .unwrap();
    assert_eq!(parse_page(&body).unwrap().as_deref(), Some("Celeste"));
    let text = wiki.page_wikitext("Celeste").unwrap();
    assert!(!parse_entries(&text).unwrap().is_empty());
    let none = wiki
        .cargo_query(&CargoQuery::BySteamAppId(999_999_999))
        .unwrap();
    assert_eq!(parse_page(&none).unwrap(), None);
}
