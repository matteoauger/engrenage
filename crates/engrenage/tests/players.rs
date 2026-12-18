//! Player-data API and typed command-dispatch integration tests.

mod common;

use common::{app_with_session, assign_version, body_string, send};
use engrenage::config::ServerConfig;
use gameserver::players::{PlayerCommand, PlayerCommandError};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

const FIXTURE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../scripts/fixtures/fake-vs-server.sh"
);

#[tokio::test]
async fn get_players_should_require_authentication() {
    let (app, _cookie) = app_with_session("http://127.0.0.1:1".to_owned(), None).await;

    let response = send(app.router.clone(), "GET", "/api/players", None, None).await;

    assert_eq!(response.status(), axum::http::StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn get_players_should_merge_roster_whitelist_and_bans() {
    let (app, cookie) = app_with_session("http://127.0.0.1:1".to_owned(), None).await;
    let player_dir = app.data_dir.join("server_data").join("Playerdata");
    std::fs::create_dir_all(&player_dir).expect("create game player-data directory");
    std::fs::write(
        player_dir.join("playerdata.json"),
        r#"[{"PlayerUID":"uid-known","LastKnownPlayername":"Known","RoleCode":"admin","LastJoinDate":"11/30/2026 8:43 PM"}]"#,
    )
    .expect("write player roster");
    std::fs::write(
        player_dir.join("playerswhitelisted.json"),
        r#"[
            {"PlayerUID":"uid-known","PlayerName":"Old Known","UntilDate":null,"Reason":null,"IssuedByPlayerName":"Console"},
            {"PlayerUID":"uid-new","PlayerName":"New Player","UntilDate":"2075-01-01T00:00:00Z","Reason":"friend","IssuedByPlayerName":"Console"}
        ]"#,
    )
    .expect("write whitelist");
    std::fs::write(
        player_dir.join("playersbanned.json"),
        r#"[
            {"PlayerUID":"uid-known","PlayerName":"Known","UntilDate":"2075-01-01T00:00:00Z","Reason":"test","IssuedByPlayerName":"Console"},
            {"PlayerUID":"uid-banned","PlayerName":"Banned Player","UntilDate":"2075-01-01T00:00:00Z","Reason":"test","IssuedByPlayerName":"Console"}
        ]"#,
    )
    .expect("write bans");

    let response = send(
        app.router.clone(),
        "GET",
        "/api/players",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(response.status(), axum::http::StatusCode::OK);
    let body: Value = serde_json::from_str(&body_string(response).await).expect("player JSON");

    assert_eq!(body["players"].as_array().map(Vec::len), Some(3));
    assert_eq!(body["players"][0]["playerId"], "uid-banned");
    assert_eq!(body["players"][0]["banStatus"], "listed");
    assert_eq!(body["players"][1]["playerId"], "uid-known");
    assert_eq!(body["players"][1]["name"], "Known");
    assert_eq!(body["players"][1]["roleCode"], "admin");
    assert_eq!(body["players"][1]["onlineStatus"], "offline");
    assert_eq!(body["players"][1]["whitelistStatus"], "listed");
    assert_eq!(
        body["players"][1]["whitelistEntry"]["playerName"],
        "Old Known"
    );
    assert_eq!(body["players"][1]["banStatus"], "listed");
    assert_eq!(body["players"][2]["playerId"], "uid-new");
    assert_eq!(body["players"][2]["name"], "New Player");
    assert_eq!(body["players"][2]["whitelistStatus"], "listed");
}

#[tokio::test]
async fn get_players_should_return_empty_snapshot_when_files_are_missing() {
    let (app, cookie) = app_with_session("http://127.0.0.1:1".to_owned(), None).await;

    let response = send(
        app.router.clone(),
        "GET",
        "/api/players",
        None,
        Some(&cookie),
    )
    .await;

    assert_eq!(response.status(), axum::http::StatusCode::OK);
    let body: Value = serde_json::from_str(&body_string(response).await).expect("player JSON");
    assert_eq!(
        body,
        json!({
            "players": [],
            "whitelistEnabled": null
        })
    );
}

#[tokio::test]
async fn get_players_should_report_whitelist_mode_from_server_config() {
    let (app, cookie) = app_with_session("http://127.0.0.1:1".to_owned(), None).await;
    let server_data = app.data_dir.join("server_data");
    std::fs::create_dir_all(&server_data).expect("create server data directory");
    std::fs::write(
        server_data.join("serverconfig.json"),
        r#"{"WhitelistMode":1}"#,
    )
    .expect("write server config");

    let response = send(
        app.router.clone(),
        "GET",
        "/api/players",
        None,
        Some(&cookie),
    )
    .await;

    let body: Value = serde_json::from_str(&body_string(response).await).expect("player JSON");
    assert_eq!(body["whitelistEnabled"], false);
}

#[tokio::test]
async fn get_players_should_return_unavailable_for_malformed_snapshot() {
    let (app, cookie) = app_with_session("http://127.0.0.1:1".to_owned(), None).await;
    let player_dir = app.data_dir.join("server_data").join("Playerdata");
    std::fs::create_dir_all(&player_dir).expect("create game player-data directory");
    std::fs::write(player_dir.join("playerdata.json"), "not-json")
        .expect("write malformed player-data JSON");

    let response = send(
        app.router.clone(),
        "GET",
        "/api/players",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(
        response.status(),
        axum::http::StatusCode::SERVICE_UNAVAILABLE
    );
    let body: Value = serde_json::from_str(&body_string(response).await).expect("error JSON");
    assert_eq!(body["code"], "player_data_unavailable");
    assert_eq!(
        body["error"],
        "service unavailable: player data is unavailable"
    );
}

#[tokio::test]
async fn get_players_should_follow_console_join_and_leave_events() {
    let server = ServerConfig {
        port: common::available_tcp_port(),
        stop_timeout_secs: 2,
        child_command: Some(vec![FIXTURE.to_owned()]),
        ..ServerConfig::default()
    };
    let (app, cookie) = app_with_session("http://127.0.0.1:1".to_owned(), Some(server)).await;
    let player_dir = app.data_dir.join("server_data").join("Playerdata");
    std::fs::create_dir_all(&player_dir).expect("create game player-data directory");
    std::fs::write(
        player_dir.join("playerdata.json"),
        r#"[{"PlayerUID":"uid-known","LastKnownPlayername":"Known","RoleCode":"suplayer"}]"#,
    )
    .expect("write player roster");
    assign_version(&app, &cookie, "1.22.7").await;

    let response = send(
        app.router.clone(),
        "POST",
        "/api/server/start",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(response.status(), axum::http::StatusCode::OK);

    app.state
        .services
        .server
        .console_write("/fixture-join\n")
        .await
        .expect("emit fake player join event");
    wait_for_player_status(&app, &cookie, "online").await;

    app.state
        .services
        .server
        .console_write("/fixture-leave\n")
        .await
        .expect("emit fake player leave event");
    wait_for_player_status(&app, &cookie, "offline").await;

    app.state
        .services
        .server
        .console_write("/fixture-malformed\n")
        .await
        .expect("emit malformed player event");
    wait_for_player_status(&app, &cookie, "unknown").await;

    let response = send(
        app.router.clone(),
        "POST",
        "/api/server/stop",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(response.status(), axum::http::StatusCode::OK);

    let response = send(
        app.router.clone(),
        "GET",
        "/api/players",
        None,
        Some(&cookie),
    )
    .await;
    let body: Value = serde_json::from_str(&body_string(response).await).expect("player JSON");
    assert_eq!(body["players"][0]["onlineStatus"], "offline");
}

#[tokio::test]
async fn player_command_dispatch_should_fail_when_server_is_stopped() {
    let (app, _cookie) = app_with_session("http://127.0.0.1:1".to_owned(), None).await;

    let result = app
        .state
        .services
        .server
        .dispatch_player_command(PlayerCommand::WhitelistEnabled { enabled: true })
        .await;

    assert!(matches!(
        result,
        Err(PlayerCommandError::Dispatch(
            gameserver::lifecycle::error::ManagerError::NotRunning
        ))
    ));
}

#[tokio::test]
async fn player_command_dispatch_should_send_each_command_as_a_separate_line() {
    let server = ServerConfig {
        port: common::available_tcp_port(),
        stop_timeout_secs: 2,
        child_command: Some(vec![FIXTURE.to_owned()]),
        ..ServerConfig::default()
    };
    let (app, cookie) = app_with_session("http://127.0.0.1:1".to_owned(), Some(server)).await;
    assign_version(&app, &cookie, "1.22.7").await;
    let response = send(
        app.router.clone(),
        "POST",
        "/api/server/start",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(response.status(), axum::http::StatusCode::OK);

    app.state
        .services
        .server
        .dispatch_player_command(PlayerCommand::WhitelistEnabled { enabled: true })
        .await
        .expect("send enable command");
    app.state
        .services
        .server
        .dispatch_player_command(PlayerCommand::WhitelistEnabled { enabled: false })
        .await
        .expect("send disable command");

    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let contents = game_log_contents(&app);
        if contents.contains("ack: /whitelist on") && contents.contains("ack: /whitelist off") {
            assert!(
                contents.find("ack: /whitelist on") < contents.find("ack: /whitelist off"),
                "commands must be delivered in order: {contents}"
            );
            break;
        }
        assert!(
            Instant::now() < deadline,
            "commands were not acknowledged: {contents}"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    let response = send(
        app.router.clone(),
        "POST",
        "/api/server/stop",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(response.status(), axum::http::StatusCode::OK);
}

#[tokio::test]
async fn whitelist_add_endpoint_should_resolve_a_known_player_and_dispatch_command() {
    let server = ServerConfig {
        port: common::available_tcp_port(),
        stop_timeout_secs: 2,
        child_command: Some(vec![FIXTURE.to_owned()]),
        ..ServerConfig::default()
    };
    let (app, cookie) = app_with_session("http://127.0.0.1:1".to_owned(), Some(server)).await;
    let player_dir = app.data_dir.join("server_data").join("Playerdata");
    std::fs::create_dir_all(&player_dir).expect("create player-data directory");
    std::fs::write(
        player_dir.join("playerdata.json"),
        r#"[{"PlayerUID":"uid-known","LastKnownPlayername":"Known Player"}]"#,
    )
    .expect("write player roster");
    assign_version(&app, &cookie, "1.22.7").await;
    let response = send(
        app.router.clone(),
        "POST",
        "/api/server/start",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(response.status(), axum::http::StatusCode::OK);

    let response = send(
        app.router.clone(),
        "POST",
        "/api/players/whitelist",
        Some(json!({"playerName": "known player"}).to_string()),
        Some(&cookie),
    )
    .await;

    assert_eq!(response.status(), axum::http::StatusCode::ACCEPTED);
    wait_for_command_ack(&app, "/whitelist add Known Player").await;
}

#[tokio::test]
async fn whitelist_add_endpoint_should_allow_a_manual_name_not_in_the_roster() {
    let server = ServerConfig {
        port: common::available_tcp_port(),
        stop_timeout_secs: 2,
        child_command: Some(vec![FIXTURE.to_owned()]),
        ..ServerConfig::default()
    };
    let (app, cookie) = app_with_session("http://127.0.0.1:1".to_owned(), Some(server)).await;
    assign_version(&app, &cookie, "1.22.7").await;
    let response = send(
        app.router.clone(),
        "POST",
        "/api/server/start",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(response.status(), axum::http::StatusCode::OK);

    let response = send(
        app.router.clone(),
        "POST",
        "/api/players/whitelist",
        Some(json!({"playerName": "New Arrival"}).to_string()),
        Some(&cookie),
    )
    .await;

    assert_eq!(response.status(), axum::http::StatusCode::ACCEPTED);
    wait_for_command_ack(&app, "/whitelist add New Arrival").await;
}

#[tokio::test]
async fn whitelist_add_endpoint_should_reject_an_already_listed_player() {
    let (app, cookie) = app_with_session("http://127.0.0.1:1".to_owned(), None).await;
    let player_dir = app.data_dir.join("server_data").join("Playerdata");
    std::fs::create_dir_all(&player_dir).expect("create player-data directory");
    std::fs::write(
        player_dir.join("playerdata.json"),
        r#"[{"PlayerUID":"uid-known","LastKnownPlayername":"Known Player"}]"#,
    )
    .expect("write player roster");
    std::fs::write(
        player_dir.join("playerswhitelisted.json"),
        r#"[{"PlayerUID":"uid-known","PlayerName":"Known Player"}]"#,
    )
    .expect("write whitelist snapshot");

    let response = send(
        app.router.clone(),
        "POST",
        "/api/players/whitelist",
        Some(json!({"playerName": "known player"}).to_string()),
        Some(&cookie),
    )
    .await;

    assert_eq!(response.status(), axum::http::StatusCode::CONFLICT);
}

#[tokio::test]
async fn whitelist_mode_endpoint_should_return_server_not_running_when_stopped() {
    let (app, cookie) = app_with_session("http://127.0.0.1:1".to_owned(), None).await;

    let response = send(
        app.router.clone(),
        "PUT",
        "/api/players/whitelist/mode",
        Some(json!({"enabled": true}).to_string()),
        Some(&cookie),
    )
    .await;

    assert_eq!(response.status(), axum::http::StatusCode::CONFLICT);
    let body: Value = serde_json::from_str(&body_string(response).await).expect("error JSON");
    assert_eq!(body["code"], "server_not_running");
}

#[tokio::test]
async fn whitelist_remove_endpoint_should_resolve_player_id_and_dispatch_command() {
    let server = ServerConfig {
        port: common::available_tcp_port(),
        stop_timeout_secs: 2,
        child_command: Some(vec![FIXTURE.to_owned()]),
        ..ServerConfig::default()
    };
    let (app, cookie) = app_with_session("http://127.0.0.1:1".to_owned(), Some(server)).await;
    let player_dir = app.data_dir.join("server_data").join("Playerdata");
    std::fs::create_dir_all(&player_dir).expect("create player-data directory");
    std::fs::write(
        player_dir.join("playerdata.json"),
        r#"[{"PlayerUID":"uid-known","LastKnownPlayername":"Known Player"}]"#,
    )
    .expect("write player roster");
    std::fs::write(
        player_dir.join("playerswhitelisted.json"),
        r#"[{"PlayerUID":"uid-known","PlayerName":"Old Player Name"}]"#,
    )
    .expect("write whitelist snapshot");
    assign_version(&app, &cookie, "1.22.7").await;
    let response = send(
        app.router.clone(),
        "POST",
        "/api/server/start",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(response.status(), axum::http::StatusCode::OK);

    let response = send(
        app.router.clone(),
        "DELETE",
        "/api/players/whitelist/uid-known",
        None,
        Some(&cookie),
    )
    .await;

    assert_eq!(response.status(), axum::http::StatusCode::ACCEPTED);
    wait_for_command_ack(&app, "/whitelist remove Known Player").await;
}

#[tokio::test]
async fn whitelist_mode_endpoint_should_dispatch_the_requested_mode() {
    let server = ServerConfig {
        port: common::available_tcp_port(),
        stop_timeout_secs: 2,
        child_command: Some(vec![FIXTURE.to_owned()]),
        ..ServerConfig::default()
    };
    let (app, cookie) = app_with_session("http://127.0.0.1:1".to_owned(), Some(server)).await;
    assign_version(&app, &cookie, "1.22.7").await;
    let response = send(
        app.router.clone(),
        "POST",
        "/api/server/start",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(response.status(), axum::http::StatusCode::OK);

    let response = send(
        app.router.clone(),
        "PUT",
        "/api/players/whitelist/mode",
        Some(json!({"enabled": false}).to_string()),
        Some(&cookie),
    )
    .await;

    assert_eq!(response.status(), axum::http::StatusCode::ACCEPTED);
    wait_for_command_ack(&app, "/whitelist off").await;
}

#[tokio::test]
async fn kick_endpoint_should_require_an_online_player_and_dispatch_reason() {
    let server = ServerConfig {
        port: common::available_tcp_port(),
        stop_timeout_secs: 2,
        child_command: Some(vec![FIXTURE.to_owned()]),
        ..ServerConfig::default()
    };
    let (app, cookie) = app_with_session("http://127.0.0.1:1".to_owned(), Some(server)).await;
    let player_dir = app.data_dir.join("server_data").join("Playerdata");
    std::fs::create_dir_all(&player_dir).expect("create player-data directory");
    std::fs::write(
        player_dir.join("playerdata.json"),
        r#"[{"PlayerUID":"uid-known","LastKnownPlayername":"Known Player"}]"#,
    )
    .expect("write player roster");

    let response = send(
        app.router.clone(),
        "POST",
        "/api/players/uid-known/kick",
        Some(json!({"reason": "Repeated griefing"}).to_string()),
        Some(&cookie),
    )
    .await;
    assert_eq!(response.status(), axum::http::StatusCode::CONFLICT);

    assign_version(&app, &cookie, "1.22.7").await;
    let response = send(
        app.router.clone(),
        "POST",
        "/api/server/start",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(response.status(), axum::http::StatusCode::OK);
    app.state
        .services
        .server
        .console_write("/fixture-join-spaced\n")
        .await
        .expect("emit player join event");
    wait_for_player_status(&app, &cookie, "online").await;

    let response = send(
        app.router.clone(),
        "POST",
        "/api/players/uid-known/kick",
        Some(json!({"reason": "Repeated griefing"}).to_string()),
        Some(&cookie),
    )
    .await;

    assert_eq!(response.status(), axum::http::StatusCode::ACCEPTED);
    wait_for_command_ack(&app, "/kick Known Player Repeated griefing").await;
}

#[tokio::test]
async fn timed_ban_endpoint_should_dispatch_the_selected_preset_and_reason() {
    let server = ServerConfig {
        port: common::available_tcp_port(),
        stop_timeout_secs: 2,
        child_command: Some(vec![FIXTURE.to_owned()]),
        ..ServerConfig::default()
    };
    let (app, cookie) = app_with_session("http://127.0.0.1:1".to_owned(), Some(server)).await;
    let player_dir = app.data_dir.join("server_data").join("Playerdata");
    std::fs::create_dir_all(&player_dir).expect("create player-data directory");
    std::fs::write(
        player_dir.join("playerdata.json"),
        r#"[{"PlayerUID":"uid-known","LastKnownPlayername":"Known Player"}]"#,
    )
    .expect("write player roster");
    assign_version(&app, &cookie, "1.22.7").await;
    let response = send(
        app.router.clone(),
        "POST",
        "/api/server/start",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(response.status(), axum::http::StatusCode::OK);

    let response = send(
        app.router.clone(),
        "POST",
        "/api/players/uid-known/ban",
        Some(json!({"preset": "one_day"}).to_string()),
        Some(&cookie),
    )
    .await;
    assert_eq!(response.status(), axum::http::StatusCode::BAD_REQUEST);

    let response = send(
        app.router.clone(),
        "POST",
        "/api/players/uid-known/ban",
        Some(json!({"preset": "one_day", "reason": "Repeated griefing"}).to_string()),
        Some(&cookie),
    )
    .await;

    assert_eq!(response.status(), axum::http::StatusCode::ACCEPTED);
    wait_for_command_ack(&app, "/ban Known Player 1 day Repeated griefing").await;
}

#[tokio::test]
async fn permanent_ban_endpoint_should_dispatch_hardban_without_a_reason() {
    let server = ServerConfig {
        port: common::available_tcp_port(),
        stop_timeout_secs: 2,
        child_command: Some(vec![FIXTURE.to_owned()]),
        ..ServerConfig::default()
    };
    let (app, cookie) = app_with_session("http://127.0.0.1:1".to_owned(), Some(server)).await;
    let player_dir = app.data_dir.join("server_data").join("Playerdata");
    std::fs::create_dir_all(&player_dir).expect("create player-data directory");
    std::fs::write(
        player_dir.join("playerdata.json"),
        r#"[{"PlayerUID":"uid-known","LastKnownPlayername":"Known Player"}]"#,
    )
    .expect("write player roster");
    assign_version(&app, &cookie, "1.22.7").await;
    let response = send(
        app.router.clone(),
        "POST",
        "/api/server/start",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(response.status(), axum::http::StatusCode::OK);

    let response = send(
        app.router.clone(),
        "POST",
        "/api/players/uid-known/ban",
        Some(json!({"preset": "permanent"}).to_string()),
        Some(&cookie),
    )
    .await;

    assert_eq!(response.status(), axum::http::StatusCode::ACCEPTED);
    wait_for_command_ack(&app, "/hardban Known Player").await;
}

#[tokio::test]
async fn unban_endpoint_should_resolve_player_id_and_dispatch_command() {
    let server = ServerConfig {
        port: common::available_tcp_port(),
        stop_timeout_secs: 2,
        child_command: Some(vec![FIXTURE.to_owned()]),
        ..ServerConfig::default()
    };
    let (app, cookie) = app_with_session("http://127.0.0.1:1".to_owned(), Some(server)).await;
    let player_dir = app.data_dir.join("server_data").join("Playerdata");
    std::fs::create_dir_all(&player_dir).expect("create player-data directory");
    std::fs::write(
        player_dir.join("playerdata.json"),
        r#"[{"PlayerUID":"uid-known","LastKnownPlayername":"Known Player"}]"#,
    )
    .expect("write player roster");
    std::fs::write(
        player_dir.join("playersbanned.json"),
        r#"[{"PlayerUID":"uid-known","PlayerName":"Old Player Name"}]"#,
    )
    .expect("write ban snapshot");
    assign_version(&app, &cookie, "1.22.7").await;
    let response = send(
        app.router.clone(),
        "POST",
        "/api/server/start",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(response.status(), axum::http::StatusCode::OK);

    let response = send(
        app.router.clone(),
        "DELETE",
        "/api/players/uid-known/ban",
        None,
        Some(&cookie),
    )
    .await;

    assert_eq!(response.status(), axum::http::StatusCode::ACCEPTED);
    wait_for_command_ack(&app, "/unban Known Player").await;
}

#[tokio::test]
async fn set_player_role_endpoint_should_allow_supported_roles_only() {
    let server = ServerConfig {
        port: common::available_tcp_port(),
        stop_timeout_secs: 2,
        child_command: Some(vec![FIXTURE.to_owned()]),
        ..ServerConfig::default()
    };
    let (app, cookie) = app_with_session("http://127.0.0.1:1".to_owned(), Some(server)).await;
    let player_dir = app.data_dir.join("server_data").join("Playerdata");
    std::fs::create_dir_all(&player_dir).expect("create player-data directory");
    let roster_path = player_dir.join("playerdata.json");
    std::fs::write(
        &roster_path,
        r#"[{"PlayerUID":"uid-known","LastKnownPlayername":"Known Player","RoleCode":"custom"}]"#,
    )
    .expect("write player roster");
    assign_version(&app, &cookie, "1.22.7").await;
    let response = send(
        app.router.clone(),
        "POST",
        "/api/server/start",
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(response.status(), axum::http::StatusCode::OK);

    for role_code in [
        "uvisitor",
        "crvisitor",
        "limitedsuplayer",
        "limitedcrplayer",
        "suplayer",
        "crplayer",
        "sumod",
        "crmod",
        "admin",
    ] {
        let response = send(
            app.router.clone(),
            "PUT",
            "/api/players/uid-known/role",
            Some(json!({"roleCode": role_code}).to_string()),
            Some(&cookie),
        )
        .await;
        assert_eq!(
            response.status(),
            axum::http::StatusCode::ACCEPTED,
            "role {role_code} should be accepted"
        );
        wait_for_command_ack(&app, &format!("/player Known Player role {role_code}")).await;
        write_player_role(&roster_path, role_code);
    }

    let response = send(
        app.router.clone(),
        "PUT",
        "/api/players/uid-known/role",
        Some(json!({"roleCode": "admin"}).to_string()),
        Some(&cookie),
    )
    .await;
    assert_eq!(response.status(), axum::http::StatusCode::CONFLICT);

    let response = send(
        app.router.clone(),
        "PUT",
        "/api/players/uid-known/role",
        Some(json!({"roleCode": "custom"}).to_string()),
        Some(&cookie),
    )
    .await;
    assert_eq!(response.status(), axum::http::StatusCode::BAD_REQUEST);
}

fn write_player_role(path: &std::path::Path, role_code: &str) {
    let contents = std::fs::read_to_string(path).expect("read player roster");
    let mut roster: Value = serde_json::from_str(&contents).expect("parse player roster");
    roster[0]["RoleCode"] = json!(role_code);
    std::fs::write(
        path,
        serde_json::to_vec(&roster).expect("serialize player roster"),
    )
    .expect("write player role");
}

async fn wait_for_player_status(app: &common::TestApp, cookie: &str, expected: &str) {
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let response = send(
            app.router.clone(),
            "GET",
            "/api/players",
            None,
            Some(cookie),
        )
        .await;
        assert_eq!(response.status(), axum::http::StatusCode::OK);
        let body: Value = serde_json::from_str(&body_string(response).await).expect("player JSON");
        if body["players"][0]["onlineStatus"] == expected {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "presence never reached {expected}: {body}"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

async fn wait_for_command_ack(app: &common::TestApp, command: &str) {
    let expected = format!("ack: {command}");
    wait_for_log_entry(app, &expected).await;
}

async fn wait_for_log_entry(app: &common::TestApp, expected: &str) -> String {
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let contents = game_log_contents(app);
        if contents.contains(expected) {
            return contents;
        }
        assert!(
            Instant::now() < deadline,
            "command was not acknowledged: {contents}"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

fn game_log_contents(app: &common::TestApp) -> String {
    let logs_dir = app.data_dir.join("server_data").join("Logs");
    let mut pending = vec![logs_dir];
    let mut contents = String::new();
    while let Some(directory) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(directory) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                pending.push(path);
            } else if path
                .file_name()
                .is_some_and(|name| name == "server-main.log")
                && let Ok(log) = std::fs::read_to_string(path)
            {
                contents.push_str(&log);
            }
        }
    }
    contents
}
