//! The command line template of a processor tool: split into arguments first, placeholders
//! filled in after, so that a path with spaces is still one argument. No shell is involved.

use crate::ProcessorError;

pub const MAX_ARGS_BYTES: usize = 4096;
pub const MAX_ARGS: usize = 64;

/// What the placeholders of an argument stand for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ArgValues {
    /// `{input}`
    pub input: String,
    /// `{output}`
    pub output: String,
    /// `{dir}`
    pub dir: String,
    /// `{exeName}`
    pub exe_name: String,
}

impl ArgValues {
    fn lookup(&self, name: &str) -> Option<&str> {
        match name {
            "input" => Some(&self.input),
            "output" => Some(&self.output),
            "dir" => Some(&self.dir),
            "exeName" => Some(&self.exe_name),
            _ => None,
        }
    }
}

/// Splits the template into arguments, unexpanded. Whitespace separates; `"..."` groups
/// (inside it only `\"` and `\\` are escapes); `'...'` groups literally; a backslash outside
/// quotes is literal, for Windows paths; `""` is an empty argument. Every `{...}` must be a
/// known placeholder, with `{{` and `}}` for literal braces.
pub fn split_args(template: &str) -> Result<Vec<String>, ProcessorError> {
    if template.len() > MAX_ARGS_BYTES {
        return Err(ProcessorError::ArgsTooLong);
    }
    let mut args = Vec::new();
    let mut current = String::new();
    let mut started = false;
    let mut chars = template.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            c if c.is_whitespace() => {
                if started {
                    args.push(std::mem::take(&mut current));
                    started = false;
                }
            }
            '"' => {
                started = true;
                loop {
                    match chars.next() {
                        None => return Err(ProcessorError::UnterminatedQuote),
                        Some('"') => break,
                        Some('\\') if matches!(chars.peek(), Some('"' | '\\')) => {
                            current.extend(chars.next());
                        }
                        Some(other) => current.push(other),
                    }
                }
            }
            '\'' => {
                started = true;
                loop {
                    match chars.next() {
                        None => return Err(ProcessorError::UnterminatedQuote),
                        Some('\'') => break,
                        Some(other) => current.push(other),
                    }
                }
            }
            other => {
                started = true;
                current.push(other);
            }
        }
    }
    if started {
        args.push(current);
    }
    if args.len() > MAX_ARGS {
        return Err(ProcessorError::TooManyArgs);
    }
    for arg in &args {
        render(arg, |name| {
            matches!(name, "input" | "output" | "dir" | "exeName").then(String::new)
        })?;
    }
    Ok(args)
}

/// Fills the placeholders of every token. Run after [`split_args`], so a value is never
/// split again and never read as a placeholder.
pub fn expand_args(tokens: &[String], values: &ArgValues) -> Vec<String> {
    tokens
        .iter()
        .map(|token| {
            render(token, |name| values.lookup(name).map(str::to_owned))
                .unwrap_or_else(|_| token.clone())
        })
        .collect()
}

/// Fills `{exeName}` in an output pattern.
pub fn expand_pattern(pattern: &str, exe_name: &str) -> String {
    let fill = |name: &str| (name == "exeName").then(|| exe_name.to_owned());
    render(pattern, fill).unwrap_or_else(|_| pattern.to_owned())
}

/// Whether `pattern` only uses `{exeName}` (and literal braces).
pub(crate) fn pattern_placeholders_ok(pattern: &str) -> Result<(), ProcessorError> {
    render(pattern, |name| (name == "exeName").then(String::new)).map(drop)
}

/// Copies `template`, replacing placeholders with what `value` gives and `{{`/`}}` with
/// one brace.
fn render(
    template: &str,
    value: impl Fn(&str) -> Option<String>,
) -> Result<String, ProcessorError> {
    let mut out = String::new();
    let mut chars = template.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' if chars.peek() == Some(&'{') => {
                chars.next();
                out.push('{');
            }
            '}' if chars.peek() == Some(&'}') => {
                chars.next();
                out.push('}');
            }
            '{' => {
                let mut name = String::new();
                loop {
                    match chars.next() {
                        Some('}') => break,
                        Some(c) => name.push(c),
                        None => return Err(ProcessorError::StrayBrace),
                    }
                }
                match value(&name) {
                    Some(text) => out.push_str(&text),
                    None => return Err(ProcessorError::UnknownPlaceholder(name)),
                }
            }
            '}' => return Err(ProcessorError::StrayBrace),
            other => out.push(other),
        }
    }
    Ok(out)
}

#[cfg(test)]
#[path = "exe_processor_args_tests.rs"]
mod tests;
