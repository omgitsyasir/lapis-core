use super::*;

fn id() -> Uuid {
    Uuid::parse_str("11111111-2222-3333-4444-555555555555").unwrap()
}

fn local(ext: &str, size: Option<u64>) -> Value {
    let mut value = json!({
        "kind": "local",
        "path": format!("{}/user/{}.{ext}", id(), "ab".repeat(32)),
    });
    if let Some(size) = size {
        value["sizeBytes"] = json!(size);
    }
    value
}

fn reference(media_type: &str) -> Value {
    json!({"blob": "ab".repeat(32), "sizeBytes": 7, "mediaType": media_type})
}

#[test]
fn a_local_override_round_trips_through_a_reference() {
    let original = local("png", Some(7));
    let mut value = original.clone();
    media_to_refs(&mut value);
    assert_eq!(value, reference("image/png"));
    media_from_refs(&id(), &mut value).unwrap();
    assert_eq!(value, original);
}

#[test]
fn lists_and_nested_overrides_convert() {
    let mut value = json!([{"full": local("webp", Some(7)), "thumb": null}]);
    media_to_refs(&mut value);
    assert_eq!(value[0]["full"], reference("image/webp"));
    media_from_refs(&id(), &mut value).unwrap();
    assert_eq!(value[0]["full"], local("webp", Some(7)));
}

#[test]
fn jpeg_travels_as_image_jpeg_and_returns_as_jpg() {
    let mut value = local("jpeg", Some(7));
    media_to_refs(&mut value);
    assert_eq!(value, reference("image/jpeg"));
    media_from_refs(&id(), &mut value).unwrap();
    assert_eq!(value, local("jpg", Some(7)));
}

#[test]
fn a_local_without_a_size_or_blob_name_is_left_alone() {
    let mut value = local("png", None);
    media_to_refs(&mut value);
    assert_eq!(value, local("png", None));

    let mut other = json!({"kind": "local", "path": "x/user/photo.png", "sizeBytes": 3});
    media_to_refs(&mut other);
    assert_eq!(other["kind"], "local");

    let mut remote = json!({"kind": "remote", "url": "https://a/b.png"});
    media_to_refs(&mut remote);
    assert_eq!(remote["kind"], "remote");
}

#[test]
fn bad_references_and_received_locals_are_refused() {
    let mut unknown = reference("image/tiff");
    assert!(media_from_refs(&id(), &mut unknown).is_err());

    let mut bad_blob = json!({"blob": "nope", "sizeBytes": 1, "mediaType": "image/png"});
    assert!(media_from_refs(&id(), &mut bad_blob).is_err());

    let mut received = local("png", Some(7));
    assert!(media_from_refs(&id(), &mut received).is_err());

    let mut remote = json!({"kind": "remote", "url": "https://a/b.png"});
    assert!(media_from_refs(&id(), &mut remote).is_ok());
}

#[test]
fn the_extension_table_matches_the_media_types() {
    assert_eq!(media_type_of("ICO"), Some("image/x-icon"));
    assert_eq!(extension_of("image/x-icon"), Some("ico"));
    assert_eq!(media_type_of("mp4"), None);
}
