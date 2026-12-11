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

fn option_turn(game: &LocalGame, round: &Value, action: &str, status: u16) -> Value {
    let path = format!("/api/options/round/{}/turn", round["id"]);
    let command = json!({"turn": round["turn"], "action": action});
    game.json("POST", &path, Some(&command), status)
}

fn finish_option(game: &LocalGame, mut round: Value) -> Value {
    while !round["finished"].as_bool().unwrap() {
        round = option_turn(game, &round, "wait", 200);
    }
    round
}

#[test]
fn option_buy_debits_cash_and_expiry_pays_intrinsic_without_a_fee() {
    let game = LocalGame::start();
    let (status, page) = game.request("GET", "/options", None);
    assert_eq!(status, 200);
    assert!(page.contains("Волатильность и премия"));
    let first = game.json("POST", "/api/options/round", Some(&json!({})), 201);
    assert_eq!(first["history"].as_array().unwrap().len(), 1);
    let initial_cash = first["cash"].as_i64().unwrap();
    let premium = first["market"]["call"]["ask"].as_i64().unwrap();
    let fee = first["feePerTrade"].as_i64().unwrap();

    assert_eq!(
        option_turn(&game, &first, "close", 422)["code"],
        "noPosition"
    );
    let opened = option_turn(&game, &first, "buyCall", 200);
    assert_eq!(opened["cash"], initial_cash - premium - fee);
    assert_eq!(opened["position"], "call");
    assert_eq!(opened["market"]["future"], first["market"]["future"]);
    assert!(opened["market"]["call"]["mark"].as_i64() > first["market"]["call"]["mark"].as_i64());
    assert_eq!(
        option_turn(&game, &first, "buyCall", 409)["code"],
        "staleTurn"
    );
    assert_eq!(
        option_turn(&game, &opened, "buyPut", 422)["code"],
        "positionOpen"
    );
    let path = format!("/api/options/round/{}", opened["id"]);
    assert_eq!(game.json("GET", &path, None, 200), opened);

    let result = finish_option(&game, opened);
    assert_eq!(result["cash"], initial_cash - premium - fee + 700);
    assert_eq!(result["equity"], result["cash"]);
    assert_eq!(result["fees"], fee);
    assert!(result["position"].is_null());
    assert!(result["market"]["call"]["greeks"].is_null());
    assert_eq!(result["market"]["call"]["timeValue"], 0);
    assert_eq!(
        result["trades"][1],
        json!({
            "step": 5, "series": 1, "contract": "call", "strike": 100,
            "kind": "expired", "quantity": 1, "price": 700, "fee": 0, "cashDelta": 700
        })
    );
    assert_eq!(option_turn(&game, &result, "wait", 409)["code"], "finished");
}

#[test]
fn a_put_can_be_sold_at_bid_or_expire_worthless() {
    let game = LocalGame::start();
    let empty = json!({});
    let first = game.json("POST", "/api/options/round", Some(&empty), 201);
    let opened = option_turn(&game, &first, "buyPut", 200);
    let bid = opened["market"]["put"]["bid"].as_i64().unwrap();
    let fee = opened["feePerTrade"].as_i64().unwrap();
    let cash = opened["cash"].as_i64().unwrap();
    let closed = option_turn(&game, &opened, "close", 200);
    assert_eq!(closed["cash"], cash + bid - fee);
    assert_eq!(closed["trades"][1]["kind"], "sold");
    assert_eq!(closed["trades"][1]["price"], bid);
    assert!(closed["position"].is_null());
    assert_eq!(
        finish_option(&game, closed)["trades"]
            .as_array()
            .unwrap()
            .len(),
        2
    );

    let next = game.json("POST", "/api/options/round", Some(&empty), 201);
    let opened = option_turn(&game, &next, "buyPut", 200);
    let cash = opened["cash"].clone();
    let expired = finish_option(&game, opened);
    assert_eq!(expired["cash"], cash);
    assert_eq!(expired["fees"], fee);
    assert_eq!(expired["trades"][1]["kind"], "expired");
    assert_eq!(expired["trades"][1]["price"], 0);
}

#[test]
fn short_call_uses_the_option_account_and_pays_expiry_obligation() {
    let game = LocalGame::start();
    let first = game.json("POST", "/api/options/round", Some(&json!({})), 201);
    let cash = first["cash"].as_i64().unwrap();
    let bid = first["market"]["call"]["bid"].as_i64().unwrap();
    let fee = first["feePerTrade"].as_i64().unwrap();
    let short = option_turn(&game, &first, "sellCall", 200);
    assert_eq!(short["position"], "call");
    assert_eq!(short["quantity"], -1);
    assert_eq!(short["cash"], cash + bid - fee);
    assert_eq!(short["collateral"], 18_000);
    assert_eq!(
        short["marketValue"],
        -short["market"]["call"]["mark"].as_i64().unwrap()
    );
    assert_eq!(
        short["equity"],
        short["cash"].as_i64().unwrap() + short["marketValue"].as_i64().unwrap()
    );
    assert_eq!(
        option_turn(&game, &short, "sellPut", 422)["code"],
        "positionOpen"
    );
    let result = finish_option(&game, short);
    assert_eq!(result["cash"], cash + bid - fee - 700);
    assert_eq!(result["equity"], result["cash"]);
    assert_eq!(result["quantity"], 0);
    assert_eq!(result["collateral"], 0);
    assert_eq!(result["marketValue"], 0);
    assert_eq!(result["trades"][1]["kind"], "expiredShort");
    assert_eq!(result["trades"][1]["price"], 700);
    assert_eq!(result["fees"], fee);
}

#[test]
fn short_put_is_bought_back_at_ask_and_reserve_is_released() {
    let game = LocalGame::start();
    let first = game.json("POST", "/api/options/round", Some(&json!({})), 201);
    let short = option_turn(&game, &first, "sellPut", 200);
    let ask = short["market"]["put"]["ask"].as_i64().unwrap();
    let fee = short["feePerTrade"].as_i64().unwrap();
    let closed = option_turn(&game, &short, "close", 200);
    assert_eq!(closed["cash"], short["cash"].as_i64().unwrap() - ask - fee);
    assert_eq!(closed["trades"][1]["kind"], "covered");
    assert_eq!(closed["trades"][1]["price"], ask);
    assert_eq!(closed["quantity"], 0);
    assert_eq!(closed["collateral"], 0);
    assert_eq!(closed["equity"], closed["cash"]);
    assert_eq!(closed["fees"], 2 * fee);
}

#[test]
fn premium_attribution_reconciles_every_observed_frame() {
    let game = LocalGame::start();
    let mut previous = game.json("POST", "/api/options/round", Some(&json!({})), 201);
    assert!(previous["attribution"].is_null());
    while !previous["finished"].as_bool().unwrap() {
        let next = option_turn(&game, &previous, "wait", 200);
        for kind in ["call", "put"] {
            let factors = &next["attribution"][kind];
            let price = factors["price"].as_i64().unwrap();
            let time = factors["time"].as_i64().unwrap();
            let vol = factors["volatility"].as_i64().unwrap();
            let total = factors["total"].as_i64().unwrap();
            assert_eq!(price + time + vol, total);
            assert_eq!(
                total,
                next["market"][kind]["mark"].as_i64().unwrap()
                    - previous["market"][kind]["mark"].as_i64().unwrap()
            );
            if next["turn"] == 1 {
                assert_eq!(price, 0);
                assert!(time < 0);
                assert!(vol > 0);
                assert!(total > 0);
                assert!(next["market"][kind]["greeks"]["gamma"].as_f64().unwrap() > 0.0);
                assert!(
                    next["market"][kind]["greeks"]["rhoPerPoint"]
                        .as_f64()
                        .unwrap()
                        < 0.0
                );
            }
            if next["finished"] == true {
                assert_eq!(vol, 0);
                assert!(next["market"][kind]["greeks"].is_null());
            }
        }
        previous = next;
    }
}

fn series_turn(game: &LocalGame, round: &Value, action: &str, series: u32, quantity: Option<u32>, status: u16) -> Value {
    let path = format!("/api/options/round/{}/turn", round["id"]);
    let mut command = json!({"turn": round["turn"], "action": action, "series": series});
    if let Some(quantity) = quantity {
        command["quantity"] = json!(quantity);
    }
    game.json("POST", &path, Some(&command), status)
}

fn series_row(round: &Value, id: u32) -> &Value {
    round["board"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == id)
        .unwrap()
}

#[test]
fn option_board_has_six_distinct_series_and_exact_expiry_quotes() {
    let game = LocalGame::start();
    let first = game.json("POST", "/api/options/round", Some(&json!({})), 201);
    assert_eq!(first["board"].as_array().unwrap().len(), 6);
    for id in 1..=6 {
        assert_eq!(series_row(&first, id)["quantity"], 0);
        assert!(series_row(&first, id)["greeks"].is_object());
    }
    assert_eq!(series_row(&first, 1)["mark"], first["market"]["call"]["mark"]);
    assert_eq!(series_row(&first, 2)["mark"], first["market"]["put"]["mark"]);
    let result = finish_option(&game, first);
    for (id, payoff) in [(1, 700), (2, 0), (3, 1200), (4, 0), (5, 200), (6, 0)] {
        let row = series_row(&result, id);
        assert_eq!(row["mark"], payoff);
        assert_eq!(row["intrinsic"], payoff);
        assert!(row["greeks"].is_null());
    }
}

#[test]
fn multi_series_cash_and_expiry_reconcile_with_the_ledger() {
    let game = LocalGame::start();
    let first = game.json("POST", "/api/options/round", Some(&json!({})), 201);
    let cash = first["cash"].as_i64().unwrap();
    let fee = first["feePerTrade"].as_i64().unwrap();
    let ask = series_row(&first, 3)["ask"].as_i64().unwrap();
    let long = series_turn(&game, &first, "buy", 3, Some(2), 200);
    let bid = series_row(&long, 5)["bid"].as_i64().unwrap();
    assert!(bid > 0);
    let spread = series_turn(&game, &long, "sell", 5, Some(2), 200);
    assert_eq!(spread["grossQuantity"], 4);
    assert_eq!(spread["positionCount"], 2);
    assert_eq!(series_row(&spread, 3)["quantity"], 2);
    assert_eq!(series_row(&spread, 5)["quantity"], -2);
    assert_eq!(spread["cash"], cash - 2 * ask + 2 * bid - 4 * fee);
    assert_eq!(spread["collateral"], 36_000);
    let expected_value = 2 * series_row(&spread, 3)["mark"].as_i64().unwrap()
        - 2 * series_row(&spread, 5)["mark"].as_i64().unwrap();
    assert_eq!(spread["marketValue"], expected_value);
    assert_eq!(spread["equity"], spread["cash"].as_i64().unwrap() + expected_value);
    let path = format!("/api/options/round/{}", spread["id"]);
    assert_eq!(
        series_turn(&game, &spread, "buy", 2, Some(1), 422)["code"],
        "positionLimit"
    );
    assert_eq!(game.json("GET", &path, None, 200), spread);
    let result = finish_option(&game, spread);
    assert_eq!(result["grossQuantity"], 0);
    assert_eq!(result["collateral"], 0);
    assert_eq!(result["cash"], cash - 2 * ask + 2 * bid - 4 * fee + 2000);
    assert_eq!(result["trades"][2]["cashDelta"], 2400);
    assert_eq!(result["trades"][3]["cashDelta"], -400);
    assert_eq!(result["fees"], 4 * fee);
}

#[test]
fn series_partial_close_reversal_and_close_preserve_cash_flows() {
    let game = LocalGame::start();
    let first = game.json("POST", "/api/options/round", Some(&json!({})), 201);
    let long = series_turn(&game, &first, "buy", 1, Some(3), 200);
    let reduced = series_turn(&game, &long, "sell", 1, Some(1), 200);
    assert_eq!(series_row(&reduced, 1)["quantity"], 2);
    assert_eq!(reduced["trades"][1]["kind"], "sold");
    let reversed = series_turn(&game, &reduced, "sell", 1, Some(3), 200);
    assert_eq!(series_row(&reversed, 1)["quantity"], -1);
    assert_eq!(reversed["collateral"], 18_000);
    assert_eq!(reversed["trades"][2]["kind"], "reversedShort");
    let closed = series_turn(&game, &reversed, "closeSeries", 1, None, 200);
    assert_eq!(closed["grossQuantity"], 0);
    assert_eq!(closed["collateral"], 0);
    assert_eq!(closed["fees"], 240);
    let flow: i64 = closed["trades"].as_array().unwrap().iter().map(|trade| {
        trade["cashDelta"].as_i64().unwrap() - trade["fee"].as_i64().unwrap()
    }).sum();
    assert_eq!(closed["cash"], first["cash"].as_i64().unwrap() + flow);
}

#[test]
fn malformed_series_orders_do_not_consume_a_turn() {
    let game = LocalGame::start();
    let first = game.json("POST", "/api/options/round", Some(&json!({})), 201);
    let path = format!("/api/options/round/{}", first["id"]);
    for (action, series, quantity, code, status) in [
        ("buy", 99, Some(1), "order", 400),
        ("buy", 1, Some(0), "order", 400),
        ("sell", 2, Some(5), "order", 400),
        ("buy", 1, None, "order", 400),
        ("wait", 1, None, "order", 400),
        ("closeSeries", 1, Some(1), "order", 400),
        ("closeSeries", 1, None, "noPosition", 422),
    ] {
        assert_eq!(
            series_turn(&game, &first, action, series, quantity, status)["code"],
            code
        );
        assert_eq!(game.json("GET", &path, None, 200), first);
    }
}
