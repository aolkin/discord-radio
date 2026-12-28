use std::fmt;
use std::fs::read_to_string;
use std::time::Duration;

/// `/proc/stat` reports times in these ticks (`USER_HZ`).
const TICK: Duration = Duration::from_millis(10);

/// Kernel counters for reasons a thread stalls. Each is `None` where the OS doesn't report it.
pub struct KernelCounters {
    /// Time the current thread has been ready to run but waiting for a CPU.
    cpu_wait: Option<Duration>,
    /// Time the host has kept this machine off its CPUs, summed over all of them.
    steal: Option<Duration>,
    /// Page faults by the current thread that had to read from disk.
    disk_faults: Option<u64>,
}

impl KernelCounters {
    pub fn read() -> Self {
        Self {
            cpu_wait: cpu_wait(),
            steal: steal(),
            disk_faults: disk_faults(),
        }
    }

    pub fn since(&self, start: &Self) -> Self {
        Self {
            cpu_wait: self
                .cpu_wait
                .zip(start.cpu_wait)
                .map(|(now, start)| now.saturating_sub(start)),
            steal: self
                .steal
                .zip(start.steal)
                .map(|(now, start)| now.saturating_sub(start)),
            disk_faults: self
                .disk_faults
                .zip(start.disk_faults)
                .map(|(now, start)| now.saturating_sub(start)),
        }
    }
}

impl fmt::Display for KernelCounters {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let time = |time: Option<Duration>| {
            time.map_or_else(|| "unknown".into(), |time| format!("{time:.2?}"))
        };
        write!(
            f,
            "waiting for CPU: {}, steal: {}, page faults from disk: {}",
            time(self.cpu_wait),
            time(self.steal),
            self.disk_faults
                .map_or_else(|| "unknown".into(), |faults| faults.to_string()),
        )
    }
}

fn cpu_wait() -> Option<Duration> {
    let stats = read_to_string("/proc/thread-self/schedstat").ok()?;
    let nanos = stats.split_whitespace().nth(1)?.parse().ok()?;
    Some(Duration::from_nanos(nanos))
}

fn steal() -> Option<Duration> {
    let stats = read_to_string("/proc/stat").ok()?;
    let ticks = stats.lines().next()?.split_whitespace().nth(8)?;
    Some(TICK * ticks.parse().ok()?)
}

fn disk_faults() -> Option<u64> {
    let stats = read_to_string("/proc/thread-self/stat").ok()?;
    // The thread name comes first, in parentheses, and can contain spaces.
    let (_, fields) = stats.rsplit_once(')')?;
    fields.split_whitespace().nth(9)?.parse().ok()
}
