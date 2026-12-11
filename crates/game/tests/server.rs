use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

struct LocalGame {
    process: Child,
    address: String,
}

impl LocalGame {
    fn start() -> Self {
        let process = Command::new(env!("CARGO_BIN_EXE_condor-game"))
            .args(["--port", "0"])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut game = Self {
            process,
            address: String::new(),
        };
        let mut stdout = BufReader::new(game.process.stdout.take().unwrap());
        stdout.read_line(&mut game.address).unwrap();
        game.address = game
            .address
            .trim()
            .strip_prefix("http://")
            .unwrap()
            .to_owned();
        assert!(game.address.starts_with("127.0.0.1:"));
        game
    }

    fn request(&self, method: &str, path: &str, body: Option<&Value>) -> (u16, String) {
        let mut socket = TcpStream::connect(&self.address).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let body = body.map(Value::to_string).unwrap_or_default();
        write!(
            socket,
            "{method} {path} HTTP/1.1\r\nHost: {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            self.address,
            body.len(),
        )
        .unwrap();
        let mut text = String::new();
        socket.read_to_string(&mut text).unwrap();
        let (headers, response) = text.split_once("\r\n\r\n").unwrap();
        let status = headers
            .lines()
            .next()
            .unwrap()
            .split_whitespace()
            .nth(1)
            .unwrap()
            .parse()
            .unwrap();
        (status, response.to_owned())
    }

    fn json(&self, method: &str, path: &str, body: Option<&Value>, status: u16) -> Value {
        let (actual, response) = self.request(method, path, body);
        assert_eq!(actual, status, "{response}");
        serde_json::from_str(&response).unwrap()
    }
}

impl Drop for LocalGame {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

#[test]
fn local_server_serves_assets_and_runs_independent_rounds() {
    let game = LocalGame::start();
    for (path, expected) in [
        ("/", "id=\"chart\""),
        ("/game.css", ".play-layout"),
        ("/game.js", "async function play"),
    ] {
        let (status, asset) = game.request("GET", path, None);
        assert_eq!(status, 200);
        assert!(asset.contains(expected), "{path}");
    }

    let missions = game.json("GET", "/api/missions", None, 200);
    assert_eq!(missions.as_array().unwrap().len(), 6);
    assert!(missions[0].get("prices").is_none());
    let first = game.json(
        "POST",
        "/api/round",
        Some(&json!({"mission": "reversal"})),
        201,
    );
    let other = game.json(
        "POST",
        "/api/round",
        Some(&json!({"mission": "breakout"})),
        201,
    );
    assert_ne!(first["id"], other["id"]);
    assert_eq!(first["samples"].as_array().unwrap().len(), 1);
    assert!(first["debrief"].is_null());
    let turn = format!("/api/round/{}/turn", first["id"]);
    let command = json!({"turn": 0, "action": "buy", "quantity": 2});
    let next = game.json("POST", &turn, Some(&command), 200);
    assert_eq!(next["turn"], 1);
    assert_eq!(next["pnl"], 340);
    assert_eq!(next["trades"][0]["price"], 101);
    assert_eq!(
        game.json("POST", &turn, Some(&command), 409)["code"],
        "staleTurn"
    );
    let other_url = format!("/api/round/{}", other["id"]);
    assert_eq!(game.json("GET", &other_url, None, 200), other);
}

#[test]
fn finished_round_explains_costs_and_the_exact_drawdown() {
    let game = LocalGame::start();
    let first = game.json(
        "POST",
        "/api/round",
        Some(&json!({"mission": "reversal"})),
        201,
    );
    let path = format!("/api/round/{}", first["id"]);
    let turn = format!("{path}/turn");
    let mut result = game.json(
        "POST",
        &turn,
        Some(&json!({
            "turn": 0, "action": "buy", "quantity": 2
        })),
        200,
    );
    let turns = result["mission"]["turns"].as_u64().unwrap();
    for step in 1..turns {
        result = game.json(
            "POST",
            &turn,
            Some(&json!({"turn": step, "action": "wait"})),
            200,
        );
    }
    assert_eq!(result["position"], 0);
    assert_eq!(result["pnl"], 1680);
    assert_eq!(
        result["debrief"],
        json!({
            "profitReached": false,
            "drawdownWithinLimit": true,
            "pnlBeforeCosts": 2200,
            "spreadCost": 400,
            "fees": 120,
            "worstDrawdown": {
                "peakStep": 3,
                "peakEquity": 101340,
                "troughStep": 8,
                "troughEquity": 98740
            }
        })
    );
    assert_eq!(game.json("GET", &path, None, 200), result);
}

#[test]
fn seeded_round_can_be_repeated_without_exposing_its_code_during_play() {
    let game = LocalGame::start();
    let mut first = game.json(
        "POST",
        "/api/round",
        Some(&json!({"mission": "variable"})),
        201,
    );
    let steps = first["mission"]["turns"].as_u64().unwrap();
    let path = format!("/api/round/{}/turn", first["id"]);
    for turn in 0..steps {
        assert!(first["replaySeed"].is_null());
        assert_eq!(first["samples"].as_array().unwrap().len() as u64, turn + 1);
        first = game.json(
            "POST",
            &path,
            Some(&json!({"turn": turn, "action": "wait"})),
            200,
        );
    }
    let seed = first["replaySeed"].as_u64().unwrap();
    let mut second = game.json(
        "POST",
        "/api/round",
        Some(&json!({"mission": "variable", "seed": seed})),
        201,
    );
    assert_ne!(first["id"], second["id"]);
    let path = format!("/api/round/{}/turn", second["id"]);
    for turn in 0..steps {
        assert!(second["replaySeed"].is_null());
        assert_eq!(
            second["samples"][turn as usize],
            first["samples"][turn as usize]
        );
        second = game.json(
            "POST",
            &path,
            Some(&json!({"turn": turn, "action": "wait"})),
            200,
        );
    }
    assert_eq!(first["replaySeed"], second["replaySeed"]);
    assert_eq!(first["samples"], second["samples"]);
    assert_eq!(first["debrief"], second["debrief"]);

    let invalid = json!({"mission": "reversal", "seed": 0});
    assert_eq!(
        game.json("POST", "/api/round", Some(&invalid), 400)["code"],
        "seed"
    );
    let overflow = json!({"mission": "variable", "seed": u64::from(u32::MAX) + 1});
    assert_eq!(
        game.json("POST", "/api/round", Some(&overflow), 400)["code"],
        "body"
    );
}

fn wait_to_end(game: &LocalGame, mut round: Value) -> Value {
    let path = format!("/api/round/{}/turn", round["id"]);
    let start = round["turn"].as_u64().unwrap();
    let end = round["mission"]["turns"].as_u64().unwrap();
    for turn in start..end {
        assert!(round["comparison"].is_null());
        round = game.json(
            "POST",
            &path,
            Some(&json!({"turn": turn, "action": "wait"})),
            200,
        );
    }
    round
}

#[test]
fn same_market_review_compares_finished_independent_attempts() {
    let game = LocalGame::start();
    let first = game.json(
        "POST",
        "/api/round",
        Some(&json!({"mission": "reversal"})),
        201,
    );
    let path = format!("/api/round/{}", first["id"]);
    let replay = format!("{path}/replay");
    let empty = json!({});
    assert_eq!(
        game.json("POST", &replay, Some(&empty), 409)["code"],
        "replayUnavailable"
    );
    let command = json!({"turn": 0, "action": "buy", "quantity": 2});
    let previous = wait_to_end(
        &game,
        game.json("POST", &format!("{path}/turn"), Some(&command), 200),
    );
    let restart = game.json("POST", &replay, Some(&empty), 201);
    assert_eq!(
        restart["id"].as_u64(),
        Some(first["id"].as_u64().unwrap() + 1)
    );
    assert_eq!(restart["turn"], 0);
    assert_eq!(restart["equity"], first["equity"]);
    assert_eq!(restart["trades"], json!([]));
    let current = wait_to_end(&game, restart);
    let comparison = &current["comparison"];
    assert_eq!(
        comparison["previous"]["metrics"],
        json!({"pnl": 1680, "maxDrawdown": 2600, "costs": 520})
    );
    assert_eq!(
        comparison["current"],
        json!({"pnl": 0, "maxDrawdown": 0, "costs": 0})
    );
    let prior_samples = previous["samples"].as_array().unwrap();
    assert_eq!(
        comparison["previous"]["equity"],
        Value::Array(
            prior_samples
                .iter()
                .map(|sample| sample["equity"].clone())
                .collect()
        )
    );
    for (old, new) in prior_samples
        .iter()
        .zip(current["samples"].as_array().unwrap())
    {
        assert_eq!(old["price"], new["price"]);
    }
    assert_eq!(game.json("GET", &path, None, 200), previous);
    assert_eq!(
        game.json("GET", &format!("/api/round/{}", current["id"]), None, 200),
        current
    );
}

#[test]
fn daily_market_and_repeats_keep_the_original_utc_day() {
    let game = LocalGame::start();
    let command = json!({"mission": "daily"});
    let first = game.json("POST", "/api/round", Some(&command), 201);
    let second = game.json("POST", "/api/round", Some(&command), 201);
    assert!(first["dailyDay"].is_u64());
    assert!(first["replaySeed"].is_null());
    assert_ne!(first["recordKey"], second["recordKey"]);
    let first_path = format!("/api/round/{}", first["id"]);
    let finished = wait_to_end(&game, first);
    let other = wait_to_end(&game, second);
    if finished["dailyDay"] == other["dailyDay"] {
        assert_eq!(finished["samples"], other["samples"]);
    }

    let replay = game.json(
        "POST",
        &format!("{first_path}/replay"),
        Some(&json!({})),
        201,
    );
    assert_eq!(replay["dailyDay"], finished["dailyDay"]);
    assert_ne!(replay["recordKey"], finished["recordKey"]);
    let repeated = wait_to_end(&game, replay);
    assert_eq!(repeated["samples"], finished["samples"]);
}

#[test]
fn record_keys_distinguish_attempts_across_server_restarts() {
    let command = json!({"mission": "tutorial"});
    let first_server = LocalGame::start();
    let first = first_server.json("POST", "/api/round", Some(&command), 201);
    let path = format!("/api/round/{}", first["id"]);
    assert_eq!(
        first_server.json("GET", &path, None, 200)["recordKey"],
        first["recordKey"]
    );
    drop(first_server);

    let second_server = LocalGame::start();
    let second = second_server.json("POST", "/api/round", Some(&command), 201);
    assert_eq!(first["id"], second["id"]);
    assert_ne!(first["recordKey"], second["recordKey"]);
}

#[test]
fn finished_round_reports_fixed_reference_strategies() {
    let game = LocalGame::start();
    let first = game.json(
        "POST",
        "/api/round",
        Some(&json!({"mission": "reversal"})),
        201,
    );
    assert!(first["benchmarks"].is_null());
    let path = format!("/api/round/{}", first["id"]);
    let command = json!({"turn": 0, "action": "buy", "quantity": 2});
    let next = game.json("POST", &format!("{path}/turn"), Some(&command), 200);
    assert!(next["benchmarks"].is_null());
    let result = wait_to_end(&game, next);
    assert_eq!(
        result["benchmarks"],
        json!([
            {
                "strategy": "player",
                "pnl": 1680,
                "maxDrawdown": 2600,
                "costs": 520,
                "won": false
            },
            {
                "strategy": "noTrade",
                "pnl": 0,
                "maxDrawdown": 0,
                "costs": 0,
                "won": false
            },
            {
                "strategy": "buyHold",
                "pnl": 840,
                "maxDrawdown": 1300,
                "costs": 260,
                "won": false
            },
            {
                "strategy": "sellHold",
                "pnl": -1360,
                "maxDrawdown": 1730,
                "costs": 260,
                "won": false
            }
        ])
    );
    assert_eq!(game.json("GET", &path, None, 200), result);
}

#[test]
fn same_seed_keeps_benchmarks_independent_of_player_actions() {
    let game = LocalGame::start();
    let request = json!({"mission": "variable", "seed": 12345});
    let first = game.json("POST", "/api/round", Some(&request), 201);
    let second = game.json("POST", "/api/round", Some(&request), 201);
    assert!(first["benchmarks"].is_null());
    assert!(second["benchmarks"].is_null());
    let path = format!("/api/round/{}/turn", second["id"]);
    let command = json!({"turn": 0, "action": "sell", "quantity": 1});
    let second = game.json("POST", &path, Some(&command), 200);
    assert!(second["benchmarks"].is_null());
    let first = wait_to_end(&game, first);
    let second = wait_to_end(&game, second);
    let a = first["benchmarks"].as_array().unwrap();
    let b = second["benchmarks"].as_array().unwrap();
    assert_eq!(&a[1..], &b[1..]);
    assert_eq!(a[0]["pnl"], 0);
    assert_eq!(b[0]["pnl"], second["pnl"]);
    assert_eq!(b[0]["pnl"], b[3]["pnl"]);
    assert_eq!(b[0]["maxDrawdown"], b[3]["maxDrawdown"]);
    assert_eq!(b[0]["costs"], b[3]["costs"]);
}

fn margin_round(game: &LocalGame, quantity: u32) -> Value {
    let first = game.json(
        "POST",
        "/api/round",
        Some(&json!({"mission": "margin"})),
        201,
    );
    assert_eq!(first["risk"]["marginPerContract"], 12500);
    assert_eq!(first["risk"]["forcedContracts"], 0);
    let path = format!("/api/round/{}/turn", first["id"]);
    let mut next = game.json(
        "POST",
        &path,
        Some(&json!({"turn": 0, "action": "buy", "quantity": quantity})),
        200,
    );
    for turn in 1..4 {
        assert_eq!(next["risk"]["marginPerContract"], 12500);
        next = game.json(
            "POST",
            &path,
            Some(&json!({"turn": turn, "action": "wait"})),
            200,
        );
    }
    assert_eq!(next["turn"], 4);
    assert_eq!(next["price"], 107);
    assert_eq!(next["risk"]["marginPerContract"], 40000);
    next
}

#[test]
fn unchanged_price_margin_shock_liquidates_four_contracts() {
    let game = LocalGame::start();
    let result = margin_round(&game, 4);
    assert_eq!(result["position"], 0);
    assert_eq!(result["equity"], 101760);
    assert_eq!(result["fees"], 240);
    assert_eq!(result["risk"]["forcedContracts"], 4);
    assert_eq!(result["risk"]["lastTrigger"]["equity"], 102280);
    assert_eq!(result["risk"]["lastTrigger"]["maintenance"], 120000);
    assert_eq!(result["trades"][1]["step"], 4);
    assert_eq!(result["trades"][1]["price"], 106);
    let path = format!("/api/round/{}", result["id"]);
    assert_eq!(game.json("GET", &path, None, 200), result);
    let finished = wait_to_end(&game, result);
    assert_eq!(finished["risk"]["forcedContracts"], 4);
    assert_eq!(finished["risk"]["marginPerContract"], 12500);
    assert_eq!(finished["benchmarks"].as_array().unwrap().len(), 4);
}

#[test]
fn margin_deficit_is_not_automatic_liquidation() {
    let game = LocalGame::start();
    let result = margin_round(&game, 3);
    assert_eq!(result["position"], 3);
    assert_eq!(result["risk"]["status"], "deficit");
    assert_eq!(result["risk"]["maintenance"], 90000);
    assert_eq!(result["risk"]["free"], -18290);
    assert_eq!(result["risk"]["forcedContracts"], 0);
    let path = format!("/api/round/{}/turn", result["id"]);
    let next = game.json(
        "POST",
        &path,
        Some(&json!({"turn": 4, "action": "sell", "quantity": 1})),
        200,
    );
    assert_eq!(next["position"], 2);
    assert_eq!(next["risk"]["status"], "healthy");
    assert_eq!(next["risk"]["forcedContracts"], 0);
}

#[test]
fn two_contracts_retain_a_margin_reserve() {
    let game = LocalGame::start();
    let result = margin_round(&game, 2);
    assert_eq!(result["position"], 2);
    assert_eq!(result["risk"]["status"], "healthy");
    assert_eq!(result["risk"]["free"], 21140);
    assert_eq!(result["risk"]["forcedContracts"], 0);
}

fn finish_options(game: &LocalGame, mut round: Value) -> Value {
    let path = format!("/api/options/round/{}/turn", round["id"]);
    let turns = round["turns"].as_u64().unwrap();
    let turn = round["turn"].as_u64().unwrap();
    for step in turn..turns {
        round = game.json(
            "POST",
            &path,
            Some(&json!({"turn": step, "action": "wait"})),
            200,
        );
    }
    round
}

#[test]
fn option_round_buys_call_and_settles_without_double_premium() {
    let game = LocalGame::start();
    assert_eq!(game.request("GET", "/options", None).0, 200);
    assert_eq!(game.request("GET", "/options.js", None).0, 200);
    let initial = game.json("POST", "/api/options/round", Some(&json!({})), 201);
    assert_eq!(initial["board"].as_array().unwrap().len(), 6);
    assert_eq!(initial["samples"].as_array().unwrap().len(), 1);
    assert_eq!(initial["daysLeft"], 56);
    assert_eq!(initial["board"][1]["mark"], 5);
    assert_eq!(initial["board"][1]["ask"], 6);
    let path = format!("/api/options/round/{}", initial["id"]);
    let turn = format!("{path}/turn");
    let buy = json!({"turn": 0, "action": "buy", "series": 2, "quantity": 1});
    let next = game.json("POST", &turn, Some(&buy), 200);
    assert_eq!(next["cash"], 99370);
    assert_eq!(next["board"][1]["position"], 1);
    assert_eq!(next["trades"][0]["premiumCash"], -600);
    assert_eq!(next["daysLeft"], 49);
    assert_eq!(next["settlements"], json!([]));
    assert_eq!(game.json("POST", &turn, Some(&buy), 409)["code"], "staleTurn");
    assert_eq!(game.json("GET", &path, None, 200), next);
    let result = finish_options(&game, next);
    assert_eq!(result["finished"], true);
    assert_eq!(result["underlying"], 115);
    assert_eq!(result["cash"], 100870);
    assert_eq!(result["equity"], result["cash"]);
    assert_eq!(result["pnl"], 870);
    assert_eq!(result["board"][1]["position"], 0);
    assert!(result["board"][1]["ask"].is_null());
    assert_eq!(result["settlements"][0]["cashDelta"], 1500);
    assert_eq!(result["marketValue"], 0);
    assert_eq!(result["collateral"], 0);
    let last = json!({"turn": 8, "action": "wait"});
    assert_eq!(game.json("POST", &turn, Some(&last), 409)["code"], "finished");
    assert_eq!(game.json("GET", &path, None, 200), result);
}

#[test]
fn option_short_put_credits_premium_and_releases_collateral() {
    let game = LocalGame::start();
    let initial = game.json("POST", "/api/options/round", Some(&json!({})), 201);
    let turn = format!("/api/options/round/{}/turn", initial["id"]);
    assert_eq!(initial["board"][4]["bid"], 4);
    let sell = json!({"turn": 0, "action": "sell", "series": 5, "quantity": 1});
    let next = game.json("POST", &turn, Some(&sell), 200);
    assert_eq!(next["cash"], 100370);
    assert_eq!(next["board"][4]["position"], -1);
    assert_eq!(next["collateral"], 18000);
    let result = finish_options(&game, next);
    assert_eq!(result["cash"], 100370);
    assert_eq!(result["pnl"], 370);
    assert_eq!(result["collateral"], 0);
    assert_eq!(result["settlements"][0]["cashDelta"], 0);
}

#[test]
fn invalid_option_orders_do_not_advance_the_market() {
    let game = LocalGame::start();
    let initial = game.json("POST", "/api/options/round", Some(&json!({})), 201);
    let path = format!("/api/options/round/{}", initial["id"]);
    let turn = format!("{path}/turn");
    let invalid = json!({"turn": 0, "action": "buy", "series": 99, "quantity": 1});
    assert_eq!(game.json("POST", &turn, Some(&invalid), 400)["code"], "order");
    assert_eq!(game.json("GET", &path, None, 200), initial);
    let buy = json!({"turn": 0, "action": "buy", "series": 2, "quantity": 4});
    let next = game.json("POST", &turn, Some(&buy), 200);
    let extra = json!({"turn": 1, "action": "buy", "series": 5, "quantity": 1});
    assert_eq!(
        game.json("POST", &turn, Some(&extra), 422)["code"],
        "positionLimit"
    );
    assert_eq!(game.json("GET", &path, None, 200), next);
    let close = json!({"turn": 1, "action": "close", "series": 2});
    let closed = game.json("POST", &turn, Some(&close), 200);
    assert_eq!(closed["board"][1]["position"], 0);
    assert_eq!(closed["marketValue"], 0);
    assert_eq!(closed["trades"][1]["quantity"], -4);
}
