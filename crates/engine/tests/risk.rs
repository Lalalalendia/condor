use condor_engine::{
    BookConfig, Error, Event, InstrumentSpec, LiquidationMode, OrderKind, OrderStatus, RiskEvent,
    RiskPolicy, RiskStatus, Terminal,
};
use condor_ledger::{Contract, Side};
use condor_market::Scenario;
use std::collections::BTreeMap;

fn terminal(cash: i64, depth: u32, mode: LiquidationMode) -> Terminal {
    let mut t = Terminal::new(42, cash).unwrap();
    let spec = InstrumentSpec {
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
    };
    t.register(
        1,
        spec,
        BookConfig {
            half_spread: 1,
            spacing: 1,
            levels: 1,
            depth,
        },
    )
    .unwrap();
    t.configure_risk(RiskPolicy::new(5_000, mode).unwrap())
        .unwrap();
    t
}

#[test]
fn margin_increase_changes_reserve_not_equity() {
    let mut t = terminal(10_000, 2, LiquidationMode::Monitor);
    t.submit(1, Side::Long, OrderKind::Market, 1).unwrap();
    let before = t.simulator().snapshot().unwrap();
    t.set_margin(1, 12_000).unwrap();
    let s = t.simulator().snapshot().unwrap();
    let risk = t.risk_report().unwrap().unwrap();
    assert_eq!(s.cash, before.cash);
    assert_eq!(s.equity, before.equity);
    assert_eq!(s.free, -2_110);
    assert_eq!(risk.maintenance, 6_000);
    assert_eq!(risk.status, RiskStatus::Deficit);
    assert!(matches!(
        t.simulator().journal().last().unwrap().event,
        Event::MarginChanged {
            instrument: 1,
            previous: 1_000,
            current: 12_000,
            collateral: 12_000
        }
    ));
}

#[test]
fn simultaneous_shock_and_margin_change() {
    let mut t = terminal(10_000, 2, LiquidationMode::Monitor);
    t.submit(1, Side::Long, OrderKind::Market, 2).unwrap();
    t.advance_with_margins(&BTreeMap::from([(1, -20)]), &BTreeMap::from([(1, 6_000)]))
        .unwrap();
    let r = t.risk_report().unwrap().unwrap();
    assert_eq!(r.equity, 5_780);
    assert_eq!(r.collateral, 12_000);
    assert_eq!(r.status, RiskStatus::MaintenanceBreach);
    assert_eq!(t.simulator().net_quantity(1), Ok(2));
    assert!(!t.is_liquidating());
}

#[test]
fn equality_is_not_a_maintenance_breach() {
    let mut t = terminal(10_000, 1, LiquidationMode::Monitor);
    t.submit(1, Side::Long, OrderKind::Market, 1).unwrap();
    t.set_margin(1, 19_780).unwrap();
    let r = t.risk_report().unwrap().unwrap();
    assert_eq!(r.equity, r.maintenance);
    assert_eq!(r.status, RiskStatus::Deficit);
    t.set_margin(1, 19_781).unwrap();
    let r = t.risk_report().unwrap().unwrap();
    assert_eq!(r.maintenance, 9_891);
    assert_eq!(r.status, RiskStatus::MaintenanceBreach);
}

#[test]
fn automatic_liquidation_uses_book_and_cancels_orders() {
    let mut t = terminal(10_000, 2, LiquidationMode::Automatic);
    t.submit(1, Side::Long, OrderKind::Market, 2).unwrap();
    let pending = t
        .submit(1, Side::Long, OrderKind::Limit { price: 90 }, 1)
        .unwrap();
    t.set_margin(1, 12_000).unwrap();
    assert_eq!(t.order(pending.id).unwrap().status, OrderStatus::Cancelled);
    assert_eq!(t.simulator().net_quantity(1), Ok(0));
    let s = t.simulator().snapshot().unwrap();
    assert_eq!(s.cash, 9_560);
    assert_eq!(s.collateral, 0);
    assert!(!t.is_liquidating());
    assert_eq!(t.book(1).unwrap().bids()[0].quantity, 0);
    assert!(t.risk_events().iter().any(|e| matches!(
        e,
        RiskEvent::LiquidationFill {
            instrument: 1,
            price: 99,
            quantity: 2,
            ..
        }
    )));
}

fn two_lots_shallow_book() -> Terminal {
    let mut t = terminal(10_000, 1, LiquidationMode::Automatic);
    t.submit(1, Side::Long, OrderKind::Market, 1).unwrap();
    t.advance(&BTreeMap::new()).unwrap();
    t.submit(1, Side::Long, OrderKind::Market, 1).unwrap();
    t.set_margin(1, 12_000).unwrap();
    t
}

#[test]
fn insufficient_liquidity_leaves_open_position() {
    let mut t = two_lots_shallow_book();
    assert_eq!(t.simulator().net_quantity(1), Ok(1));
    assert!(t.is_liquidating());
    assert_eq!(
        t.submit(1, Side::Long, OrderKind::Market, 1),
        Err(Error::LiquidationActive)
    );
    t.advance(&BTreeMap::new()).unwrap();
    assert_eq!(t.simulator().net_quantity(1), Ok(0));
    assert_eq!(t.simulator().snapshot().unwrap().cash, 9_560);
    assert!(!t.is_liquidating());
}

#[test]
fn restoring_full_margin_stops_pending_liquidation() {
    let mut t = two_lots_shallow_book();
    assert!(t.is_liquidating());
    t.set_margin(1, 1_000).unwrap();
    assert!(!t.is_liquidating());
    t.advance(&BTreeMap::new()).unwrap();
    assert_eq!(t.simulator().net_quantity(1), Ok(1));
    assert_eq!(
        t.risk_report().unwrap().unwrap().status,
        RiskStatus::Healthy
    );
}

#[test]
fn short_liquidation_buys_at_ask() {
    let mut t = terminal(10_000, 2, LiquidationMode::Automatic);
    t.submit(1, Side::Short, OrderKind::Market, 2).unwrap();
    t.advance(&BTreeMap::from([(1, 45)])).unwrap();
    assert_eq!(t.simulator().net_quantity(1), Ok(0));
    assert_eq!(t.simulator().snapshot().unwrap().cash, 560);
    assert!(!t.is_liquidating());
    assert_eq!(t.book(1).unwrap().asks()[0].quantity, 0);
}

#[test]
fn gap_can_leave_negative_equity_after_liquidation() {
    let mut t = terminal(10_000, 2, LiquidationMode::Automatic);
    t.submit(1, Side::Long, OrderKind::Market, 2).unwrap();
    t.advance(&BTreeMap::from([(1, -200)])).unwrap();
    let s = t.simulator().snapshot().unwrap();
    assert_eq!(s.positions, 0);
    assert_eq!(s.cash, -30_440);
    assert_eq!(
        t.risk_report().unwrap().unwrap().status,
        RiskStatus::Insolvent
    );
    assert!(!t.is_liquidating());
}

#[test]
fn unknown_margin_update_rolls_back_whole_step() {
    let mut t = terminal(10_000, 2, LiquidationMode::Automatic);
    t.submit(1, Side::Long, OrderKind::Market, 2).unwrap();
    let before = t.clone();
    assert_eq!(
        t.advance_with_margins(
            &BTreeMap::from([(1, -10)]),
            &BTreeMap::from([(1, 4_000), (2, 1_000)])
        ),
        Err(Error::UnknownInstrument)
    );
    assert_eq!(t, before);
}

#[test]
fn invalid_margin_and_overflow_are_atomic() {
    let mut t = terminal(10_000, 2, LiquidationMode::Monitor);
    t.submit(1, Side::Long, OrderKind::Market, 2).unwrap();
    let before = t.clone();
    assert_eq!(t.set_margin(1, -1), Err(Error::InvalidInput));
    assert_eq!(t.set_margin(1, i64::MAX), Err(Error::Overflow));
    assert_eq!(t, before);
}

#[test]
fn margin_update_before_opening_is_used_for_future_fills() {
    let mut t = terminal(10_000, 2, LiquidationMode::Monitor);
    t.set_margin(1, 6_000).unwrap();
    let order = t.submit(1, Side::Long, OrderKind::Market, 2).unwrap();
    assert_eq!(order.status, OrderStatus::Rejected);
    assert_eq!(t.simulator().snapshot().unwrap().cash, 10_000);
    t.submit(1, Side::Long, OrderKind::Market, 1).unwrap();
    assert_eq!(t.simulator().snapshot().unwrap().collateral, 6_000);
}

#[test]
fn risk_configuration_is_validated_and_frozen() {
    assert_eq!(
        RiskPolicy::new(0, LiquidationMode::Automatic),
        Err(Error::InvalidInput)
    );
    assert_eq!(
        RiskPolicy::new(10_001, LiquidationMode::Automatic),
        Err(Error::InvalidInput)
    );
    let mut t = terminal(10_000, 1, LiquidationMode::Monitor);
    t.advance(&BTreeMap::new()).unwrap();
    let policy = RiskPolicy::new(10_000, LiquidationMode::Automatic).unwrap();
    assert_eq!(t.configure_risk(policy), Err(Error::AlreadyStarted));
}
