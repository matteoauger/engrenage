use db::server_logs::NewEntry;

/// Parse one physical log line while preserving its original byte range.
pub(super) fn parse_line(bytes: &[u8], byte_offset: i64, fallback_timestamp: &str) -> NewEntry {
    let raw = bytes.strip_suffix(b"\n").unwrap_or(bytes);
    let raw = raw.strip_suffix(b"\r").unwrap_or(raw);
    let line = String::from_utf8_lossy(raw).into_owned();

    let (timestamp, source, message) = parse_vintage_story_line(&line).unwrap_or_else(|| {
        (
            fallback_timestamp.to_owned(),
            "Unparsed".to_owned(),
            line.clone(),
        )
    });
    let level = severity(&source, &message);

    NewEntry {
        byte_offset,
        byte_length: bytes.len() as i64,
        timestamp,
        level,
        source,
        message,
        search_text: line,
    }
}

fn parse_vintage_story_line(line: &str) -> Option<(String, String, String)> {
    let mut parts = line.splitn(3, char::is_whitespace);
    let date = parts.next()?;
    let time = parts.next()?;
    let rest = parts.next()?.trim_start();

    let (day, month, year) = parse_date(date)?;
    let (hour, minute, second) = parse_time(time)?;
    let (source, message) = if let Some(after_open) = rest.strip_prefix('[') {
        let close = after_open.find(']')?;
        (
            after_open[..close].trim().to_owned(),
            after_open[close + 1..].trim_start().to_owned(),
        )
    } else {
        ("Uncategorized".to_owned(), rest.to_owned())
    };

    Some((
        format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}"),
        source,
        message,
    ))
}

fn parse_date(value: &str) -> Option<(u32, u32, u32)> {
    let mut parts = value.split('.');
    let day = parts.next()?.parse::<u32>().ok()?;
    let month = parts.next()?.parse::<u32>().ok()?;
    let year = parts.next()?.parse::<u32>().ok()?;
    if parts.next().is_some()
        || year == 0
        || !(1..=12).contains(&month)
        || day > super::filesystem::days_in_month(i64::from(year), i64::from(month)) as u32
    {
        return None;
    }
    Some((day, month, year))
}

fn parse_time(value: &str) -> Option<(u32, u32, u32)> {
    let mut parts = value.split(':');
    let hour = parts.next()?.parse::<u32>().ok()?;
    let minute = parts.next()?.parse::<u32>().ok()?;
    let second = parts.next()?.parse::<u32>().ok()?;
    if parts.next().is_some() || hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    Some((hour, minute, second))
}

fn severity(source: &str, message: &str) -> String {
    let source = source.to_ascii_lowercase();
    let message = message.to_ascii_lowercase();
    if ["error", "exception", "fatal"]
        .iter()
        .any(|needle| source.contains(needle) || message.contains(needle))
    {
        "error".to_owned()
    } else if source.contains("warning") || message.contains("warning") {
        "warning".to_owned()
    } else if source.contains("debug") || message.contains("debug") {
        "debug".to_owned()
    } else {
        "info".to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_vintage_story_timestamp_source_and_severity() {
        let entry = parse_line(
            b"7.3.2025 19:53:34 [Server Warning] Server ticking resumed\n",
            12,
            "2025-03-07T19:53:34",
        );

        assert_eq!(entry.timestamp, "2025-03-07T19:53:34");
        assert_eq!(entry.level, "warning");
        assert_eq!(entry.source, "Server Warning");
        assert_eq!(entry.message, "Server ticking resumed");
        assert_eq!(entry.byte_offset, 12);
        assert_eq!(entry.byte_length, 58);
    }

    #[test]
    fn preserves_unrecognized_utf8_lossily_as_a_searchable_line() {
        let entry = parse_line(b"  at Server.World.Load()\xff\n", 4, "2025-03-07T19:53:34");

        assert_eq!(entry.timestamp, "2025-03-07T19:53:34");
        assert_eq!(entry.source, "Unparsed");
        assert!(entry.message.contains("Server.World.Load"));
    }

    #[test]
    fn rejects_invalid_time_prefixes() {
        let entry = parse_line(
            b"99.99.2025 35:80:99 [Server Error] invalid\n",
            0,
            "2025-03-07T19:53:34",
        );

        assert_eq!(entry.source, "Unparsed");
        assert_eq!(entry.level, "error");
    }
}
