use super::*;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tempfile::TempDir;

#[test]
fn unix_epoch_converts_to_iso_date() {
    assert_eq!(filesystem::unix_seconds_to_iso(0), "1970-01-01T00:00:00");
}

#[test]
fn leap_day_converts_to_iso_date() {
    assert_eq!(
        filesystem::unix_seconds_to_iso(1_709_164_800),
        "2024-02-29T00:00:00"
    );
}

#[test]
fn retention_subtracts_calendar_months_and_clamps_to_month_end() {
    let january_31 = UNIX_EPOCH + Duration::from_secs(1_706_659_200);
    assert_eq!(
        filesystem::unix_seconds_to_iso(
            i64::try_from(
                filesystem::retention_cutoff(january_31, 1)
                    .duration_since(UNIX_EPOCH)
                    .expect("cutoff after epoch")
                    .as_secs()
            )
            .expect("seconds fit")
        ),
        "2023-12-31T00:00:00"
    );

    let march_31_leap_year = UNIX_EPOCH + Duration::from_secs(1_711_843_200);
    assert_eq!(
        filesystem::unix_seconds_to_iso(
            i64::try_from(
                filesystem::retention_cutoff(march_31_leap_year, 1)
                    .duration_since(UNIX_EPOCH)
                    .expect("cutoff after epoch")
                    .as_secs()
            )
            .expect("seconds fit")
        ),
        "2024-02-29T00:00:00"
    );
}

#[test]
fn validates_search_cursor_and_time_ranges() {
    assert!(
        validate_search(&LogSearch {
            before_id: Some(5),
            ..LogSearch::default()
        })
        .is_err()
    );
    assert!(
        validate_search(&LogSearch {
            from: Some("2026-02-01T00:00:00".to_owned()),
            to: Some("2026-01-01T00:00:00".to_owned()),
            ..LogSearch::default()
        })
        .is_err()
    );
    assert!(
        validate_search(&LogSearch {
            from: Some("not a date".to_owned()),
            ..LogSearch::default()
        })
        .is_err()
    );
}

#[tokio::test]
async fn search_indexes_files_incrementally_and_ignores_console_capture() {
    let temp = tempfile::tempdir().expect("temp dir");
    let logs_dir = temp.path().join("Logs");
    tokio::fs::create_dir_all(&logs_dir)
        .await
        .expect("create logs dir");
    let server_log = logs_dir.join("server-main.log");
    tokio::fs::write(
        &server_log,
        "7.3.2025 19:53:34 [Server Notification] World loaded\n",
    )
    .await
    .expect("write log");
    tokio::fs::write(
        logs_dir.join("manager-console.out"),
        "7.3.2025 19:53:35 [Server Error] hidden from Logs page\n",
    )
    .await
    .expect("write console capture");
    let logs = test_logs(&temp, &logs_dir);

    let first = logs
        .search(
            LogSearch {
                query: Some("World".to_owned()),
                ..LogSearch::default()
            },
            6,
            None,
        )
        .await
        .expect("first search");
    assert_eq!(first.entries.len(), 1);
    assert_eq!(first.entries[0].message, "World loaded");

    tokio::fs::write(
        &server_log,
        "7.3.2025 19:53:34 [Server Notification] World loaded\n7.3.2025 19:54:34 [Server Event] Player joined\n",
    )
    .await
    .expect("append log");
    let second = logs
        .search(
            LogSearch {
                query: Some("joined".to_owned()),
                ..LogSearch::default()
            },
            6,
            None,
        )
        .await
        .expect("incremental search");
    assert_eq!(second.entries.len(), 1);
    assert_eq!(second.entries[0].source, "Server Event");
}

#[tokio::test]
async fn expired_run_directories_are_removed_but_current_run_is_kept() {
    let temp = tempfile::tempdir().expect("temp dir");
    let logs_dir = temp.path().join("Logs");
    let old_dir = logs_dir.join("sessions/1-0");
    let current_dir = logs_dir.join(format!(
        "sessions/{}-1",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock after epoch")
            .as_millis()
    ));
    tokio::fs::create_dir_all(&old_dir)
        .await
        .expect("old run dir");
    tokio::fs::create_dir_all(&current_dir)
        .await
        .expect("current run dir");
    tokio::fs::write(old_dir.join("server-main.log"), "old line\n")
        .await
        .expect("old log");
    tokio::fs::write(current_dir.join("server-main.log"), "new line\n")
        .await
        .expect("current log");
    let logs = test_logs(&temp, &logs_dir);

    logs.files(1, Some(&current_dir))
        .await
        .expect("list and expire");

    assert!(!old_dir.exists());
    assert!(current_dir.exists());
}

fn test_logs(temp: &TempDir, logs_dir: &Path) -> Logs {
    let db_path = temp.path().join("logs.db");
    let db = db::Db::open(&db_path).expect("open database");
    Logs::new(db, logs_dir.to_owned())
}

#[tokio::test]
async fn retention_protects_the_exact_active_directory_even_when_a_newer_one_exists() {
    let temp = tempfile::tempdir().expect("temp dir");
    let logs_dir = temp.path().join("Logs");
    let active = logs_dir.join("sessions/1-0");
    let newer = logs_dir.join("sessions/2-0");
    tokio::fs::create_dir_all(&active).await.unwrap();
    tokio::fs::create_dir_all(&newer).await.unwrap();
    tokio::fs::write(active.join("server-main.log"), "active log\n")
        .await
        .unwrap();
    let active = tokio::fs::canonicalize(active).await.unwrap();
    let logs = test_logs(&temp, &logs_dir);

    logs.maintain_retention(1, Some(&active)).await.unwrap();
    assert!(active.join("server-main.log").exists());
    assert!(!newer.exists());

    logs.maintain_retention(1, None).await.unwrap();
    assert!(
        !active.exists(),
        "stopped runs must become eligible for retention"
    );
}

#[tokio::test]
async fn appending_small_files_preserves_entry_ids_and_paging_snapshots() {
    use tokio::io::AsyncWriteExt;

    let temp = tempfile::tempdir().expect("temp dir");
    let logs_dir = temp.path().join("Logs");
    tokio::fs::create_dir_all(&logs_dir).await.unwrap();
    let path = logs_dir.join("server-main.log");
    let line = b"7.3.2025 19:53:34 [Event] World loaded\n";
    tokio::fs::write(&path, line).await.unwrap();
    let logs = test_logs(&temp, &logs_dir);
    let first = logs.search(LogSearch::default(), 6, None).await.unwrap();
    let first_id = first.entries[0].id;

    // Cross the fingerprint's 256-byte threshold through actual appends.
    let mut file = tokio::fs::OpenOptions::new()
        .append(true)
        .open(&path)
        .await
        .unwrap();
    for _ in 0..10 {
        file.write_all(line).await.unwrap();
        file.flush().await.unwrap();
        let snapshot = logs
            .search(
                LogSearch {
                    snapshot_id: Some(first.snapshot_id),
                    ..LogSearch::default()
                },
                6,
                None,
            )
            .await
            .unwrap();
        assert_eq!(snapshot.entries.len(), 1);
        assert_eq!(snapshot.entries[0].id, first_id);
    }

    let all = logs.search(LogSearch::default(), 6, None).await.unwrap();
    assert_eq!(all.entries.len(), 11);
}

#[tokio::test]
async fn rewriting_a_short_file_replaces_old_search_results() {
    let temp = tempfile::tempdir().expect("temp dir");
    let logs_dir = temp.path().join("Logs");
    tokio::fs::create_dir_all(&logs_dir).await.unwrap();
    let path = logs_dir.join("server-main.log");
    tokio::fs::write(&path, "old message\n").await.unwrap();
    let logs = test_logs(&temp, &logs_dir);
    let first = logs.search(LogSearch::default(), 6, None).await.unwrap();
    tokio::fs::write(&path, "new message\n").await.unwrap();
    let updated = logs.search(LogSearch::default(), 6, None).await.unwrap();
    assert_eq!(updated.entries.len(), 1);
    assert_eq!(updated.entries[0].message, "new message");
    assert!(updated.entries[0].id > first.snapshot_id);
}

#[tokio::test]
async fn retention_protects_the_exact_active_directory_even_when_a_newer_one_exists() {
    let temp = tempfile::tempdir().expect("temp dir");
    let logs_dir = temp.path().join("Logs");
    let active = logs_dir.join("sessions/1-0");
    let newer = logs_dir.join("sessions/2-0");
    tokio::fs::create_dir_all(&active).await.unwrap();
    tokio::fs::create_dir_all(&newer).await.unwrap();
    tokio::fs::write(active.join("server-main.log"), "active log\n")
        .await
        .unwrap();
    let active = tokio::fs::canonicalize(active).await.unwrap();
    let logs = test_logs(&temp, &logs_dir);

    logs.maintain_retention(1, Some(&active)).await.unwrap();
    assert!(active.join("server-main.log").exists());
    assert!(!newer.exists());

    logs.maintain_retention(1, None).await.unwrap();
    assert!(
        !active.exists(),
        "stopped runs must become eligible for retention"
    );
}

#[tokio::test]
async fn search_reports_incomplete_indexing_and_finds_matches_in_later_batches() {
    let temp = tempfile::tempdir().expect("temp dir");
    let logs_dir = temp.path().join("Logs");
    tokio::fs::create_dir_all(&logs_dir).await.unwrap();
    let mut line = "7.3.2025 19:53:34 [Event] ".to_owned();
    line.push_str(&"x".repeat(8191 - line.len()));
    line.push('\n');
    let mut contents = line.repeat(MAX_INDEX_BYTES_PER_REFRESH as usize / line.len());
    contents.push_str("7.3.2025 19:54:34 [Event] Needle\n");
    tokio::fs::write(logs_dir.join("server-main.log"), contents)
        .await
        .unwrap();
    let logs = test_logs(&temp, &logs_dir);
    let query = LogSearch {
        query: Some("Needle".into()),
        ..LogSearch::default()
    };

    let first = logs.search(query.clone(), 6, None).await.unwrap();
    assert!(!first.indexing_complete);
    assert!(first.entries.is_empty());
    let caught_up = logs.search(query.clone(), 6, None).await.unwrap();
    assert!(caught_up.indexing_complete);
    assert_eq!(caught_up.entries[0].message, "Needle");
    let snapshot = logs
        .search(
            LogSearch {
                snapshot_id: Some(first.snapshot_id),
                ..query
            },
            6,
            None,
        )
        .await
        .unwrap();
    assert!(
        snapshot.entries.is_empty(),
        "catch-up must not change existing snapshots"
    );
}
