//! Downloader crate: fetches Vintage Story assets from upstream.
//!
//! Structure, designed for two domains that share one engine:
//!
//! - [`engine`] — generic file download: HTTP fetch, streaming with
//!   SHA-256 recording, atomic file placement. No domain types.
//! - [`extract`] — generic tar.gz extraction into a destination
//!   directory, placed atomically. No domain types either.
//! - [`vs_server`] — server-tarball domain (implemented): game-version feed,
//!   release channels, derived CDN URLs.
//! - **mods** — planned domain: the public moddb API
//!   (`https://mods.vintagestory.at/api/mod/{modid}`) exposes releases
//!   with direct download URLs and game-version compatibility tags; it
//!   will reuse [`engine`] and the `GameVersion` model for compatibility
//!   selection. See `docs/references.md` for the verified API facts.
//!
//! Recorded SHA-256 hashes are change-detection metadata only: upstreams
//! publish no checksums, and hosts are trusted via TLS.

pub mod engine;
pub mod extract;
pub mod mods;
pub mod vs_server;

pub use extract::{ExtractedArchive, extract_tar_gz};
pub use vs_server::{
    Channel, DEFAULT_CDN_BASE_URL, DEFAULT_FEED_URL, Downloader, GameVersion, Settings,
};
