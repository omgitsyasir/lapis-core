use super::*;
use crate::*;

fn tool(id: &str) -> ProcessorTool {
    ProcessorTool {
        id: id.into(),
        name: "Patcher".into(),
        path: "/opt/patcher".into(),
        args: "{input} {output}".into(),
        ..Default::default()
    }
}

fn settings(ids: &[&str]) -> ProcessorSettings {
    ProcessorSettings {
        tools: ids.iter().map(|id| tool(id)).collect(),
    }
}

fn chosen(record: Option<ProcessorRecord>) -> GameProcessor {
    GameProcessor {
        enabled: true,
        tool_id: Some("t".into()),
        record,
        ..Default::default()
    }
}

#[test]
fn a_good_tool_passes_and_each_fault_is_named() {
    assert_eq!(tool("a.b_c-1").check(), Ok(()));
    let with = |edit: &dyn Fn(&mut ProcessorTool)| {
        let mut t = tool("a");
        edit(&mut t);
        t.check().unwrap_err()
    };
    assert_eq!(with(&|t| t.id.clear()), ProcessorError::ToolId);
    assert_eq!(with(&|t| t.id = "A".into()), ProcessorError::ToolId);
    assert_eq!(with(&|t| t.id = "a b".into()), ProcessorError::ToolId);
    assert_eq!(with(&|t| t.id = "a/b".into()), ProcessorError::ToolId);
    for edge in ["..", ".", ".a", "a.", "-a", "a_"] {
        assert_eq!(
            with(&|t| t.id = edge.into()),
            ProcessorError::ToolId,
            "{edge}"
        );
    }
    assert_eq!(with(&|t| t.id = "a".repeat(65)), ProcessorError::ToolId);
    assert_eq!(with(&|t| t.name = "  ".into()), ProcessorError::ToolName);
    assert_eq!(
        with(&|t| t.name = "n".repeat(101)),
        ProcessorError::ToolName
    );
    assert_eq!(with(&|t| t.path = " ".into()), ProcessorError::ToolPath);
    assert_eq!(
        with(&|t| t.args = "\"open".into()),
        ProcessorError::UnterminatedQuote
    );
    assert_eq!(
        with(&|t| t.args = "{what}".into()),
        ProcessorError::UnknownPlaceholder("what".into())
    );
    assert_eq!(with(&|t| t.timeout_sec = 0), ProcessorError::Timeout(0));
    assert_eq!(with(&|t| t.timeout_sec = 601), ProcessorError::Timeout(601));
}

#[test]
fn output_patterns_stay_inside_the_work_folder() {
    for good in [
        "{exeName}",
        "out/{exeName}",
        "*.exe",
        "out/*/?.exe",
        "{{x}}",
    ] {
        let mut t = tool("a");
        t.output_pattern = good.into();
        assert_eq!(t.check(), Ok(()), "{good}");
    }
    for bad in [
        "", "/abs", "C:/x", "c:x", "..", "a/../b", "../a", "a\\b", "a//b", "a/", "./a", "{input}",
        "{exeName",
    ] {
        let mut t = tool("a");
        t.output_pattern = bad.into();
        assert!(t.check().is_err(), "{bad}");
    }
    let mut t = tool("a");
    t.output_pattern = "a".repeat(257);
    assert!(t.check().is_err());
}

#[test]
fn settings_are_bounded_and_ids_unique_ignoring_case() {
    assert_eq!(settings(&["a", "b"]).check(), Ok(()));
    let ids: Vec<String> = (0..=MAX_PROCESSOR_TOOLS).map(|i| format!("t{i}")).collect();
    let many = settings(&ids.iter().map(String::as_str).collect::<Vec<_>>());
    assert_eq!(many.check(), Err(ProcessorError::TooManyTools));
    let mut twice = settings(&["a"]);
    twice.tools.push(tool("a"));
    assert_eq!(
        twice.check(),
        Err(ProcessorError::DuplicateTool("a".into()))
    );
    // Ids are lowercase, so case differences can only come from an unchecked source.
    let mut cased = settings(&["a"]);
    cased.tools.push(tool("A"));
    assert_eq!(cased.check(), Err(ProcessorError::ToolId));
}

#[test]
fn a_game_choice_needs_an_existing_tool_and_a_safe_exe() {
    let tools = settings(&["t"]);
    let ok = |processor: GameProcessor| processor.check_config(&tools);

    assert_eq!(ok(GameProcessor::default()), Ok(()));
    assert_eq!(ok(chosen(None)), Ok(()));
    assert_eq!(
        ok(GameProcessor {
            enabled: true,
            ..Default::default()
        }),
        Err(ProcessorError::ToolRequired)
    );
    assert_eq!(
        ok(GameProcessor {
            tool_id: Some("zzz".into()),
            ..Default::default()
        }),
        Err(ProcessorError::UnknownTool("zzz".into()))
    );
    for bad in [
        "",
        " ",
        "/a.exe",
        "\\a.exe",
        "C:/a.exe",
        "a/../../b.exe",
        "..\\b",
    ] {
        let mut game = chosen(None);
        game.exe = Some(bad.into());
        assert_eq!(ok(game), Err(ProcessorError::Exe), "{bad}");
    }
    let mut fine = chosen(None);
    fine.exe = Some("bin/Game.exe".into());
    assert_eq!(ok(fine), Ok(()));
}
