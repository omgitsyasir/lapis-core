//! Keeping who the player is, and what their environment holds, out of the log.

/// The fewest ASCII digits in a row that are taken to be an account id.
const ID_DIGITS: usize = 8;

/// Values to replace, ignoring ASCII case and treating `\` and `/` alike.
#[derive(Debug, Default, Clone)]
pub(crate) struct Redactor {
    /// Longest first, so that no value is left half replaced by a shorter one inside it.
    values: Vec<(Vec<u8>, &'static str)>,
}

impl Redactor {
    /// Replaces `value` with `with`, unless it is shorter than `min` characters. Of equally
    /// long values the one added first wins.
    pub(crate) fn hide(&mut self, value: &str, with: &'static str, min: usize) {
        let value = value.trim_end_matches(['/', '\\']);
        if value.chars().count() < min.max(1) {
            return;
        }
        let value = fold(value);
        let at = self.values.partition_point(|(v, _)| v.len() >= value.len());
        self.values.insert(at, (value, with));
    }

    pub(crate) fn apply(&self, message: &str) -> String {
        let folded = fold(message);
        let mut hidden = String::with_capacity(message.len());
        let mut rest = 0;
        while let Some(next) = message[rest..].chars().next() {
            let found = self
                .values
                .iter()
                .find(|(value, _)| folded[rest..].starts_with(value));
            match found {
                Some((value, with)) => {
                    hidden.push_str(with);
                    rest += value.len();
                }
                None => {
                    hidden.push(next);
                    rest += next.len_utf8();
                }
            }
        }
        hide_long_numbers(&hidden)
    }
}

/// Keeps every byte where it was, so positions in the folded text are positions in the text.
fn fold(text: &str) -> Vec<u8> {
    text.bytes()
        .map(|b| match b {
            b'\\' => b'/',
            b => b.to_ascii_lowercase(),
        })
        .collect()
}

/// Ids that are no longer stored still look like ids.
fn hide_long_numbers(text: &str) -> String {
    let mut hidden = String::with_capacity(text.len());
    let mut digits = 0;
    let flush = |hidden: &mut String, digits: usize| {
        if digits >= ID_DIGITS {
            hidden.truncate(hidden.len() - digits);
            hidden.push_str("<id>");
        }
    };
    for c in text.chars() {
        if c.is_ascii_digit() {
            digits += 1;
        } else {
            flush(&mut hidden, digits);
            digits = 0;
        }
        hidden.push(c);
    }
    flush(&mut hidden, digits);
    hidden
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_replaced_however_they_are_spelled() {
        let mut redactor = Redactor::default();
        redactor.hide("C:\\Users\\Ann\\", "~", 2);
        redactor.hide("c:/users/ann/AppData", "<env>", 8);
        redactor.hide("short", "<env>", 8);
        redactor.hide("", "<id>", 0);
        redactor.hide("Änn-the-player", "<id>", 1);

        let message = "c:/USERS/ann/x and C:\\Users\\Ann\\appdata\\y, short, Änn-The-Player";
        assert_eq!(redactor.apply(message), "~/x and <env>\\y, short, <id>");
    }

    #[test]
    fn long_numbers_are_ids() {
        let redactor = Redactor::default();
        assert_eq!(
            redactor.apply("7654321, 12345678 and a76561198000000000b"),
            "7654321, <id> and a<id>b"
        );
    }
}
