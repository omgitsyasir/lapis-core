//! The Linux start mark: the start tick from `/proc/<pid>/stat`, counted from boot, tagged
//! with the boot it was counted in. A wall clock step moves neither, unlike `sysinfo`'s start
//! time, which is built on `/proc/stat`'s `btime`.

use std::fs;
use std::path::Path;

/// Room for centuries of ticks. The boot tag takes the 23 bits above, so the mark still fits
/// the store's signed column.
const TICK_BITS: u32 = 40;

/// `proc` is `/proc`. `None` when the process's `stat` can't be read.
pub(crate) fn start_mark(proc: &Path, pid: u32) -> Option<u64> {
    let stat = fs::read(proc.join(pid.to_string()).join("stat")).ok()?;
    let stat = String::from_utf8_lossy(&stat);
    // The command name may hold spaces and parentheses, so count from the last `)`. The
    // state after it is field 3 and the start tick is field 22.
    let (_, fields) = stat.rsplit_once(')')?;
    let ticks: u64 = fields.split_ascii_whitespace().nth(19)?.parse().ok()?;
    Some((boot_tag(proc) << TICK_BITS) | (ticks & ((1 << TICK_BITS) - 1)))
}

/// Zero where `boot_id` can't be read, leaving the tick alone to tell processes apart.
fn boot_tag(proc: &Path) -> u64 {
    fs::read_to_string(proc.join("sys/kernel/random/boot_id"))
        .ok()
        .and_then(|id| u64::from_str_radix(id.get(..6)?, 16).ok())
        .map_or(0, |id| id & 0x7F_FFFF)
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOOT: &str = "9f1c2ab4-0d3e-4c55-9a61-3b8f0e7d1c20\n";

    fn fake_proc(btime: u64, boot_id: &str, ticks: u64) -> tempfile::TempDir {
        let proc = tempfile::tempdir().unwrap();
        let root = proc.path();
        fs::create_dir_all(root.join("42")).unwrap();
        fs::create_dir_all(root.join("sys/kernel/random")).unwrap();
        fs::write(root.join("stat"), format!("btime {btime}\n")).unwrap();
        fs::write(root.join("sys/kernel/random/boot_id"), boot_id).unwrap();
        let before = "S 1 42 42 0 -1 4194304 100 0 0 0 5 3 0 0 20 0 1 0";
        let line = format!("42 (a) game) {before} {ticks} 1000000 200\n");
        fs::write(root.join("42/stat"), line).unwrap();
        proc
    }

    fn mark(btime: u64, boot_id: &str, ticks: u64) -> Option<u64> {
        start_mark(fake_proc(btime, boot_id, ticks).path(), 42)
    }

    #[test]
    fn a_clock_step_keeps_the_mark() {
        let launched = mark(1_800_000_000, BOOT, 123_456);
        assert!(launched.is_some_and(|m| i64::try_from(m).is_ok()));
        assert_eq!(mark(1_800_000_003, BOOT, 123_456), launched);
        assert_eq!(mark(1_799_996_400, BOOT, 123_456), launched);
    }

    #[test]
    fn a_reused_pid_changes_the_mark() {
        let launched = mark(1_800_000_000, BOOT, 123_456);
        // Later in the same boot, then at the very same tick of another boot.
        assert_ne!(mark(1_800_000_000, BOOT, 123_457), launched);
        let next_boot = "03d7e1f0-6a2b-4f19-8c47-d5a90b3e6f12\n";
        assert_ne!(mark(1_800_000_000, next_boot, 123_456), launched);
    }

    #[test]
    fn a_missing_process_has_no_mark() {
        let proc = fake_proc(1_800_000_000, BOOT, 1);
        assert_eq!(start_mark(proc.path(), 43), None);
    }
}
