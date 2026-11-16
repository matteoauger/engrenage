//! Integration tests for the generic tar.gz extractor, driven through
//! `downloader::extract_tar_gz` against archives built in-process.

use std::io::Write;
use std::path::{Path, PathBuf};

use flate2::write::GzEncoder;
use tar::{Builder, Header};

/// Build a tar.gz at `path` from `(entry_path, contents)` file pairs.
fn write_tar_gz(path: &Path, files: &[(&str, &[u8])]) {
    let file = std::fs::File::create(path).unwrap();
    let encoder = GzEncoder::new(file, flate2::Compression::default());
    let mut tar = Builder::new(encoder);

    for &(name, contents) in files {
        let mut header = Header::new_gnu();
        header.set_size(contents.len() as u64);
        header.set_mode(0o644);
        header.set_cksum();
        tar.append_data(&mut header, name, contents).unwrap();
    }
    tar.into_inner().unwrap().finish().unwrap();
}

/// Raw (uncompressed) tar bytes for a single file entry — used to build
/// corrupt fixtures (garbage body, truncated archive).
fn tar_entry_bytes(name: &str, contents: &[u8]) -> Vec<u8> {
    let mut buffer = Vec::new();
    let mut tar = Builder::new(&mut buffer);
    let mut header = Header::new_gnu();
    header.set_size(contents.len() as u64);
    header.set_mode(0o644);
    header.set_cksum();
    tar.append_data(&mut header, name, contents).unwrap();
    // `into_inner` finishes the archive; the builder wrote through the
    // `&mut buffer` reference all along.
    let _ = tar.into_inner().unwrap();
    buffer
}

fn write_gzip(path: &Path, data: &[u8]) {
    let file = std::fs::File::create(path).unwrap();
    let mut encoder = GzEncoder::new(file, flate2::Compression::default());
    encoder.write_all(data).unwrap();
    encoder.finish().unwrap();
}

/// Append a file entry with a specific unix mode (executable bit test).
fn append_executable(tar: &mut Builder<GzEncoder<std::fs::File>>, name: &str, contents: &[u8]) {
    let mut header = Header::new_gnu();
    header.set_size(contents.len() as u64);
    header.set_mode(0o755);
    header.set_cksum();
    tar.append_data(&mut header, name, contents).unwrap();
}

/// Build a tar.gz with one entry whose path escapes the extraction root.
///
/// Hand-crafted from raw ustar header bytes: the `tar` crate's builder
/// refuses `..` paths when appending, so it cannot be used to build the
/// hostile fixture this test needs.
fn write_traversal_tar_gz(path: &Path) {
    let mut header = [0u8; 512];
    let name = b"../evil.txt";
    header[..name.len()].copy_from_slice(name);
    header[100..108].copy_from_slice(b"0000644\0"); // mode
    header[108..116].copy_from_slice(b"0000000\0"); // uid
    header[116..124].copy_from_slice(b"0000000\0"); // gid
    header[124..136].copy_from_slice(b"00000000006\0"); // size = 6
    header[136..148].copy_from_slice(b"00000000000\0"); // mtime
    header[156] = b'0'; // typeflag: regular file
    header[257..263].copy_from_slice(b"ustar\0"); // magic
    header[263..265].copy_from_slice(b"00"); // version
    for byte in &mut header[148..156] {
        *byte = b' '; // checksum placeholder
    }
    let sum: u32 = header.iter().map(|byte| u32::from(*byte)).sum();
    let checksum = format!("{sum:06o}\0 ");
    header[148..156].copy_from_slice(checksum.as_bytes());

    let mut data = Vec::new();
    data.extend_from_slice(&header);
    data.extend_from_slice(b"escape");
    data.extend(std::iter::repeat_n(0u8, 512 - 6)); // block padding
    data.extend_from_slice(&[0u8; 1024]); // end-of-archive marker

    let file = std::fs::File::create(path).unwrap();
    let mut encoder = GzEncoder::new(file, flate2::Compression::default());
    encoder.write_all(&data).unwrap();
    encoder.finish().unwrap();
}

fn temp_dir(name: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "engrenage-extract-{name}-{}-{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn read_exec_bit(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    let mode = std::fs::metadata(path).unwrap().permissions().mode();
    mode & 0o111 != 0
}

#[test]
fn extracts_nested_layout_and_count() {
    let dir = temp_dir("nested");
    let archive = dir.join("server.tar.gz");
    write_tar_gz(
        &archive,
        &[
            ("credits.txt", b"credits" as &[u8]),
            ("Lib/libfile", b"lib"),
            ("assets/game/blocktypes/block.json", b"{}"),
        ],
    );

    let dest = dir.join("1.22.7");
    let extracted = tokio::runtime::Runtime::new()
        .unwrap()
        .block_on(downloader::extract_tar_gz(&archive, &dest))
        .unwrap();

    assert_eq!(extracted.entries, 3);
    // Sizes are summed from the unpacked entries.
    assert_eq!(
        extracted.bytes,
        ("credits".len() + "lib".len() + "{}".len()) as u64
    );
    assert_eq!(
        std::fs::read_to_string(dest.join("credits.txt")).unwrap(),
        "credits"
    );
    assert_eq!(
        std::fs::read_to_string(dest.join("Lib/libfile")).unwrap(),
        "lib"
    );
    assert_eq!(
        std::fs::read_to_string(dest.join("assets/game/blocktypes/block.json")).unwrap(),
        "{}"
    );

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn preserves_executable_mode() {
    let dir = temp_dir("exec");
    let archive = dir.join("server.tar.gz");
    {
        let file = std::fs::File::create(&archive).unwrap();
        let encoder = GzEncoder::new(file, flate2::Compression::default());
        let mut tar = Builder::new(encoder);
        append_executable(&mut tar, "server.sh", b"#!/bin/sh\n");
        tar.into_inner().unwrap().finish().unwrap();
    }

    let dest = dir.join("1.22.7");
    tokio::runtime::Runtime::new()
        .unwrap()
        .block_on(downloader::extract_tar_gz(&archive, &dest))
        .unwrap();

    assert!(read_exec_bit(&dest.join("server.sh")));

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn replaces_existing_destination() {
    let dir = temp_dir("replace");
    let archive = dir.join("server.tar.gz");
    write_tar_gz(&archive, &[("new.txt", b"new" as &[u8])]);

    let dest = dir.join("1.22.7");
    std::fs::create_dir_all(&dest).unwrap();
    std::fs::write(dest.join("stale.txt"), b"stale").unwrap();

    tokio::runtime::Runtime::new()
        .unwrap()
        .block_on(downloader::extract_tar_gz(&archive, &dest))
        .unwrap();

    assert!(dest.join("new.txt").exists());
    assert!(!dest.join("stale.txt").exists());

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn skips_path_traversal_entries() {
    let dir = temp_dir("traversal");
    let archive = dir.join("evil.tar.gz");
    write_traversal_tar_gz(&archive);

    let dest = dir.join("1.22.7");
    // The tar crate SKIPS `..` entries instead of erroring: the
    // extraction succeeds, but nothing is written outside the
    // destination.
    let extracted = tokio::runtime::Runtime::new()
        .unwrap()
        .block_on(downloader::extract_tar_gz(&archive, &dest))
        .unwrap();

    assert_eq!(extracted.entries, 0);
    assert_eq!(extracted.bytes, 0);
    assert!(!dir.join("evil.txt").exists());
    assert!(dest.is_dir() && dest.read_dir().unwrap().next().is_none());

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn corrupt_archive_fails_without_touching_dest() {
    let dir = temp_dir("corrupt");
    let archive = dir.join("broken.tar.gz");
    std::fs::write(&archive, b"not a gzip stream").unwrap();

    let dest = dir.join("1.22.7");
    let result = tokio::runtime::Runtime::new()
        .unwrap()
        .block_on(downloader::extract_tar_gz(&archive, &dest));
    assert!(result.is_err());
    assert!(!dest.exists());

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn valid_gzip_with_garbage_tar_body_fails_and_preserves_dest() {
    let dir = temp_dir("garbage-tar");
    let archive = dir.join("garbage.tar.gz");
    // The gzip layer is fine; the payload is not a tar archive.
    write_gzip(&archive, b"some random non-tar payload bytes");

    let dest = dir.join("1.22.7");
    // A previous install exists: a failed re-extract must not touch it.
    std::fs::create_dir_all(&dest).unwrap();
    std::fs::write(dest.join("old.txt"), b"old").unwrap();

    let result = tokio::runtime::Runtime::new()
        .unwrap()
        .block_on(downloader::extract_tar_gz(&archive, &dest));
    assert!(result.is_err());

    assert_eq!(
        std::fs::read_to_string(dest.join("old.txt")).unwrap(),
        "old"
    );
    let leaked: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with(".tmp-"))
        .collect();
    assert!(leaked.is_empty(), "leaked temp dirs: {leaked:?}");

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn truncated_tar_fails_and_preserves_dest() {
    let dir = temp_dir("truncated");
    let archive = dir.join("truncated.tar.gz");

    // Two entries, but the archive is cut mid-way through the second
    // entry's data block (gzip decodes fine, the tar stream does not).
    let mut tar_bytes = tar_entry_bytes("first.txt", b"first");
    let second = tar_entry_bytes("second.txt", b"second");
    tar_bytes.truncate(tar_bytes.len() - second.len() + 24);
    write_gzip(&archive, &tar_bytes);

    let dest = dir.join("1.22.7");
    std::fs::create_dir_all(&dest).unwrap();
    std::fs::write(dest.join("old.txt"), b"old").unwrap();

    let result = tokio::runtime::Runtime::new()
        .unwrap()
        .block_on(downloader::extract_tar_gz(&archive, &dest));
    assert!(result.is_err());

    // Atomicity on partial failure: the previous install survived and
    // no temp directory leaked.
    assert_eq!(
        std::fs::read_to_string(dest.join("old.txt")).unwrap(),
        "old"
    );
    let leaked: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with(".tmp-"))
        .collect();
    assert!(leaked.is_empty(), "leaked temp dirs: {leaked:?}");

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn directory_as_archive_fails_cleanly() {
    let dir = temp_dir("dir-archive");
    let archive = dir.join("not-a-file");
    std::fs::create_dir_all(&archive).unwrap();

    let dest = dir.join("1.22.7");
    let result = tokio::runtime::Runtime::new()
        .unwrap()
        .block_on(downloader::extract_tar_gz(&archive, &dest));
    assert!(result.is_err());
    // Opening a directory "succeeds" on Linux; the read fails later in
    // the entry loop. Either way: clean error, no partial dest.
    let message = format!("{:#}", result.unwrap_err());
    assert!(message.contains("Is a directory"), "{message}");
    assert!(!dest.exists());

    std::fs::remove_dir_all(&dir).unwrap();
}
