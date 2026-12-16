use super::*;

#[test]
fn pending_never_changes_it_but_every_other_field_does() {
    let base = LaunchAction::primary("Play", "game.exe");
    let print = action_fingerprint(&base);
    assert_eq!(print.len(), 64);
    let mut pending = base.clone();
    pending.pending = true;
    assert_eq!(action_fingerprint(&pending), print);

    type Edit = Box<dyn Fn(&mut LaunchAction)>;
    let edits: Vec<Edit> = vec![
        Box::new(|a| a.name = "Other".into()),
        Box::new(|a| a.executable = "other.exe".into()),
        Box::new(|a| a.arguments.push("-x".into())),
        Box::new(|a| a.working_dir = Some("w".into())),
        Box::new(|a| a.is_primary = false),
        Box::new(|a| {
            a.env.insert("A".into(), "1".into());
        }),
        Box::new(|a| a.id = "other".into()),
        Box::new(|a| a.branch = Some("beta".into())),
    ];
    for edit in edits {
        let mut changed = base.clone();
        edit(&mut changed);
        assert_ne!(action_fingerprint(&changed), print);
    }
}
