//! The memory this application holds and what the system has left, for the status line (the
//! maintainer, 2026-12-31: "notify the status line when running low on memory, and add memory
//! usage to the status line as well"). Without it, a run that asked for more than the machine has
//! ended with the system killing the application, and nothing said why.
//!
//! One reading for the whole process ([`current`]), from one of two places:
//!
//! - **A native shell reports it** (`lifecycle.memory {level, used?, total?}`): only the
//!   platform's own calls give what the system itself counts against an application (Apple's
//!   footprint, compressed pages and GPU memory included), and they are `unsafe` in Rust. The
//!   shell counts its engines' processes too.
//! - **[`watch`] samples it**, for a shell in Rust (the egui editor): Linux's `/proc`, macOS's
//!   `ps` and `sysctl`. Those count resident memory, so on macOS compressed memory is left out and
//!   the number can read low; the system's own pressure level still says when it is short. On
//!   Windows nothing is read, and the line has no memory segment.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, Once, PoisonError};
use std::time::Duration;

/// How often [`watch`] reads.
const EVERY: Duration = Duration::from_secs(2);

/// How short of memory the system is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum Level {
    #[default]
    Normal,
    /// The system is short: it asks applications to give memory back.
    Low,
    /// The system stops applications next.
    Critical,
}

impl Level {
    /// The contract's word (`lifecycle.memory`'s `level`).
    pub fn parse(s: &str) -> Option<Level> {
        match s {
            "normal" => Some(Level::Normal),
            "low" => Some(Level::Low),
            "critical" => Some(Level::Critical),
            _ => None,
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Level::Normal => "normal",
            Level::Low => "low",
            Level::Critical => "critical",
        }
    }
}

/// What this application holds (its engines' processes included), and what the machine has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Reading {
    pub used: u64,
    /// The machine's memory, or what the system lets this application have; 0 when unknown.
    pub total: u64,
    /// What the system says.
    pub level: Level,
}

impl Reading {
    /// How short memory is: what the system says, or worse when this application alone holds
    /// 80% (low) or 95% (critical) of it. A run can take gigabytes a second, and the system's own
    /// word can come too late to act on.
    pub fn shortage(&self) -> Level {
        let of = |percent: u64| self.total > 0 && u128::from(self.used) * 100 >= u128::from(self.total) * u128::from(percent);
        let own = if of(95) {
            Level::Critical
        } else if of(80) {
            Level::Low
        } else {
            Level::Normal
        };
        self.level.max(own)
    }

    /// `1.2 GB`: always in gigabytes, one decimal, so the line changes only when it says more.
    pub fn used_text(&self) -> String {
        gigabytes(self.used)
    }

    /// `of 36 GB`, when the total is known.
    pub fn total_text(&self) -> Option<String> {
        (self.total > 0).then(|| format!("of {:.0} GB", self.total as f64 / GB))
    }

    /// What to do about it, in a sentence or two; `None` with memory to spare.
    pub fn advice(&self) -> Option<String> {
        let held = match self.total_text() {
            Some(t) => format!("This app holds {} {t}.", self.used_text()),
            None => format!("This app holds {}.", self.used_text()),
        };
        let then = match self.shortage() {
            Level::Normal => return None,
            Level::Low => "Cancel a run that is still growing, run at a smaller size, or close other graphs and apps.",
            Level::Critical => "The system may stop this app: save now, cancel the run, or close other graphs and apps.",
        };
        Some(format!("{held} {then}"))
    }
}

const GB: f64 = 1024.0 * 1024.0 * 1024.0;

fn gigabytes(b: u64) -> String {
    format!("{:.1} GB", b as f64 / GB)
}

static LAST: Mutex<Option<Reading>> = Mutex::new(None);

fn last() -> MutexGuard<'static, Option<Reading>> {
    LAST.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The last reading; `None` until one is made.
pub fn current() -> Option<Reading> {
    *last()
}

/// A reading, from the shell or [`watch`].
pub fn report(r: Reading) {
    *last() = Some(r);
}

/// Read every two seconds, on a thread of its own, for a shell that reports nothing itself.
/// Asked again, it does nothing. A platform it can't read ends the thread.
pub fn watch() {
    static STARTED: Once = Once::new();
    STARTED.call_once(|| {
        let r = std::thread::Builder::new().name("memory".into()).spawn(|| {
            while let Some(r) = read() {
                report(r);
                std::thread::sleep(EVERY);
            }
        });
        if let Err(e) = r {
            crate::log::warn("memory", &format!("memory use isn't shown: {e}"));
        }
    });
}

/// The bytes `root` and every process it started hold, from (pid, parent, bytes) rows.
fn family(root: u32, rows: &[(u32, u32, u64)]) -> u64 {
    let mut children: HashMap<u32, Vec<(u32, u64)>> = HashMap::new();
    let mut sum = 0u64;
    for &(pid, parent, bytes) in rows {
        if pid == root {
            sum = bytes;
        } else if pid != parent {
            children.entry(parent).or_default().push((pid, bytes));
        }
    }
    let mut next = vec![root];
    while let Some(p) = next.pop() {
        // removed as it is visited, so no loop of parents can go round twice
        for (pid, bytes) in children.remove(&p).unwrap_or_default() {
            sum = sum.saturating_add(bytes);
            next.push(pid);
        }
    }
    sum
}

#[cfg(target_os = "macos")]
fn read() -> Option<Reading> {
    let said = |program: &str, args: &[&str]| -> Option<String> {
        let out = std::process::Command::new(program).args(args).stdin(std::process::Stdio::null()).output().ok()?;
        out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
    };
    let rows = ps_rows(&said("/bin/ps", &["-axo", "pid=,ppid=,rss="])?);
    let system = said("/usr/sbin/sysctl", &["-n", "hw.memsize", "kern.memorystatus_vm_pressure_level"])?;
    let mut lines = system.lines();
    let total = lines.next()?.trim().parse().ok()?;
    let level = match lines.next().map(str::trim) {
        Some("2") => Level::Low,
        Some("4") => Level::Critical,
        _ => Level::Normal,
    };
    Some(Reading { used: family(std::process::id(), &rows), total, level })
}

/// `ps -o pid=,ppid=,rss=`'s rows, the resident size in bytes.
#[cfg(any(target_os = "macos", test))]
fn ps_rows(s: &str) -> Vec<(u32, u32, u64)> {
    s.lines()
        .filter_map(|l| {
            let mut f = l.split_whitespace();
            let row = (f.next()?.parse().ok()?, f.next()?.parse().ok()?, f.next()?.parse::<u64>().ok()?.saturating_mul(1024));
            Some(row)
        })
        .collect()
}

#[cfg(target_os = "linux")]
fn read() -> Option<Reading> {
    let mut rows = Vec::new();
    for e in std::fs::read_dir("/proc").ok()?.flatten() {
        let Some(pid) = e.file_name().to_str().and_then(|n| n.parse::<u32>().ok()) else { continue };
        let Ok(status) = std::fs::read_to_string(e.path().join("status")) else { continue };
        let parent = status.lines().find_map(|l| l.strip_prefix("PPid:")).and_then(|v| v.trim().parse().ok()).unwrap_or(0);
        rows.push((pid, parent, kilobytes(&status, "VmRSS:").unwrap_or(0)));
    }
    let info = std::fs::read_to_string("/proc/meminfo").ok()?;
    let total = kilobytes(&info, "MemTotal:")?;
    let available = kilobytes(&info, "MemAvailable:").unwrap_or(total);
    Some(Reading { used: family(std::process::id(), &rows), total, level: linux_level(available, total) })
}

/// Linux states no pressure level: low under 10% available, critical under 4%.
#[cfg(any(target_os = "linux", test))]
fn linux_level(available: u64, total: u64) -> Level {
    let under = |percent: u64| u128::from(available) * 100 < u128::from(total) * u128::from(percent);
    if under(4) {
        Level::Critical
    } else if under(10) {
        Level::Low
    } else {
        Level::Normal
    }
}

/// A `Name:   123 kB` line's bytes.
#[cfg(any(target_os = "linux", test))]
fn kilobytes(s: &str, name: &str) -> Option<u64> {
    let v = s.lines().find_map(|l| l.strip_prefix(name))?;
    v.split_whitespace().next()?.parse::<u64>().ok().map(|k| k.saturating_mul(1024))
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn read() -> Option<Reading> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gb(n: f64) -> u64 {
        (n * GB) as u64
    }

    #[test]
    fn the_worse_of_the_systems_word_and_this_apps_own_share() {
        let r = |used: f64, level| Reading { used: gb(used), total: gb(36.0), level };
        assert_eq!(r(2.0, Level::Normal).shortage(), Level::Normal);
        assert_eq!(r(2.0, Level::Normal).advice(), None);
        assert_eq!(r(2.0, Level::Low).shortage(), Level::Low, "the system's word");
        assert_eq!(r(29.0, Level::Normal).shortage(), Level::Low, "80% of the machine");
        assert_eq!(r(35.0, Level::Low).shortage(), Level::Critical);
        assert_eq!(r(60.0, Level::Normal).shortage(), Level::Critical, "more than there is, swapped out");
        assert!(r(29.0, Level::Normal).advice().unwrap().starts_with("This app holds 29.0 GB of 36 GB. Cancel a run"));
        // no total: only what the system says
        assert_eq!(Reading { used: u64::MAX, total: 0, level: Level::Normal }.shortage(), Level::Normal);
    }

    #[test]
    fn a_family_is_the_app_and_every_process_it_started() {
        let rows = ps_rows("  1 0 100\n 10 1 5\n 11 10 7\n 12 11 9\n 13 1 1000\nnonsense\n");
        assert_eq!(family(10, &rows), (5 + 7 + 9) * 1024);
        // parents in a loop end
        assert_eq!(family(1, &[(1, 2, 1), (2, 1, 2), (3, 2, 4)]), 7);
    }

    #[test]
    fn linux_files_are_read_and_hostile_ones_skipped() {
        assert_eq!(kilobytes("MemTotal:  2048 kB\nMemAvailable: 1 kB\n", "MemTotal:"), Some(2048 * 1024));
        assert_eq!(kilobytes("MemTotal: x kB", "MemTotal:"), None);
        assert_eq!((linux_level(50, 100), linux_level(9, 100), linux_level(3, 100)), (Level::Normal, Level::Low, Level::Critical));
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    #[test]
    fn this_machine_can_be_read() {
        let r = read().unwrap();
        assert!(r.used > 1 << 20 && r.total > 1 << 30, "{r:?}");
    }
}
