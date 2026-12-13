//! Name globs: `*` is any run of characters, `?` exactly one, and everything else stands for
//! itself.

/// Walks the name once, keeping every pattern position that can have been reached, so no
/// pattern makes it backtrack.
pub fn glob_matches(glob: &str, name: &str, ignore_case: bool) -> bool {
    // One character for one, so that `?` still stands for exactly one.
    let fold = |c: char| {
        if ignore_case {
            c.to_lowercase().next().unwrap_or(c)
        } else {
            c
        }
    };
    let glob: Vec<char> = glob.chars().map(fold).collect();
    let mut reached = vec![false; glob.len() + 1];
    let mut next = reached.clone();
    reached[0] = true;
    skip_stars(&glob, &mut reached);
    for c in name.chars().map(fold) {
        next.fill(false);
        for (i, &wanted) in glob.iter().enumerate() {
            if !reached[i] {
                continue;
            }
            if wanted == '*' {
                next[i] = true;
            } else if wanted == '?' || wanted == c {
                next[i + 1] = true;
            }
        }
        skip_stars(&glob, &mut next);
        std::mem::swap(&mut reached, &mut next);
        if !reached.contains(&true) {
            return false;
        }
    }
    reached[glob.len()]
}

/// A `*` may stand for nothing.
fn skip_stars(glob: &[char], reached: &mut [bool]) {
    for (i, &c) in glob.iter().enumerate() {
        if c == '*' && reached[i] {
            reached[i + 1] = true;
        }
    }
}
