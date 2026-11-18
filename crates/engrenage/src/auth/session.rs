//! Request-level session types: the context injected by the auth
//! middleware and the cookie contract. Session persistence and token
//! validation live in `auth::state`; the session-lifetime policy lives
//! with the sessions table in the db crate.

/// Session validity + owning account, injected into request extensions by
/// the auth middleware.
#[derive(Debug, Clone)]
pub struct SessionContext {
    pub session_id: i64,
    pub account_id: i64,
    pub username: String,
    pub must_change_password: bool,
    /// Hashed form of the session token (revocation + logout need it).
    pub token_hash: String,
}

pub const COOKIE_NAME: &str = "engrenage_session";
