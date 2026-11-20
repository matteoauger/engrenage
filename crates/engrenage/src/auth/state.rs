//! Persistence façade for the auth domain: the single module through
//! which handlers, the session middleware and the bootstrap reach the
//! `db` crate (mirrors `versions::state` / `install::state`). No SQL in
//! this crate — the repositories in the db crate own it.
//!
//! Token hashing also lives here, tied to the stored representation:
//! sessions are stored and looked up by hash, so the raw-token → hash
//! boundary belongs with the persistence calls. The request-level
//! `SessionContext` mapping stays in `session`.

use anyhow::Context;
use db::DbError;

use crate::auth::crypto;
use crate::auth::session::SessionContext;
use crate::db::{Account, Db, accounts, audit, sessions};

/// The session lifetime policy lives with the sessions table; re-exported
/// here because cookie expiry is an auth-level concern.
pub use db::sessions::HARD_CAP_SECS;

pub async fn find_account_by_username(db: &Db, username: &str) -> Result<Option<Account>, DbError> {
    accounts::find_by_username(db, username).await
}

pub async fn count_accounts(db: &Db) -> Result<i64, DbError> {
    accounts::count(db).await
}

pub async fn insert_bootstrap_admin(
    db: &Db,
    password_hash: String,
    created_at: i64,
) -> Result<(), DbError> {
    accounts::insert_admin(db, password_hash, created_at).await
}

pub async fn find_password_hash(db: &Db, account_id: i64) -> Result<String, DbError> {
    accounts::find_password_hash(db, account_id).await
}

/// Store a new password hash and clear the `must_change_password` flag.
pub async fn update_password(
    db: &Db,
    account_id: i64,
    password_hash: String,
) -> Result<(), DbError> {
    accounts::update_password(db, account_id, password_hash).await
}

/// Create a session for `account_id` from a fresh raw token. The raw token
/// goes to the client (cookie) and is never stored; only its hash is.
pub async fn create_session(db: &Db, account_id: i64, raw_token: &str) -> anyhow::Result<()> {
    let token_hash = crypto::hash_token(raw_token).context("hashing session token")?;
    sessions::create(db, account_id, token_hash).await?;
    Ok(())
}

/// Validate a raw token: lookup by hash (expired sessions dropped, sliding
/// window renewed by the repository), then map to the request context.
/// `Ok(None)` means no valid session.
pub async fn validate_session(db: &Db, raw_token: &str) -> anyhow::Result<Option<SessionContext>> {
    let token_hash = crypto::hash_token(raw_token)?;
    let row = sessions::lookup_and_renew(db, token_hash.clone()).await?;
    Ok(row.map(|row| SessionContext {
        session_id: row.session_id,
        account_id: row.account_id,
        username: row.username,
        must_change_password: row.must_change,
        token_hash,
    }))
}

/// Revoke the session owning `token_hash` (logout).
pub async fn revoke_session(db: &Db, token_hash: &str) -> Result<(), DbError> {
    sessions::revoke_by_token_hash(db, token_hash.to_owned()).await
}

/// Revoke every session of `account_id` except `keep_session_id`
/// (used on password change).
pub async fn revoke_other_sessions(
    db: &Db,
    account_id: i64,
    keep_session_id: i64,
) -> Result<(), DbError> {
    sessions::revoke_all_for_account_except(db, account_id, keep_session_id).await
}

/// Record an auth-domain audit event; failures are logged, never fatal
/// (audit is an observation, not a control).
pub async fn record_event(db: &Db, event: &str, username: &str, detail: Option<String>) {
    audit::record(db, event, username, detail).await
}
