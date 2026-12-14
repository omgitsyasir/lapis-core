//! Validation of processor settings and of a game's choice.

use std::collections::HashSet;

use crate::exe_processor_args::{expand_pattern, pattern_placeholders_ok, split_args};
use crate::{
    GameProcessor, MAX_PROCESSOR_TIMEOUT_SECONDS, MAX_PROCESSOR_TOOLS,
    MIN_PROCESSOR_TIMEOUT_SECONDS, ProcessorSettings, ProcessorTool,
};

/// Why processor settings or a game's choice are refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ProcessorError {
    #[error(
        "a tool id is 1 to 64 characters of a-z, 0-9, '.', '_' and '-', starting and ending with a letter or digit"
    )]
    ToolId,
    #[error("a tool name is 1 to 100 characters")]
    ToolName,
    #[error("the tool has no path")]
    ToolPath,
    #[error("the arguments are longer than 4096 bytes")]
    ArgsTooLong,
    #[error("the arguments have more than 64 items")]
    TooManyArgs,
    #[error("the arguments have a quote that is never closed")]
    UnterminatedQuote,
    #[error("unknown placeholder '{{{0}}}'")]
    UnknownPlaceholder(String),
    #[error("a '{{' or '}}' stands alone; write '{{{{' or '}}}}' for a brace")]
    StrayBrace,
    #[error("the output pattern is not valid: {0}")]
    OutputPattern(&'static str),
    #[error(
        "the timeout must be {MIN_PROCESSOR_TIMEOUT_SECONDS} to {MAX_PROCESSOR_TIMEOUT_SECONDS} seconds, not {0}"
    )]
    Timeout(u32),
    #[error("there can be at most {MAX_PROCESSOR_TOOLS} tools")]
    TooManyTools,
    #[error("the tool id '{0}' is used twice")]
    DuplicateTool(String),
    #[error("there is no tool '{0}'")]
    UnknownTool(String),
    #[error("an enabled processor needs a tool")]
    ToolRequired,
    #[error("the executable must be a path inside the game folder")]
    Exe,
}

impl ProcessorTool {
    pub fn check(&self) -> Result<(), ProcessorError> {
        // It names a cache folder, so it starts and ends with a letter or digit: no `.`,
        // `..` or trailing dot.
        let edge = |b: Option<&u8>| b.is_some_and(u8::is_ascii_alphanumeric);
        let id_ok = (1..=64).contains(&self.id.len())
            && edge(self.id.as_bytes().first())
            && edge(self.id.as_bytes().last())
            && self
                .id
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"._-".contains(&b));
        if !id_ok {
            return Err(ProcessorError::ToolId);
        }
        let name = self.name.trim().chars().count();
        if !(1..=100).contains(&name) {
            return Err(ProcessorError::ToolName);
        }
        if self.path.trim().is_empty() {
            return Err(ProcessorError::ToolPath);
        }
        split_args(&self.args)?;
        check_pattern(&self.output_pattern)?;
        let seconds = self.timeout_sec;
        if !(MIN_PROCESSOR_TIMEOUT_SECONDS..=MAX_PROCESSOR_TIMEOUT_SECONDS).contains(&seconds) {
            return Err(ProcessorError::Timeout(seconds));
        }
        Ok(())
    }
}

fn check_pattern(pattern: &str) -> Result<(), ProcessorError> {
    let bad = ProcessorError::OutputPattern;
    if !(1..=256).contains(&pattern.chars().count()) {
        return Err(bad("it is 1 to 256 characters"));
    }
    pattern_placeholders_ok(pattern)?;
    let expanded = expand_pattern(pattern, "game.exe");
    if expanded.contains(['\\', '\0']) {
        return Err(bad("separate folders with '/'"));
    }
    if expanded.starts_with('/') || expanded.as_bytes().get(1) == Some(&b':') {
        return Err(bad("it is relative to the work folder"));
    }
    for part in expanded.split('/') {
        if part.is_empty() || part == "." || part == ".." {
            return Err(bad("no empty, '.' or '..' parts"));
        }
    }
    Ok(())
}

impl ProcessorSettings {
    pub fn check(&self) -> Result<(), ProcessorError> {
        if self.tools.len() > MAX_PROCESSOR_TOOLS {
            return Err(ProcessorError::TooManyTools);
        }
        let mut seen = HashSet::new();
        for tool in &self.tools {
            tool.check()?;
            if !seen.insert(tool.id.to_lowercase()) {
                return Err(ProcessorError::DuplicateTool(tool.id.clone()));
            }
        }
        Ok(())
    }
}

impl GameProcessor {
    /// An enabled choice names an existing tool; an executable, if set, is a safe path
    /// inside the game folder.
    pub fn check_config(&self, tools: &ProcessorSettings) -> Result<(), ProcessorError> {
        if let Some(exe) = &self.exe {
            let bad = exe.trim().is_empty()
                || exe.contains('\0')
                || exe.starts_with(['/', '\\'])
                || exe.as_bytes().get(1) == Some(&b':')
                || exe.split(['/', '\\']).any(|part| part == "..");
            if bad {
                return Err(ProcessorError::Exe);
            }
        }
        if let Some(id) = &self.tool_id
            && tools.tool(id).is_none()
        {
            return Err(ProcessorError::UnknownTool(id.clone()));
        }
        if self.enabled && self.tool_id.is_none() {
            return Err(ProcessorError::ToolRequired);
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "exe_processor_check_tests.rs"]
mod tests;
