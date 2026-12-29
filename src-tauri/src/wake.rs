//! Notices when devices may have forgotten what the app told them.
//!
//! A mouse that loses power (the computer was suspended, the receiver was
//! replugged) comes back on its on-board profile, at that profile's DPI. The
//! radio's own wake-up notice cannot be relied on for this: after a suspend
//! the kernel re-creates the hidraw nodes, and a notice sent before the app
//! opened the new one is lost. So the watcher also looks at the nodes
//! themselves and at the time the computer spent suspended. Neither sends
//! anything to a device.

use std::collections::HashMap;
use std::time::Duration;

/// Shorter gaps are clock noise rather than a suspend.
const MIN_SUSPEND: Duration = Duration::from_secs(1);

/// What makes a hidraw node the same one as before: a re-created node gets a
/// new inode; a changed owner or ACL (udev finishing its work) a new ctime.
type Node = (u64, i64, i64);

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Change {
    /// The computer was suspended since the last look.
    pub resumed: bool,
    /// Something about the hidraw nodes changed: worth a scan.
    pub nodes: bool,
    /// Paths whose node went away or was re-created. A handle opened on the
    /// old node is dead even though the path is the same.
    pub replaced: Vec<String>,
}

pub struct BusWatch {
    nodes: HashMap<String, Node>,
    suspended: Duration,
}

impl Default for BusWatch {
    fn default() -> Self {
        BusWatch { nodes: hidraw_nodes(), suspended: time_suspended() }
    }
}

impl BusWatch {
    /// What changed since the last call.
    pub fn check(&mut self) -> Change {
        self.update(hidraw_nodes(), time_suspended())
    }

    fn update(&mut self, nodes: HashMap<String, Node>, suspended: Duration) -> Change {
        let mut replaced: Vec<String> = self
            .nodes
            .iter()
            .filter(|(path, old)| nodes.get(*path).map(|n| n.0) != Some(old.0))
            .map(|(path, _)| path.clone())
            .collect();
        replaced.sort();
        let change = Change {
            resumed: suspended.saturating_sub(self.suspended) >= MIN_SUSPEND,
            nodes: nodes != self.nodes,
            replaced,
        };
        self.nodes = nodes;
        self.suspended = suspended;
        change
    }
}

fn hidraw_nodes() -> HashMap<String, Node> {
    use std::os::unix::fs::MetadataExt;
    let Ok(dir) = std::fs::read_dir("/dev") else { return HashMap::new() };
    dir.flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("hidraw"))
        .filter_map(|e| {
            let m = e.metadata().ok()?;
            Some((e.path().to_string_lossy().into_owned(), (m.ino(), m.ctime(), m.ctime_nsec())))
        })
        .collect()
}

/// Total time suspended since boot: the boot clock runs through a suspend,
/// the monotonic one stops.
fn time_suspended() -> Duration {
    let read = |clock| {
        let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
        // SAFETY: `t` is a valid timespec for the duration of the call.
        let ok = unsafe { libc::clock_gettime(clock, &mut t) } == 0;
        ok.then(|| Duration::new(t.tv_sec as u64, t.tv_nsec as u32))
    };
    match (read(libc::CLOCK_BOOTTIME), read(libc::CLOCK_MONOTONIC)) {
        (Some(boot), Some(mono)) => boot.saturating_sub(mono),
        _ => Duration::ZERO,
    }
}

/// Devices whose settings did not go through, tried again on later ticks.
#[derive(Debug, Default)]
pub struct Retries {
    attempts: HashMap<String, u32>,
}

impl Retries {
    /// About a minute of watcher ticks. The battery poll still checks the DPI
    /// after that, only less often.
    const LIMIT: u32 = 15;

    /// Counts a failed attempt; true once, when the quick retries are used up.
    pub fn failed(&mut self, id: &str) -> bool {
        let n = self.attempts.entry(id.to_owned()).or_default();
        if *n >= Self::LIMIT {
            return false;
        }
        *n += 1;
        *n == Self::LIMIT
    }

    pub fn succeeded(&mut self, id: &str) {
        self.attempts.remove(id);
    }

    /// Devices whose last attempt failed, tried again quickly or not.
    pub fn pending(&self) -> Vec<String> {
        self.attempts.keys().cloned().collect()
    }

    /// Devices to try again now.
    pub fn due(&self) -> Vec<String> {
        self.attempts.iter().filter(|(_, n)| **n < Self::LIMIT).map(|(id, _)| id.clone()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nodes(list: &[(&str, u64, i64)]) -> HashMap<String, Node> {
        list.iter().map(|(p, ino, ctime)| (p.to_string(), (*ino, *ctime, 0))).collect()
    }

    #[test]
    fn a_node_recreated_under_the_same_path_is_replaced() {
        let s = Duration::from_secs(100);
        let mut w = BusWatch { nodes: nodes(&[("/dev/hidraw0", 1, 5), ("/dev/hidraw1", 2, 5)]), suspended: s };
        assert_eq!(w.update(nodes(&[("/dev/hidraw0", 1, 5), ("/dev/hidraw1", 2, 5)]), s), Change::default());

        // The resume case: same path, new node.
        let c = w.update(nodes(&[("/dev/hidraw0", 1, 5), ("/dev/hidraw1", 9, 6)]), s + Duration::from_secs(5600));
        assert_eq!(c, Change { resumed: true, nodes: true, replaced: vec!["/dev/hidraw1".into()] });

        // Reported once.
        let c = w.update(nodes(&[("/dev/hidraw0", 1, 5), ("/dev/hidraw1", 9, 6)]), s + Duration::from_secs(5600));
        assert_eq!(c, Change::default());
    }

    #[test]
    fn new_nodes_and_permission_changes_ask_for_a_scan_only() {
        let mut w = BusWatch { nodes: nodes(&[("/dev/hidraw0", 1, 5)]), suspended: Duration::ZERO };
        let c = w.update(nodes(&[("/dev/hidraw0", 1, 5), ("/dev/hidraw1", 2, 6)]), Duration::ZERO);
        assert_eq!(c, Change { resumed: false, nodes: true, replaced: vec![] });
        let c = w.update(nodes(&[("/dev/hidraw0", 1, 5), ("/dev/hidraw1", 2, 7)]), Duration::ZERO);
        assert_eq!(c, Change { resumed: false, nodes: true, replaced: vec![] });
        let c = w.update(nodes(&[("/dev/hidraw0", 1, 5)]), Duration::from_millis(3));
        assert_eq!(c, Change { resumed: false, nodes: true, replaced: vec!["/dev/hidraw1".into()] });
    }

    #[test]
    fn retries_stop_and_report_once_until_it_works() {
        let mut r = Retries::default();
        let reports = (0..40).filter(|_| r.failed("mouse")).count();
        assert_eq!(reports, 1);
        assert!(r.due().is_empty());
        r.succeeded("mouse");
        assert!(!r.failed("mouse"));
        assert_eq!(r.due(), vec!["mouse".to_string()]);
    }
}
