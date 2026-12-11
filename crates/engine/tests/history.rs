use condor_engine::{BookConfig, Error, Event, ExpirySpec, History, InstrumentSpec, OrderKind};
use condor_engine::{OrderStatus, Replay, ReplayError, SettlementKind, Terminal};
use condor_ledger::{Contract, Side};
use condor_market::Scenario;

fn terminal() -> Terminal {
    let mut terminal = Terminal::new(17, 10_000).unwrap();
    let spec = InstrumentSpec {
        contract: Contract::new(10).unwrap(),
        margin_per_contract: 50,
        fee_per_contract: 1,
        scenario: Scenario {
            initial: 100,
            floor: -500,
            ceiling: 500,
            drift: 70,
            volatility: 20,
        },
    };
    let book = BookConfig {
        half_spread: 1,
        spacing: 1,
        levels: 2,
        depth: 10,
    };
    terminal.register(1, spec, book).unwrap();
    terminal
}

fn history(rows: &str) -> History {
    History::from_csv(&format!("timestamp,instrument,price_ticks\n{rows}")).unwrap()
}

#[test]
fn historical_marks_drive_limits_expiry_and_exact_cash() {
    let mut terminal = terminal();
    terminal
        .configure_expiry(
            1,
            ExpirySpec {
                step: 2,
                kind: SettlementKind::Cash,
            },
        )
        .unwrap();
    let history = history("1,1,100\n7,1,93\n42,1,112");
    let mut replay = Replay::new(history, terminal).unwrap();
    let pending = replay
        .submit(1, Side::Long, OrderKind::Limit { price: 95 }, 1)
        .unwrap();
    assert_eq!(pending.status, OrderStatus::Working);
    assert!(replay.advance().unwrap());
    assert_eq!(replay.frame().timestamp, 7);
    assert_eq!(
        replay.terminal().order(pending.id).unwrap().status,
        OrderStatus::Filled
    );
    assert!(replay.advance().unwrap());
    assert_eq!(replay.terminal().settlement(1).unwrap().final_vm, 180);
    let simulator = replay.terminal().simulator();
    assert_eq!(simulator.price(1).unwrap(), 112);
    assert_eq!(simulator.snapshot().unwrap().cash, 10_179);
    assert!(simulator.journal().iter().any(|record| matches!(
        record.event,
        Event::HistoricalTick {
            timestamp: 42,
            step: 2,
            ..
        }
    )));
    assert!(!replay.advance().unwrap());
}

#[test]
fn repeated_sessions_are_identical_and_bad_frames_roll_back() {
    let history = history("1,1,100\n5,1,105\n9,1,501");
    let mut replay = Replay::new(history, terminal()).unwrap();
    replay.submit(1, Side::Long, OrderKind::Market, 1).unwrap();
    let mut repeated = replay.clone();
    assert_eq!(replay.advance(), repeated.advance());
    assert_eq!(replay, repeated);
    assert_eq!(
        replay.advance(),
        Err(ReplayError::Engine(Error::Market(
            condor_market::Error::InvalidInput
        )))
    );
    assert_eq!(replay, repeated);
}

#[test]
fn csv_validates_order_columns_and_duplicate_instruments() {
    let cases = [
        ("time,id,price\n1,1,100", ReplayError::InvalidHeader),
        (
            "timestamp,instrument,price_ticks\n1,1,100\n1,1,103",
            ReplayError::InvalidRow(3),
        ),
        (
            "timestamp,instrument,price_ticks\n1,1,100,0",
            ReplayError::InvalidRow(2),
        ),
        (
            "timestamp,instrument,price_ticks\n2,1,100\n1,1,103",
            ReplayError::InvalidTimeline,
        ),
    ];
    for (input, error) in cases {
        assert_eq!(History::from_csv(input), Err(error));
    }
}

#[test]
fn replay_requires_a_fresh_terminal_with_matching_initial_prices() {
    assert!(Replay::new(history("1,1,99"), terminal()).is_err());
    let mut started = terminal();
    started
        .submit(1, Side::Long, OrderKind::Limit { price: 80 }, 1)
        .unwrap();
    assert_eq!(
        Replay::new(history("1,1,100"), started),
        Err(ReplayError::Engine(Error::AlreadyStarted))
    );
}

#[test]
fn historical_margin_update_and_liquidation_share_one_atomic_frame() {
    use condor_engine::{LiquidationMode, RiskEvent, RiskPolicy};
    use std::collections::BTreeMap;

    let mut terminal = terminal();
    terminal
        .configure_risk(RiskPolicy::new(7_500, LiquidationMode::Automatic).unwrap())
        .unwrap();
    let mut replay = Replay::new(history("1,1,100\n7,1,100"), terminal).unwrap();
    replay.submit(1, Side::Long, OrderKind::Market, 2).unwrap();
    let before = replay.clone();
    assert_eq!(
        replay.advance_with_margins(&BTreeMap::from([(1, 8_000), (99, 1)])),
        Err(ReplayError::Engine(Error::UnknownInstrument))
    );
    assert_eq!(replay, before);
    assert!(
        replay
            .advance_with_margins(&BTreeMap::from([(1, 8_000)]))
            .unwrap()
    );
    assert_eq!(replay.frame().timestamp, 7);
    let simulator = replay.terminal().simulator();
    assert_eq!(simulator.net_quantity(1), Ok(0));
    assert_eq!(simulator.snapshot().unwrap().equity, 9_956);
    assert!(replay.terminal().risk_events().iter().any(|event| matches!(
        event,
        RiskEvent::LiquidationFill {
            quantity: 2,
            price: 99,
            ..
        }
    )));
}
