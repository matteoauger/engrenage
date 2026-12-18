use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tokio::io::{AsyncReadExt, AsyncSeekExt};

use super::LogsError;

const FILE_PREFIX_FINGERPRINT_BYTES: usize = 256;

pub(super) async fn discover_log_files(root: &Path) -> Result<Vec<PathBuf>, LogsError> {
    let mut directories = VecDeque::from([root.to_path_buf()]);
    let mut files = Vec::new();
    while let Some(directory) = directories.pop_front() {
        let mut entries = match tokio::fs::read_dir(&directory).await {
            Ok(entries) => entries,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
            Err(err) => return Err(err.into()),
        };
        while let Some(entry) = entries.next_entry().await? {
            let file_type = entry.file_type().await?;
            if file_type.is_dir() {
                directories.push_back(entry.path());
            } else if file_type.is_file()
                && entry
                    .path()
                    .extension()
                    .is_some_and(|extension| extension == "log" || extension == "txt")
            {
                files.push(entry.path());
            }
        }
    }
    files.sort();
    Ok(files)
}

pub(super) async fn has_complete_unindexed_lines(
    logs_dir: &Path,
    path: &Path,
    file_size: u64,
    indexed_bytes: u64,
) -> Result<bool, LogsError> {
    if indexed_bytes >= file_size {
        return Ok(false);
    }
    let remaining = file_size - indexed_bytes;
    if remaining > super::MAX_LINE_BYTES as u64 {
        return Ok(true);
    }
    let root = tokio::fs::canonicalize(logs_dir).await?;
    let path = tokio::fs::canonicalize(path).await?;
    if !path.starts_with(root) {
        return Err(LogsError::InvalidPath);
    }
    let mut file = tokio::fs::File::open(path).await?;
    file.seek(std::io::SeekFrom::Start(indexed_bytes)).await?;
    let mut pending = Vec::with_capacity(remaining as usize);
    file.take(remaining).read_to_end(&mut pending).await?;
    Ok(pending.contains(&b'\n'))
}

pub(super) fn file_identity(metadata: &std::fs::Metadata) -> String {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let created = metadata
            .created()
            .ok()
            .and_then(system_time_millis)
            .unwrap_or(0);
        format!("{}:{}:{created}", metadata.dev(), metadata.ino())
    }
    #[cfg(not(unix))]
    {
        metadata
            .created()
            .ok()
            .and_then(system_time_millis)
            .map(|millis| millis.to_string())
            .unwrap_or_else(|| metadata.len().to_string())
    }
}

pub(super) async fn file_prefix_hash(
    path: &Path,
    file_size: u64,
    previous: Option<&str>,
) -> Result<String, LogsError> {
    let mut file = tokio::fs::File::open(path).await?;
    // Keep the sample length fixed as a short file grows. Legacy fingerprints
    // lack a length and are rebuilt once. An empty file has no rows to preserve.
    let sample_size = previous
        .and_then(|value| value.split_once(':'))
        .and_then(|(length, _)| length.parse::<usize>().ok())
        .filter(|length| (1..=FILE_PREFIX_FINGERPRINT_BYTES).contains(length))
        .unwrap_or(FILE_PREFIX_FINGERPRINT_BYTES);
    let prefix_size =
        usize::try_from(file_size.min(sample_size as u64)).unwrap_or(FILE_PREFIX_FINGERPRINT_BYTES);
    let mut prefix = vec![0_u8; prefix_size];
    if !prefix.is_empty() {
        file.read_exact(&mut prefix).await?;
    }
    let hash = prefix.iter().fold(0xcbf29ce484222325_u64, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x100000001b3)
    });
    Ok(format!("{prefix_size}:{hash:016x}"))
}

pub(super) fn system_time_seconds(time: SystemTime) -> Option<i64> {
    time.duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|duration| i64::try_from(duration.as_secs()).ok())
}

fn system_time_millis(time: SystemTime) -> Option<u128> {
    time.duration_since(UNIX_EPOCH)
        .ok()
        .map(|duration| duration.as_millis())
}

pub(super) fn parse_run_timestamp(name: &str) -> Option<SystemTime> {
    let millis = name.split_once('-')?.0.parse::<u128>().ok()?;
    let millis = u64::try_from(millis).ok()?;
    UNIX_EPOCH.checked_add(Duration::from_millis(millis))
}

pub(super) fn retention_cutoff(now: SystemTime, months: u8) -> SystemTime {
    let Ok(since_epoch) = now.duration_since(UNIX_EPOCH) else {
        return UNIX_EPOCH;
    };
    let seconds = i64::try_from(since_epoch.as_secs()).unwrap_or(i64::MAX);
    let days_since_epoch = seconds.div_euclid(86_400);
    let day_seconds = seconds.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days_since_epoch);
    let target_month = year
        .saturating_mul(12)
        .saturating_add(month - 1)
        .saturating_sub(i64::from(months));
    let target_year = target_month.div_euclid(12);
    let target_month = target_month.rem_euclid(12) + 1;
    let target_day = day.min(days_in_month(target_year, target_month));
    let target_days = days_from_civil(target_year, target_month, target_day);
    let target_seconds = target_days
        .saturating_mul(86_400)
        .saturating_add(day_seconds);
    let millis = since_epoch.subsec_millis();
    UNIX_EPOCH
        .checked_add(Duration::from_secs(target_seconds.max(0) as u64))
        .and_then(|time| time.checked_add(Duration::from_millis(u64::from(millis))))
        .unwrap_or(UNIX_EPOCH)
}

pub(super) fn unix_seconds_to_iso(seconds: i64) -> String {
    let days = seconds.div_euclid(86_400);
    let day_seconds = seconds.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let hour = day_seconds / 3_600;
    let minute = (day_seconds % 3_600) / 60;
    let second = day_seconds % 60;
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}")
}

fn civil_from_days(days_since_epoch: i64) -> (i64, i64, i64) {
    let shifted = days_since_epoch + 719_468;
    let era = if shifted >= 0 {
        shifted
    } else {
        shifted - 146_096
    } / 146_097;
    let day_of_era = shifted - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let mut year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    year += i64::from(month <= 2);
    (year, month, day)
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let adjusted_year = year - i64::from(month <= 2);
    let era = if adjusted_year >= 0 {
        adjusted_year
    } else {
        adjusted_year - 399
    } / 400;
    let year_of_era = adjusted_year - era * 400;
    let shifted_month = month + if month > 2 { -3 } else { 9 };
    let day_of_year = (153 * shifted_month + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

pub(super) fn days_in_month(year: i64, month: i64) -> i64 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        _ => 30,
    }
}
