use serde::Serialize;

/// Read-only game command supported by the dashboard sampler.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MetricCommand {
    GameTime,
    TemporalStorm,
    WorldMode,
}

impl MetricCommand {
    pub fn as_command(self) -> &'static str {
        match self {
            Self::GameTime => "/time",
            Self::TemporalStorm => "/nexttempstorm",
            Self::WorldMode => "/worldconfig gameMode",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum TemporalStorm {
    Upcoming { days: f64 },
    Active { days: f64 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WorldMode {
    Survival,
    Creative,
}

/// Parse the in-game date and clock without trying to turn game time into a
/// wall-clock value. The server's localized text is kept as displayed.
pub fn parse_game_time(output: &str) -> Option<String> {
    output.lines().find_map(|line| {
        let value = message_body(line).strip_prefix("Server time:")?.trim();
        (!value.is_empty()).then(|| value.to_owned())
    })
}

pub fn parse_temporal_storm(output: &str) -> Option<TemporalStorm> {
    output.lines().find_map(|line| {
        let line = message_body(line);
        if let Some(days) = line
            .split_once("still active for ")
            .and_then(|(_, rest)| parse_days(rest))
        {
            return Some(TemporalStorm::Active { days });
        }
        let days = line
            .split_once("next temporal storm is in ")
            .and_then(|(_, rest)| parse_days(rest))?;
        Some(TemporalStorm::Upcoming { days })
    })
}

pub fn parse_world_mode(output: &str) -> Option<WorldMode> {
    output.lines().find_map(|line| {
        match message_body(line)
            .strip_prefix("gameMode currently has value:")?
            .trim()
        {
            "survival" => Some(WorldMode::Survival),
            "creative" => Some(WorldMode::Creative),
            _ => None,
        }
    })
}

/// Whether the captured output includes the response terminator for a command.
pub fn metric_reply_complete(command: MetricCommand, output: &str) -> bool {
    let Some((complete, _)) = output.rsplit_once('\n') else {
        return false;
    };
    match command {
        MetricCommand::GameTime => parse_game_time(complete).is_some(),
        MetricCommand::TemporalStorm => parse_temporal_storm(complete).is_some(),
        MetricCommand::WorldMode => parse_world_mode(complete).is_some(),
    }
}

fn message_body(line: &str) -> &str {
    let line = line.trim();
    line.split_once("] ").map_or(line, |(_, body)| body.trim())
}

fn parse_days(value: &str) -> Option<f64> {
    let days = value.trim().strip_suffix("days")?.trim();
    parse_nonnegative(days)
}

fn parse_nonnegative(value: &str) -> Option<f64> {
    let number = value.trim().parse::<f64>().ok()?;
    (number.is_finite() && number >= 0.0).then_some(number)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn game_time_should_parse_reported_server_time() {
        assert_eq!(
            parse_game_time("Server time: 1. May, Year 0, 11:49\nGame Speed: 48 IRL minutes"),
            Some("1. May, Year 0, 11:49".to_owned())
        );
        assert_eq!(
            parse_game_time(
                "18.12.2026 19:52:59 [Server Notification] Server time: 1. May, Year 0, 11:49\n"
            ),
            Some("1. May, Year 0, 11:49".to_owned())
        );
    }

    #[test]
    fn storm_should_parse_in_game_days_until_next_event() {
        assert_eq!(
            parse_temporal_storm("The next temporal storm is in 13.3 days"),
            Some(TemporalStorm::Upcoming { days: 13.3 })
        );
        assert_eq!(
            parse_temporal_storm(
                "18.12.2026 19:53:08 [Server Notification] The next temporal storm is in 13.3 days\n"
            ),
            Some(TemporalStorm::Upcoming { days: 13.3 })
        );
    }

    #[test]
    fn storm_should_report_active_event_separately() {
        assert_eq!(
            parse_temporal_storm("Heavy Storm still active for 0.2 days"),
            Some(TemporalStorm::Active { days: 0.2 })
        );
    }

    #[test]
    fn world_mode_should_only_accept_known_live_modes() {
        assert_eq!(
            parse_world_mode("gameMode currently has value: survival"),
            Some(WorldMode::Survival)
        );
        assert_eq!(
            parse_world_mode(
                "18.12.2026 19:53:15 [Server Notification] gameMode currently has value: survival\n"
            ),
            Some(WorldMode::Survival)
        );
        assert_eq!(
            parse_world_mode("gameMode currently has value: creative"),
            Some(WorldMode::Creative)
        );
        assert_eq!(
            parse_world_mode("gameMode currently has value: custom"),
            None
        );
    }

    #[test]
    fn malformed_or_unsupported_measurements_should_remain_unavailable() {
        assert_eq!(parse_temporal_storm("storm soon"), None);
    }
}
