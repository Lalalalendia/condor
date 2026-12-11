use condor_engine::{Error, Event, InstrumentSpec, Simulator};
use condor_ledger::{Contract, Side};
use condor_market::Scenario;
use std::collections::BTreeMap;

fn spec() -> InstrumentSpec {
    InstrumentSpec {
        contract: Contract::new(100).unwrap(),
        scenario: Scenario {
            initial: 100,
            drift: 0,
            volatility: 0,
            floor: -100,
            ceiling: 500,
        },
        margin_per_contract: 1_000,
        fee_per_contract: 10,
    }
}

fn session(cash: i64) -> Simulator {
    let mut sim = Simulator::new(42, cash).unwrap();
    sim.register(1, spec()).unwrap();
    sim
}

#[test]
fn fifo_partial_close_and_clearing() {
    let mut sim = session(100_000);
    sim.trade(1, Side::Long, 2).unwrap();
    sim.advance(&BTreeMap::from([(1, 10)])).unwrap();
    sim.trade(1, Side::Long, 1).unwrap();
    sim.advance(&BTreeMap::from([(1, 10)])).unwrap();
    let receipt = sim.trade(1, Side::Short, 1).unwrap();
    assert_eq!(receipt.realized, 2_000);
    assert_eq!(receipt.remaining, 2);
    assert_eq!(sim.snapshot().unwrap().unrealized, 3_000);
    assert_eq!(sim.clear(), Ok(3_000));
    sim.advance(&BTreeMap::from([(1, -5)])).unwrap();
    assert_eq!(sim.trade(1, Side::Short, 2).unwrap().realized, -1_000);
    let s = sim.snapshot().unwrap();
    assert_eq!(s.cash, 103_940);
    assert_eq!(s.equity, s.cash);
    assert_eq!(s.collateral, 0);
    assert_eq!(s.positions, 0);
}

#[test]
fn reversal_opens_only_remainder() {
    let mut sim = session(10_000);
    sim.trade(1, Side::Long, 2).unwrap();
    sim.advance(&BTreeMap::from([(1, 10)])).unwrap();
    let receipt = sim.trade(1, Side::Short, 3).unwrap();
    assert_eq!(receipt.remaining, -1);
    assert_eq!(receipt.realized, 2_000);
    assert_eq!(sim.snapshot().unwrap().collateral, 1_000);
    sim.advance(&BTreeMap::from([(1, -5)])).unwrap();
    assert_eq!(sim.snapshot().unwrap().unrealized, 500);
}

#[test]
fn fees_can_prevent_an_opening_trade() {
    let mut sim = session(1_000);
    let before = sim.clone();
    assert_eq!(
        sim.trade(1, Side::Long, 1),
        Err(Error::Ledger(condor_ledger::Error::InsufficientCollateral))
    );
    assert_eq!(sim, before);
}

#[test]
fn risk_reducing_trade_allowed_in_deficit() {
    let mut sim = session(2_050);
    sim.trade(1, Side::Long, 2).unwrap();
    sim.advance(&BTreeMap::from([(1, -20)])).unwrap();
    assert!(sim.snapshot().unwrap().free < 0);
    let receipt = sim.trade(1, Side::Short, 1).unwrap();
    assert_eq!(receipt.remaining, 1);
    assert_eq!(receipt.realized, -2_000);
    assert_eq!(sim.snapshot().unwrap().positions, 1);
}

#[test]
fn bad_tick_leaves_everything_unchanged() {
    let mut sim = session(10_000);
    sim.trade(1, Side::Long, 1).unwrap();
    let before = sim.clone();
    assert_eq!(
        sim.advance(&BTreeMap::from([(2, 1)])),
        Err(Error::Market(condor_market::Error::UnknownInstrument))
    );
    assert_eq!(sim, before);
}

#[test]
fn journal_orders_trades_ticks_and_clearing() {
    let mut sim = session(10_000);
    sim.trade(1, Side::Long, 1).unwrap();
    sim.advance(&BTreeMap::from([(1, 2)])).unwrap();
    sim.clear().unwrap();
    let records = sim.journal();
    assert_eq!(records.len(), 3);
    assert_eq!(records[0].sequence, 1);
    assert!(matches!(records[0].event, Event::Trade { .. }));
    assert_eq!(records[1].sequence, 2);
    assert!(matches!(records[1].event, Event::Tick { step: 1, .. }));
    assert_eq!(records[2].sequence, 3);
    assert_eq!(records[2].event, Event::Clearing { amount: 200 });
}

#[test]
fn multiple_instruments_share_cash_and_tick() {
    let mut sim = session(10_000);
    sim.register(2, spec()).unwrap();
    sim.trade(1, Side::Long, 2).unwrap();
    sim.trade(2, Side::Short, 3).unwrap();
    sim.advance(&BTreeMap::from([(1, 5), (2, -5)])).unwrap();
    let s = sim.snapshot().unwrap();
    assert_eq!(s.unrealized, 2_500);
    assert_eq!(s.cash, 9_950);
    assert_eq!(s.collateral, 5_000);
    assert_eq!(s.equity, 12_450);
}

#[test]
fn repeated_session_has_identical_journal() {
    let mut a = session(10_000);
    let mut b = a.clone();
    for sim in [&mut a, &mut b] {
        sim.trade(1, Side::Short, 1).unwrap();
        sim.advance(&BTreeMap::from([(1, 3)])).unwrap();
        sim.clear().unwrap();
        sim.trade(1, Side::Long, 1).unwrap();
    }
    assert_eq!(a, b);
}

#[test]
fn register_is_frozen_after_first_event() {
    let mut sim = session(10_000);
    sim.trade(1, Side::Long, 1).unwrap();
    assert_eq!(sim.register(2, spec()), Err(Error::AlreadyStarted));
}

#[test]
fn fee_overflow_is_atomic() {
    let mut sim = Simulator::new(42, i64::MAX).unwrap();
    let mut expensive = spec();
    expensive.fee_per_contract = i64::MAX;
    sim.register(1, expensive).unwrap();
    let before = sim.clone();
    assert_eq!(sim.trade(1, Side::Long, 2), Err(Error::Overflow));
    assert_eq!(sim, before);
}
