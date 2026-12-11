use condor_engine::{
    BookConfig, DeliveryStatus, Error, Event, ExpirySpec, InstrumentSpec, LiquidationMode,
    OrderKind, OrderStatus, RiskEvent, RiskPolicy, SettlementKind, Terminal,
};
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
            floor: 0,
            ceiling: 500,
        },
        margin_per_contract: 1_000,
        fee_per_contract: 10,
    }
}

fn book(depth: u32) -> BookConfig {
    BookConfig {
        half_spread: 1,
        spacing: 1,
        levels: 1,
        depth,
    }
}

fn physical() -> SettlementKind {
    SettlementKind::Physical {
        asset: 7,
        units_per_contract: 10,
    }
}

fn configure(t: &mut Terminal, id: u32, step: u64, kind: SettlementKind) {
    t.configure_expiry(id, ExpirySpec { step, kind }).unwrap();
}

fn terminal(cash: i64, step: u64, kind: SettlementKind) -> Terminal {
    let mut t = Terminal::new(42, cash).unwrap();
    t.register(1, spec(), book(2)).unwrap();
    configure(&mut t, 1, step, kind);
    t
}

fn buy(t: &mut Terminal, id: u32, quantity: u32) {
    let order = t
        .submit(id, Side::Long, OrderKind::Market, quantity)
        .unwrap();
    assert_eq!(order.status, OrderStatus::Filled);
}

fn sell(t: &mut Terminal, id: u32, quantity: u32) {
    let order = t
        .submit(id, Side::Short, OrderKind::Market, quantity)
        .unwrap();
    assert_eq!(order.status, OrderStatus::Filled);
}

#[test]
fn cash_settlement_counts_only_remaining_vm() {
    let mut t = terminal(100_000, 2, SettlementKind::Cash);
    buy(&mut t, 1, 1);
    t.advance(&BTreeMap::from([(1, 10)])).unwrap();
    assert_eq!(t.clear(), Ok(900));
    t.advance(&BTreeMap::from([(1, 5)])).unwrap();
    let receipt = t.settlement(1).unwrap();
    assert_eq!(receipt.step, 2);
    assert_eq!(receipt.price, 115);
    assert_eq!(receipt.final_vm, 500);
    assert_eq!(receipt.delivery, None);
    let s = t.simulator().snapshot().unwrap();
    assert_eq!(s.cash, 101_390);
    assert_eq!(s.positions, 0);
    assert_eq!(s.collateral, 0);
    assert_eq!(t.clear(), Ok(0));
    assert_eq!(t.simulator().snapshot().unwrap().cash, 101_390);
}

#[test]
fn short_cash_settlement() {
    let mut t = terminal(100_000, 1, SettlementKind::Cash);
    sell(&mut t, 1, 1);
    t.advance(&BTreeMap::from([(1, -10)])).unwrap();
    let r = t.settlement(1).unwrap();
    assert_eq!(r.net, -1);
    assert_eq!(r.final_vm, 900);
    assert_eq!(t.simulator().snapshot().unwrap().cash, 100_890);
}

#[test]
fn empty_contract_expires_and_cancels_resting_orders() {
    let mut t = terminal(100_000, 1, SettlementKind::Cash);
    let limit = t
        .submit(1, Side::Long, OrderKind::Limit { price: 90 }, 1)
        .unwrap();
    let stop = t
        .submit(1, Side::Short, OrderKind::StopMarket { trigger: 90 }, 1)
        .unwrap();
    t.advance(&BTreeMap::from([(1, -20)])).unwrap();
    assert_eq!(t.order(limit.id).unwrap().status, OrderStatus::Cancelled);
    assert_eq!(t.order(stop.id).unwrap().status, OrderStatus::Cancelled);
    assert_eq!(t.settlement(1).unwrap().net, 0);
    assert_eq!(t.simulator().snapshot().unwrap().cash, 100_000);
    assert_eq!(t.book(1), Err(Error::ExpiredInstrument));
    assert_eq!(
        t.submit(1, Side::Long, OrderKind::Market, 1),
        Err(Error::ExpiredInstrument)
    );
}

#[test]
fn final_price_frozen_and_expiry_not_repeated() {
    let mut t = terminal(100_000, 1, SettlementKind::Cash);
    t.advance(&BTreeMap::from([(1, 10)])).unwrap();
    let receipt = t.settlement(1).unwrap();
    let before = t.clone();
    assert_eq!(
        t.advance(&BTreeMap::from([(1, 1)])),
        Err(Error::Market(condor_market::Error::FrozenInstrument))
    );
    assert_eq!(t, before);
    assert_eq!(t.set_margin(1, 10), Err(Error::ExpiredInstrument));
    t.advance(&BTreeMap::new()).unwrap();
    assert_eq!(t.settlement(1), Some(receipt));
    assert_eq!(t.simulator().price(1), Ok(110));
    assert_eq!(t.simulator().step(), 2);
    assert_eq!(
        t.simulator()
            .journal()
            .iter()
            .filter(|record| matches!(record.event, Event::Expiration { .. }))
            .count(),
        1
    );
}

#[test]
fn expiry_is_independent_of_book_depth() {
    let mut t = Terminal::new(42, 100_000).unwrap();
    t.register(1, spec(), book(1)).unwrap();
    configure(&mut t, 1, 2, SettlementKind::Cash);
    buy(&mut t, 1, 1);
    t.advance(&BTreeMap::new()).unwrap();
    buy(&mut t, 1, 1);
    t.advance(&BTreeMap::from([(1, 10)])).unwrap();
    assert_eq!(t.settlement(1).unwrap().net, 2);
    assert_eq!(t.simulator().snapshot().unwrap().cash, 101_780);
    assert_eq!(t.simulator().snapshot().unwrap().positions, 0);
}

#[test]
fn long_physical_delivery_debits_cash_and_receives_assets() {
    let mut t = terminal(100_000, 1, physical());
    buy(&mut t, 1, 2);
    t.advance(&BTreeMap::from([(1, 10)])).unwrap();
    let r = t.settlement(1).unwrap();
    let d = r.delivery.unwrap();
    assert_eq!(r.final_vm, 1_800);
    assert_eq!(d.units_delta, 20);
    assert_eq!(d.cash_delta, -22_000);
    assert_eq!(d.status, DeliveryStatus::Completed);
    assert_eq!(t.inventory(7), 20);
    assert_eq!(t.simulator().snapshot().unwrap().cash, 79_780);
    t.advance(&BTreeMap::new()).unwrap();
    assert_eq!(t.inventory(7), 20);
    assert_eq!(t.simulator().snapshot().unwrap().cash, 79_780);
}

#[test]
fn short_physical_delivery_transfers_owned_assets() {
    let mut t = terminal(100_000, 1, physical());
    t.seed_inventory(7, 20).unwrap();
    sell(&mut t, 1, 2);
    t.advance(&BTreeMap::from([(1, -10)])).unwrap();
    let r = t.settlement(1).unwrap();
    let d = r.delivery.unwrap();
    assert_eq!(d.units_delta, -20);
    assert_eq!(d.cash_delta, 18_000);
    assert_eq!(d.status, DeliveryStatus::Completed);
    assert_eq!(t.inventory(7), 0);
    assert_eq!(t.simulator().snapshot().unwrap().cash, 119_780);
}

#[test]
fn unfunded_long_records_obligation_and_blocks_new_orders() {
    let mut t = terminal(2_000, 1, physical());
    t.register(2, spec(), book(2)).unwrap();
    buy(&mut t, 1, 1);
    let order = t
        .submit(2, Side::Long, OrderKind::Limit { price: 90 }, 1)
        .unwrap();
    t.advance(&BTreeMap::new()).unwrap();
    let d = t.settlement(1).unwrap().delivery.unwrap();
    assert_eq!(d.status, DeliveryStatus::PendingCash);
    assert_eq!(t.inventory(7), 0);
    assert_eq!(t.simulator().snapshot().unwrap().cash, 1_890);
    assert_eq!(t.order(order.id).unwrap().status, OrderStatus::Cancelled);
    assert_eq!(
        t.submit(2, Side::Long, OrderKind::Market, 1),
        Err(Error::DeliveryPending)
    );
    assert!(t.has_pending_delivery());
}

#[test]
fn uncovered_short_does_not_receive_cash() {
    let mut t = terminal(10_000, 1, physical());
    sell(&mut t, 1, 1);
    t.advance(&BTreeMap::new()).unwrap();
    let d = t.settlement(1).unwrap().delivery.unwrap();
    assert_eq!(d.status, DeliveryStatus::PendingAsset);
    assert_eq!(d.cash_delta, 10_000);
    assert_eq!(t.inventory(7), 0);
    assert_eq!(t.simulator().snapshot().unwrap().cash, 9_890);
}

#[test]
fn delivery_preserves_other_contract_collateral() {
    let mut t = terminal(15_000, 1, physical());
    let mut other = spec();
    other.margin_per_contract = 6_000;
    t.register(2, other, book(2)).unwrap();
    buy(&mut t, 1, 1);
    buy(&mut t, 2, 1);
    t.advance(&BTreeMap::new()).unwrap();
    let d = t.settlement(1).unwrap().delivery.unwrap();
    assert_eq!(d.status, DeliveryStatus::PendingCash);
    let s = t.simulator().snapshot().unwrap();
    assert_eq!(s.cash, 14_880);
    assert_eq!(s.collateral, 6_000);
    assert_eq!(s.positions, 1);
}

#[test]
fn pending_delivery_retries_without_double_transfer() {
    let mut t = terminal(5_000, 1, physical());
    t.register(2, spec(), book(2)).unwrap();
    configure(&mut t, 2, 1, physical());
    t.seed_inventory(7, 10).unwrap();
    buy(&mut t, 1, 1);
    sell(&mut t, 2, 1);
    t.advance(&BTreeMap::new()).unwrap();
    assert!(t.has_pending_delivery());
    assert_eq!(t.inventory(7), 0);
    assert_eq!(t.simulator().snapshot().unwrap().cash, 14_780);
    t.advance(&BTreeMap::new()).unwrap();
    assert!(!t.has_pending_delivery());
    assert_eq!(t.inventory(7), 10);
    assert_eq!(t.simulator().snapshot().unwrap().cash, 4_780);
}

#[test]
fn configuration_validates_inputs_and_freezes_after_start() {
    let mut t = Terminal::new(42, 100_000).unwrap();
    t.register(1, spec(), book(2)).unwrap();
    assert_eq!(
        t.configure_expiry(
            1,
            ExpirySpec {
                step: 0,
                kind: SettlementKind::Cash
            }
        ),
        Err(Error::InvalidInput)
    );
    assert_eq!(t.seed_inventory(7, -1), Err(Error::InvalidInput));
    let zero = SettlementKind::Physical {
        asset: 7,
        units_per_contract: 0,
    };
    assert_eq!(
        t.configure_expiry(
            1,
            ExpirySpec {
                step: 1,
                kind: zero
            }
        ),
        Err(Error::InvalidInput)
    );
    buy(&mut t, 1, 1);
    assert_eq!(
        t.configure_expiry(
            1,
            ExpirySpec {
                step: 1,
                kind: SettlementKind::Cash
            }
        ),
        Err(Error::AlreadyStarted)
    );
    assert_eq!(t.seed_inventory(7, 10), Err(Error::AlreadyStarted));
}

#[test]
fn delivery_arithmetic_overflow_rolls_back_expiry() {
    let mut t = Terminal::new(42, i64::MAX).unwrap();
    let mut large = spec();
    large.contract = Contract::new(100_000_000_000_000_000).unwrap();
    t.register(1, large, book(2)).unwrap();
    configure(&mut t, 1, 1, physical());
    buy(&mut t, 1, 1);
    let before = t.clone();
    assert_eq!(t.advance(&BTreeMap::new()), Err(Error::Overflow));
    assert_eq!(t, before);
}

#[test]
fn expiry_precedes_liquidation_at_final_tick() {
    let mut t = terminal(2_000, 1, SettlementKind::Cash);
    t.configure_risk(RiskPolicy::new(5_000, LiquidationMode::Automatic).unwrap())
        .unwrap();
    buy(&mut t, 1, 1);
    t.advance(&BTreeMap::from([(1, -20)])).unwrap();
    assert_eq!(t.settlement(1).unwrap().final_vm, -2_100);
    assert_eq!(t.simulator().snapshot().unwrap().cash, -110);
    assert!(
        !t.risk_events()
            .iter()
            .any(|event| matches!(event, RiskEvent::LiquidationFill { .. }))
    );
}
