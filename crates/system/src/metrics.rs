use std::io;
use std::path::Path;
use std::time::Instant;

/// CPU and resident-memory readings for a process.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ProcessMetrics {
    /// Percent of one logical CPU core; may be greater than 100.
    pub cpu_percent: Option<f64>,
    /// Logical cores available to this process (affinity and cgroup v2 quota).
    pub cpu_capacity_cores: Option<f64>,
    /// Resident set size in bytes.
    pub resident_bytes: u64,
    /// Process memory capacity: the tighter of host RAM and a cgroup v2 limit.
    pub memory_capacity_bytes: Option<u64>,
}

/// Samples procfs process usage over time.
#[derive(Debug, Default)]
pub struct ProcessMetricsSampler {
    previous: Option<PreviousSample>,
}

#[derive(Debug, Clone, Copy)]
struct PreviousSample {
    pid: u32,
    start_ticks: u64,
    cpu_ticks: u64,
    sampled_at: Instant,
}

#[derive(Debug, thiserror::Error)]
pub enum ProcessMetricsError {
    #[error("process metrics are only available on Linux")]
    Unsupported,
    #[error("could not read process metrics")]
    Io(#[from] io::Error),
    #[error("could not parse process metrics")]
    InvalidData,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ProcessStat {
    cpu_ticks: u64,
    start_ticks: u64,
}

impl ProcessMetricsSampler {
    /// Read one process sample. The first sample and any PID identity
    /// transition omit CPU percentage because no valid delta exists.
    pub fn sample(&mut self, pid: u32) -> Result<ProcessMetrics, ProcessMetricsError> {
        #[cfg(target_os = "linux")]
        {
            let root = format!("/proc/{pid}");
            let stat_contents = std::fs::read_to_string(format!("{root}/stat"))?;
            let status_contents = std::fs::read_to_string(format!("{root}/status"))?;
            let stat =
                parse_process_stat(&stat_contents).ok_or(ProcessMetricsError::InvalidData)?;
            let resident_bytes =
                parse_resident_bytes(&status_contents).ok_or(ProcessMetricsError::InvalidData)?;
            let host_memory = std::fs::read_to_string("/proc/meminfo")
                .ok()
                .and_then(|contents| parse_host_memory_bytes(&contents));
            let memory_capacity_bytes = effective_memory_capacity(
                host_memory,
                cgroup_v2_limit(pid, "memory.max", parse_memory_max),
            );
            let affinity_cores = status_contents.lines().find_map(|line| {
                line.strip_prefix("Cpus_allowed_list:")
                    .and_then(parse_cpu_list)
            });
            let cpu_capacity_cores = affinity_cores.map(|cores| {
                cgroup_v2_limit(pid, "cpu.max", parse_cpu_max)
                    .map_or(cores as f64, |quota| (cores as f64).min(quota))
            });
            let now = Instant::now();
            let cpu_percent = self.previous.and_then(|previous| {
                if previous.pid != pid
                    || previous.start_ticks != stat.start_ticks
                    || stat.cpu_ticks < previous.cpu_ticks
                {
                    return None;
                }
                let elapsed = now.duration_since(previous.sampled_at).as_secs_f64();
                if elapsed <= 0.0 {
                    return None;
                }
                let clock_ticks = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
                (clock_ticks > 0).then(|| {
                    (stat.cpu_ticks - previous.cpu_ticks) as f64 / clock_ticks as f64 / elapsed
                        * 100.0
                })
            });
            self.previous = Some(PreviousSample {
                pid,
                start_ticks: stat.start_ticks,
                cpu_ticks: stat.cpu_ticks,
                sampled_at: now,
            });
            Ok(ProcessMetrics {
                cpu_percent,
                cpu_capacity_cores,
                resident_bytes,
                memory_capacity_bytes,
            })
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = pid;
            Err(ProcessMetricsError::Unsupported)
        }
    }

    /// Forget the prior CPU sample when the managed process stops.
    pub fn reset(&mut self) {
        self.previous = None;
    }
}

fn parse_cpu_list(value: &str) -> Option<u32> {
    let mut total = 0u32;
    for range in value.trim().split(',') {
        let count = if let Some((start, end)) = range.split_once('-') {
            let start = start.parse::<u32>().ok()?;
            let end = end.parse::<u32>().ok()?;
            end.checked_sub(start)?.checked_add(1)?
        } else {
            range.parse::<u32>().ok()?;
            1
        };
        total = total.checked_add(count)?;
    }
    (total > 0).then_some(total)
}

fn parse_cpu_max(value: &str) -> Option<f64> {
    let mut fields = value.split_whitespace();
    let quota = fields.next()?.parse::<u64>().ok()?;
    let period = fields.next()?.parse::<u64>().ok()?;
    if period == 0 || fields.next().is_some() {
        return None;
    }
    Some(quota as f64 / period as f64)
}

fn parse_memory_max(value: &str) -> Option<u64> {
    value.trim().parse::<u64>().ok().filter(|bytes| *bytes > 0)
}

fn parse_host_memory_bytes(meminfo: &str) -> Option<u64> {
    let value = meminfo
        .lines()
        .find_map(|line| line.strip_prefix("MemTotal:"))?;
    let (amount, unit) = value.trim().split_once(char::is_whitespace)?;
    if unit.trim() != "kB" {
        return None;
    }
    amount.parse::<u64>().ok()?.checked_mul(1024)
}

fn effective_memory_capacity(host: Option<u64>, limit: Option<u64>) -> Option<u64> {
    match (host, limit) {
        (Some(host), Some(limit)) => Some(host.min(limit)),
        (Some(host), None) => Some(host),
        (None, Some(limit)) => Some(limit),
        (None, None) => None,
    }
}

/// Read the tightest cgroup v2 limit across the process and its parents.
/// Missing/unsupported limits fall back to the host or process affinity.
#[cfg(target_os = "linux")]
fn cgroup_v2_limit<T: Copy + PartialOrd>(
    pid: u32,
    file: &str,
    parse: fn(&str) -> Option<T>,
) -> Option<T> {
    let groups = std::fs::read_to_string(format!("/proc/{pid}/cgroup")).ok()?;
    let group = groups.lines().find_map(|line| line.strip_prefix("0::"))?;
    let relative = Path::new(group.trim_start_matches('/'));
    if !relative
        .components()
        .all(|component| matches!(component, std::path::Component::Normal(_)))
    {
        return None;
    }
    let root = Path::new("/sys/fs/cgroup");
    let mut directory = root.join(relative);
    let mut limit: Option<T> = None;
    loop {
        if let Ok(value) = std::fs::read_to_string(directory.join(file))
            && let Some(value) = parse(&value)
        {
            limit = Some(match limit {
                Some(current) if current < value => current,
                _ => value,
            });
        }
        if directory == root {
            break;
        }
        directory = directory.parent()?.to_path_buf();
    }
    limit
}

fn parse_resident_bytes(status: &str) -> Option<u64> {
    let value_kib = status.lines().find_map(|line| {
        let value = line.strip_prefix("VmRSS:")?;
        let (amount, unit) = value.split_once("kB")?;
        (unit.trim().is_empty())
            .then(|| amount.trim().parse::<u64>().ok())
            .flatten()
    })?;
    value_kib.checked_mul(1024)
}

fn parse_process_stat(stat: &str) -> Option<ProcessStat> {
    // comm is parenthesized but may itself contain spaces and parentheses.
    let fields = stat.rsplit_once(") ")?.1.split_whitespace();
    let fields: Vec<_> = fields.collect();
    let user_ticks = fields.get(11)?.parse::<u64>().ok()?;
    let system_ticks = fields.get(12)?.parse::<u64>().ok()?;
    let start_ticks = fields.get(19)?.parse::<u64>().ok()?;
    Some(ProcessStat {
        cpu_ticks: user_ticks.checked_add(system_ticks)?,
        start_ticks,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn process_status_should_parse_resident_memory() {
        let status = "Name:\tserver\nVmPeak:\t12000 kB\nVmRSS:\t4096 kB\n";

        assert_eq!(parse_resident_bytes(status), Some(4 * 1024 * 1024));
    }

    #[test]
    fn current_process_should_have_resident_memory() {
        let mut sampler = ProcessMetricsSampler::default();
        let first = sampler
            .sample(std::process::id())
            .expect("current process metrics");
        assert!(first.cpu_percent.is_none());
        assert!(first.resident_bytes > 0);
        assert!(
            first
                .memory_capacity_bytes
                .is_some_and(|capacity| capacity > 0)
        );
        assert!(first.cpu_capacity_cores.is_some_and(|cores| cores > 0.0));

        std::thread::sleep(std::time::Duration::from_millis(20));
        let second = sampler
            .sample(std::process::id())
            .expect("second process sample");
        assert!(second.cpu_percent.is_some_and(|percent| percent >= 0.0));

        sampler.reset();
        let after_reset = sampler
            .sample(std::process::id())
            .expect("sample after reset");
        assert!(after_reset.cpu_percent.is_none());
    }

    #[test]
    fn cpu_affinity_should_count_allowed_logical_cores() {
        assert_eq!(parse_cpu_list("0-3,8,10-11"), Some(7));
        assert_eq!(parse_cpu_list("3-1"), None);
        assert_eq!(parse_cpu_list(""), None);
    }

    #[test]
    fn cgroup_quota_should_support_fractional_cores_and_unlimited() {
        assert_eq!(parse_cpu_max("150000 100000\n"), Some(1.5));
        assert_eq!(parse_cpu_max("max 100000\n"), None);
        assert_eq!(parse_cpu_max("100 0"), None);
    }

    #[test]
    fn host_memory_should_parse_kibibytes_and_reject_missing_or_invalid_values() {
        assert_eq!(
            parse_host_memory_bytes("MemTotal:       8388608 kB\nMemFree: 1 kB\n"),
            Some(8 * 1024 * 1024 * 1024)
        );
        assert_eq!(parse_host_memory_bytes("MemFree: 1 kB\n"), None);
        assert_eq!(parse_host_memory_bytes("MemTotal: 42 MB\n"), None);
    }

    #[test]
    fn memory_capacity_should_use_tightest_known_limit() {
        assert_eq!(parse_memory_max("4294967296\n"), Some(4_294_967_296));
        assert_eq!(parse_memory_max("max\n"), None);
        assert_eq!(
            effective_memory_capacity(Some(8_000), Some(4_000)),
            Some(4_000)
        );
        assert_eq!(
            effective_memory_capacity(Some(8_000), Some(16_000)),
            Some(8_000)
        );
        assert_eq!(effective_memory_capacity(Some(8_000), None), Some(8_000));
        assert_eq!(effective_memory_capacity(None, None), None);
    }

    #[test]
    fn process_stat_should_parse_cpu_and_start_time_after_spaced_name() {
        let stat =
            "42 (Vintage Story Server) S 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20 21 22";

        assert_eq!(
            parse_process_stat(stat),
            Some(ProcessStat {
                cpu_ticks: 23,
                start_ticks: 19,
            })
        );
    }
}
