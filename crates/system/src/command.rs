use crate::error::CommandError;

/// Maximum command length, in bytes.
pub const MAX_COMMAND_LENGTH: usize = 512;

const MAX_LEN: usize = MAX_COMMAND_LENGTH;

pub(crate) fn check_command(cmd: &str) -> Result<(), CommandError> {
    if cmd.trim().is_empty() {
        return Err(CommandError::Empty);
    }

    if cmd.len() > MAX_LEN {
        return Err(CommandError::TooLong);
    }

    if cmd.chars().any(|c| c.is_control()) {
        return Err(CommandError::Illegal(
            "The command contains illegal control characters".to_owned(),
        ));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::CommandError;

    fn err_variant(result: Result<(), CommandError>) -> &'static str {
        match result {
            Err(CommandError::Empty) => "empty",
            Err(CommandError::TooLong) => "too_long",
            Err(CommandError::Illegal(_)) => "illegal",
            Ok(()) => "ok",
        }
    }

    #[test]
    fn empty_is_rejected() {
        assert_eq!(err_variant(check_command("")), "empty");
    }

    #[test]
    fn whitespace_only_is_rejected() {
        assert_eq!(err_variant(check_command("   ")), "empty");
    }

    #[test]
    fn valid_command_passes() {
        assert!(check_command("/help").is_ok());
    }

    #[test]
    fn valid_command_with_args_passes() {
        assert!(check_command("/player Neuro role suplayer").is_ok());
    }

    #[test]
    fn newline_is_rejected() {
        assert_eq!(err_variant(check_command("/stop\n")), "illegal");
    }

    #[test]
    fn carriage_return_is_rejected() {
        assert_eq!(err_variant(check_command("/stop\r")), "illegal");
    }

    #[test]
    fn nul_byte_is_rejected() {
        assert_eq!(err_variant(check_command("/stop\0")), "illegal");
    }

    #[test]
    fn ansi_escape_is_rejected() {
        assert_eq!(err_variant(check_command("/stop\u{1b}[31m")), "illegal");
    }

    #[test]
    fn length_cap_is_inclusive() {
        // exactly MAX_LEN bytes: allowed — the boundary is >, not >=
        let exact = format!("/{}", "x".repeat(MAX_LEN - 1));
        assert!(check_command(&exact).is_ok());
    }

    #[test]
    fn over_length_is_rejected() {
        let over = format!("/{}", "x".repeat(MAX_LEN)); // MAX_LEN + 1 bytes total
        assert_eq!(err_variant(check_command(&over)), "too_long");
    }

    #[test]
    fn length_counts_bytes_not_chars() {
        // 'é' is 2 bytes in UTF-8: (MAX_LEN/2 + 1) chars = MAX_LEN + 2 bytes → rejected.
        let multibyte = "é".repeat(MAX_LEN / 2 + 1);
        assert_eq!(err_variant(check_command(&multibyte)), "too_long");
    }
}
