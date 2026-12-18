use serde::{Deserialize, Serialize};

/// Maximum number of entries returned by one search request.
pub const MAX_PAGE_SIZE: usize = 100;

/// User-supplied log query. HTTP validation is performed by the adapter too.
#[derive(Debug, Clone, Default)]
pub struct LogSearch {
    pub query: Option<String>,
    pub level: Option<String>,
    pub source: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
    pub before_timestamp: Option<String>,
    pub before_id: Option<i64>,
    pub snapshot_id: Option<i64>,
    pub limit: Option<usize>,
}

/// A row returned to the dashboard. The raw line text is read from the log file
/// only for matching results, not stored in the database.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LogEntry {
    pub id: i64,
    pub timestamp: String,
    pub level: String,
    pub source: String,
    pub file: String,
    pub message: String,
    pub raw: String,
    pub truncated: bool,
}

/// One discovered log file.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LogFile {
    pub path: String,
    pub name: String,
    pub bytes: u64,
    pub indexed_bytes: u64,
}

/// File catalog and aggregate storage usage.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LogFiles {
    pub files: Vec<LogFile>,
    pub sources: Vec<String>,
    pub total_bytes: u64,
    pub indexing_complete: bool,
}

/// One page of search results with a stable keyset cursor.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LogPage {
    pub entries: Vec<LogEntry>,
    pub next_timestamp: Option<String>,
    pub next_id: Option<i64>,
    pub snapshot_id: i64,
    pub total_bytes: u64,
    pub indexing_complete: bool,
}

/// Errors while discovering, indexing, and reading server logs.
#[derive(Debug, thiserror::Error)]
pub enum LogsError {
    #[error("log file operation failed: {0}")]
    Io(#[from] std::io::Error),
    #[error("log index operation failed: {0}")]
    Database(#[from] db::DbError),
    #[error("log path is outside the configured server Logs directory")]
    InvalidPath,
    #[error("invalid log query: {0}")]
    InvalidQuery(String),
}

pub fn validate_search(search: &LogSearch) -> Result<(), LogsError> {
    if search.before_timestamp.is_some() != search.before_id.is_some() {
        return Err(LogsError::InvalidQuery(
            "both cursor fields must be provided together".to_owned(),
        ));
    }
    if search
        .snapshot_id
        .is_some_and(|snapshot_id| snapshot_id < 0)
    {
        return Err(LogsError::InvalidQuery(
            "snapshot_id must not be negative".to_owned(),
        ));
    }
    if search
        .limit
        .is_some_and(|limit| limit == 0 || limit > MAX_PAGE_SIZE)
    {
        return Err(LogsError::InvalidQuery(format!(
            "limit must be between 1 and {MAX_PAGE_SIZE}"
        )));
    }
    for (name, value) in [("from", &search.from), ("to", &search.to)] {
        if value.as_ref().is_some_and(|value| !is_iso_timestamp(value)) {
            return Err(LogsError::InvalidQuery(format!(
                "{name} must use YYYY-MM-DDTHH:MM:SS"
            )));
        }
    }
    if let (Some(from), Some(to)) = (&search.from, &search.to)
        && from > to
    {
        return Err(LogsError::InvalidQuery(
            "from must not be later than to".to_owned(),
        ));
    }
    if search
        .query
        .as_ref()
        .is_some_and(|query| query.trim().len() > 256)
    {
        return Err(LogsError::InvalidQuery(
            "search text must be at most 256 bytes".to_owned(),
        ));
    }
    if search.source.as_ref().is_some_and(|source| {
        source.trim().is_empty() || source.len() > 128 || source.contains('\0')
    }) {
        return Err(LogsError::InvalidQuery(
            "source must be a non-empty label of at most 128 bytes".to_owned(),
        ));
    }
    Ok(())
}

fn is_iso_timestamp(value: &str) -> bool {
    let bytes = value.as_bytes();
    let shape_is_valid = bytes.len() == 19
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes[10] == b'T'
        && bytes[13] == b':'
        && bytes[16] == b':'
        && bytes
            .iter()
            .enumerate()
            .all(|(index, byte)| [4, 7, 10, 13, 16].contains(&index) || byte.is_ascii_digit());
    if !shape_is_valid {
        return false;
    }

    let year = value[..4].parse::<i64>();
    let month = value[5..7].parse::<i64>();
    let day = value[8..10].parse::<i64>();
    let hour = value[11..13].parse::<u32>();
    let minute = value[14..16].parse::<u32>();
    let second = value[17..19].parse::<u32>();
    match (year, month, day, hour, minute, second) {
        (Ok(year), Ok(month), Ok(day), Ok(hour), Ok(minute), Ok(second)) => {
            year > 0
                && (1..=12).contains(&month)
                && (1..=super::filesystem::days_in_month(year, month)).contains(&day)
                && hour <= 23
                && minute <= 59
                && second <= 59
        }
        _ => false,
    }
}
