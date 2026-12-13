use std::num::NonZeroU32;

use crate::lifecycle::error::ManagerError;

/// A supported, structured player-management command.
///
/// This deliberately has no raw-line variant: callers must choose an
/// operation and supply only its typed arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlayerCommand {
    WhitelistAdd {
        player_name: String,
    },
    WhitelistRemove {
        player_name: String,
    },
    WhitelistEnabled {
        enabled: bool,
    },
    GrantAdmin {
        player_name: String,
    },
    SetRole {
        player_name: String,
        role_code: String,
    },
    Kick {
        player_name: String,
        reason: Option<String>,
    },
    TimedBan {
        player_name: String,
        duration: BanDuration,
        reason: String,
    },
    PermanentBan {
        player_name: String,
    },
    Unban {
        player_name: String,
    },
}

/// Positive duration for a timed Vintage Story ban.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BanDuration {
    amount: NonZeroU32,
    unit: BanUnit,
}

impl BanDuration {
    /// Create a duration, rejecting zero so it cannot be confused with a
    /// permanent or immediate-expiry ban.
    pub fn new(amount: u32, unit: BanUnit) -> Result<Self, PlayerCommandError> {
        let amount = NonZeroU32::new(amount).ok_or(PlayerCommandError::InvalidDuration)?;
        Ok(Self { amount, unit })
    }

    pub fn amount(self) -> u32 {
        self.amount.get()
    }

    pub fn unit(self) -> BanUnit {
        self.unit
    }
}

/// Units accepted by the current Vintage Story ban command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BanUnit {
    Minute,
    Hour,
    Day,
    Week,
    Year,
}

impl BanUnit {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Minute => "minute",
            Self::Hour => "hour",
            Self::Day => "day",
            Self::Week => "week",
            Self::Year => "year",
        }
    }
}

/// Errors while building or dispatching a typed player command.
#[derive(Debug, thiserror::Error)]
pub enum PlayerCommandError {
    #[error("player name is empty or contains unsupported characters")]
    InvalidPlayerName,
    #[error("role code is empty or contains unsupported characters")]
    InvalidRoleCode,
    #[error("reason is empty or contains unsupported control characters")]
    InvalidReason,
    #[error("ban duration must be greater than zero")]
    InvalidDuration,
    #[error("command exceeds the server command length limit")]
    CommandTooLong,
    #[error("server command could not be sent: {0}")]
    Dispatch(#[from] ManagerError),
}

impl PlayerCommand {
    /// Render this structured operation as one validated server command line.
    pub fn to_line(&self) -> Result<String, PlayerCommandError> {
        let line = match self {
            Self::WhitelistAdd { player_name } => {
                format!("/whitelist add {}", format_player_name(player_name)?)
            }
            Self::WhitelistRemove { player_name } => {
                format!("/whitelist remove {}", format_player_name(player_name)?)
            }
            Self::WhitelistEnabled { enabled } => {
                format!("/whitelist {}", if *enabled { "on" } else { "off" })
            }
            Self::GrantAdmin { player_name } => {
                format!("/op {}", format_player_name(player_name)?)
            }
            Self::SetRole {
                player_name,
                role_code,
            } => {
                let role_code = validate_role_code(role_code)?;
                format!(
                    "/player {} role {role_code}",
                    format_player_name(player_name)?
                )
            }
            Self::Kick {
                player_name,
                reason,
            } => {
                let mut line = format!("/kick {}", format_player_name(player_name)?);
                append_reason(&mut line, reason.as_deref())?;
                line
            }
            Self::TimedBan {
                player_name,
                duration,
                reason,
            } => {
                let mut line = format!(
                    "/ban {} {} {}",
                    format_player_name(player_name)?,
                    duration.amount(),
                    duration.unit().as_str()
                );
                append_required_reason(&mut line, reason)?;
                line
            }
            Self::PermanentBan { player_name } => {
                format!("/hardban {}", format_player_name(player_name)?)
            }
            Self::Unban { player_name } => {
                format!("/unban {}", format_player_name(player_name)?)
            }
        };

        if line.len() > system::command::MAX_COMMAND_LENGTH {
            return Err(PlayerCommandError::CommandTooLong);
        }
        if line.chars().any(char::is_control) {
            return Err(PlayerCommandError::InvalidReason);
        }

        Ok(line)
    }
}

/// Vintage Story's player argument parser treats quotes as part of the name,
/// so player selectors must be sent as raw, validated text.
fn format_player_name(player_name: &str) -> Result<&str, PlayerCommandError> {
    validate_player_name(player_name)
}

fn validate_player_name(player_name: &str) -> Result<&str, PlayerCommandError> {
    let player_name = player_name.trim();
    if player_name.is_empty() || player_name.chars().any(char::is_control) {
        return Err(PlayerCommandError::InvalidPlayerName);
    }
    Ok(player_name)
}

fn validate_role_code(role_code: &str) -> Result<&str, PlayerCommandError> {
    if role_code.is_empty()
        || role_code.len() > 64
        || !role_code
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
    {
        return Err(PlayerCommandError::InvalidRoleCode);
    }
    Ok(role_code)
}

fn append_reason(line: &mut String, reason: Option<&str>) -> Result<(), PlayerCommandError> {
    let Some(reason) = reason.map(str::trim).filter(|reason| !reason.is_empty()) else {
        return Ok(());
    };
    if reason.chars().any(char::is_control) {
        return Err(PlayerCommandError::InvalidReason);
    }
    line.push(' ');
    line.push_str(reason);
    Ok(())
}

fn append_required_reason(line: &mut String, reason: &str) -> Result<(), PlayerCommandError> {
    let reason = reason.trim();
    if reason.is_empty() || reason.chars().any(char::is_control) {
        return Err(PlayerCommandError::InvalidReason);
    }
    line.push(' ');
    line.push_str(reason);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whitelist_enabled_command_should_be_rendered_as_one_line() {
        assert_eq!(
            PlayerCommand::WhitelistEnabled { enabled: true }
                .to_line()
                .expect("valid command"),
            "/whitelist on"
        );
    }

    #[test]
    fn whitelist_add_should_use_an_unquoted_player_name() {
        assert_eq!(
            PlayerCommand::WhitelistAdd {
                player_name: "friend".to_owned()
            }
            .to_line()
            .expect("valid command"),
            "/whitelist add friend"
        );
    }

    #[test]
    fn whitelist_remove_should_preserve_unquoted_multiword_player_names() {
        assert_eq!(
            PlayerCommand::WhitelistRemove {
                player_name: " Player One ".to_owned()
            }
            .to_line()
            .expect("valid command"),
            "/whitelist remove Player One"
        );
    }

    #[test]
    fn moderation_commands_should_keep_reasons_as_one_argument_tail() {
        assert_eq!(
            PlayerCommand::Kick {
                player_name: "Player One".to_owned(),
                reason: Some("Repeated griefing".to_owned()),
            }
            .to_line()
            .expect("valid command"),
            "/kick Player One Repeated griefing"
        );
    }

    #[test]
    fn player_command_should_reject_newlines_in_player_names_and_reasons() {
        assert!(matches!(
            PlayerCommand::Unban {
                player_name: "player\n/stop".to_owned()
            }
            .to_line(),
            Err(PlayerCommandError::InvalidPlayerName)
        ));
        assert!(matches!(
            PlayerCommand::Kick {
                player_name: "player".to_owned(),
                reason: Some("reason\n/stop".to_owned()),
            }
            .to_line(),
            Err(PlayerCommandError::InvalidReason)
        ));
    }

    #[test]
    fn timed_ban_should_require_a_positive_duration() {
        assert!(matches!(
            BanDuration::new(0, BanUnit::Day),
            Err(PlayerCommandError::InvalidDuration)
        ));
        let duration = BanDuration::new(7, BanUnit::Day).expect("positive duration");
        assert_eq!(
            PlayerCommand::TimedBan {
                player_name: "Player".to_owned(),
                duration,
                reason: "Griefing".to_owned(),
            }
            .to_line()
            .expect("valid command"),
            "/ban Player 7 day Griefing"
        );
    }

    #[test]
    fn timed_ban_should_reject_a_missing_reason() {
        let duration = BanDuration::new(1, BanUnit::Hour).expect("positive duration");
        assert!(matches!(
            PlayerCommand::TimedBan {
                player_name: "Player".to_owned(),
                duration,
                reason: "  ".to_owned(),
            }
            .to_line(),
            Err(PlayerCommandError::InvalidReason)
        ));
    }

    #[test]
    fn role_code_should_be_one_safe_token() {
        assert!(matches!(
            PlayerCommand::SetRole {
                player_name: "Player".to_owned(),
                role_code: "admin role".to_owned(),
            }
            .to_line(),
            Err(PlayerCommandError::InvalidRoleCode)
        ));
    }
}
