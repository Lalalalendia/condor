use condor_engine::{Book, BookConfig, Error, InstrumentSpec, OrderEvent};
use condor_engine::{OrderKind, OrderStatus, Terminal};
use condor_ledger::{Contract, Side};
use condor_market::Scenario;
use std::collections::BTreeMap;

fn config() -> BookConfig {
    BookConfig {
        half_spread: 1,
        spacing: 1,
        levels: 3,
        depth: 2,
    }
}

fn terminal(cash: i64) -> Terminal {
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
    t.register(1, spec, config()).unwrap();
    t
}

#[test]
fn market_order_walks_multiple_levels() {
    let mut t = terminal(100_000);
    let order = t.submit(1, Side::Long, OrderKind::Market, 5).unwrap();
    assert_eq!(order.status, OrderStatus::Filled);
    assert_eq!(order.remaining, 0);
    assert_eq!(t.book(1).unwrap().asks()[2].quantity, 1);
    let s = t.simulator().snapshot().unwrap();
    assert_eq!(s.unrealized, -900);
    assert_eq!(s.cash, 99_950);
    assert_eq!(s.equity, 99_050);
    assert_eq!(s.collateral, 5_000);
    assert_eq!(t.simulator().journal().len(), 3);
}

#[test]
fn market_remainder_is_cancelled_and_depth_not_reused() {
    let mut t = terminal(100_000);
    let order = t.submit(1, Side::Long, OrderKind::Market, 8).unwrap();
    assert_eq!(order.status, OrderStatus::Cancelled);
    assert_eq!(order.remaining, 2);
    let second = t.submit(1, Side::Long, OrderKind::Market, 1).unwrap();
    assert_eq!(second.status, OrderStatus::Cancelled);
    assert_eq!(second.remaining, 1);
    t.advance(&BTreeMap::new()).unwrap();
    assert_eq!(t.book(1).unwrap().asks()[0].quantity, 2);
}

#[test]
fn limit_never_trades_above_buy_price() {
    let mut t = terminal(100_000);
    let kind = OrderKind::Limit { price: 101 };
    let order = t.submit(1, Side::Long, kind, 5).unwrap();
    assert_eq!(order.status, OrderStatus::Working);
    assert_eq!(order.remaining, 3);
    assert_eq!(t.book(1).unwrap().asks()[1].quantity, 2);
    t.advance(&BTreeMap::from([(1, -2)])).unwrap();
    assert_eq!(t.order(order.id).unwrap().status, OrderStatus::Filled);
    for event in t.events() {
        if let OrderEvent::Execution { price, .. } = event {
            assert!(*price <= 101);
        }
    }
}

#[test]
fn sell_limit_never_trades_below_price() {
    let mut t = terminal(100_000);
    let order = t
        .submit(1, Side::Short, OrderKind::Limit { price: 99 }, 3)
        .unwrap();
    assert_eq!(order.remaining, 1);
    t.advance(&BTreeMap::from([(1, 2)])).unwrap();
    assert_eq!(t.order(order.id).unwrap().status, OrderStatus::Filled);
    for event in t.events() {
        if let OrderEvent::Execution { price, .. } = event {
            assert!(*price >= 99);
        }
    }
}

#[test]
fn stop_sell_can_execute_beyond_trigger_after_gap() {
    let mut t = terminal(100_000);
    t.submit(1, Side::Long, OrderKind::Market, 1).unwrap();
    let order = t
        .submit(1, Side::Short, OrderKind::StopMarket { trigger: 95 }, 1)
        .unwrap();
    assert_eq!(order.status, OrderStatus::Working);
    t.advance(&BTreeMap::from([(1, -10)])).unwrap();
    assert_eq!(t.order(order.id).unwrap().status, OrderStatus::Filled);
    assert!(t.events().contains(&OrderEvent::Triggered(order.id)));
    assert_eq!(t.simulator().snapshot().unwrap().cash, 98_780);
}

#[test]
fn stop_buy_waits_for_upward_trigger() {
    let mut t = terminal(100_000);
    let order = t
        .submit(1, Side::Long, OrderKind::StopMarket { trigger: 105 }, 1)
        .unwrap();
    t.advance(&BTreeMap::from([(1, 4)])).unwrap();
    assert_eq!(t.order(order.id).unwrap().status, OrderStatus::Working);
    t.advance(&BTreeMap::from([(1, 1)])).unwrap();
    assert_eq!(t.order(order.id).unwrap().status, OrderStatus::Filled);
}

#[test]
fn resting_orders_share_liquidity_in_arrival_order() {
    let mut t = terminal(100_000);
    let kind = OrderKind::Limit { price: 99 };
    let first = t.submit(1, Side::Long, kind, 2).unwrap();
    let second = t.submit(1, Side::Long, kind, 2).unwrap();
    t.advance(&BTreeMap::from([(1, -2)])).unwrap();
    assert_eq!(t.order(first.id).unwrap().status, OrderStatus::Filled);
    assert_eq!(t.order(second.id).unwrap().remaining, 2);
}

#[test]
fn cancel_prevents_future_execution() {
    let mut t = terminal(100_000);
    let order = t
        .submit(1, Side::Long, OrderKind::Limit { price: 95 }, 1)
        .unwrap();
    assert_eq!(t.cancel(order.id).unwrap().status, OrderStatus::Cancelled);
    assert_eq!(t.cancel(order.id), Err(Error::OrderNotWorking));
    t.advance(&BTreeMap::from([(1, -10)])).unwrap();
    assert_eq!(t.simulator().snapshot().unwrap().positions, 0);
}

#[test]
fn insufficient_margin_rejects_without_consuming_liquidity() {
    let mut t = terminal(1_000);
    let order = t.submit(1, Side::Long, OrderKind::Market, 2).unwrap();
    assert_eq!(order.status, OrderStatus::Rejected);
    assert_eq!(order.remaining, 2);
    assert_eq!(t.book(1).unwrap().asks()[0].quantity, 2);
    assert_eq!(t.simulator().snapshot().unwrap().cash, 1_000);
}

#[test]
fn later_margin_rejection_preserves_earlier_execution() {
    let mut t = terminal(3_000);
    let order = t.submit(1, Side::Long, OrderKind::Market, 4).unwrap();
    assert_eq!(order.status, OrderStatus::Rejected);
    assert_eq!(order.remaining, 2);
    assert_eq!(t.book(1).unwrap().asks()[0].quantity, 0);
    assert_eq!(t.book(1).unwrap().asks()[1].quantity, 2);
    assert_eq!(t.simulator().snapshot().unwrap().cash, 2_980);
}

#[test]
fn invalid_operation_rolls_back() {
    let mut t = terminal(100_000);
    let before = t.clone();
    assert_eq!(
        t.submit(1, Side::Long, OrderKind::Market, 0),
        Err(Error::InvalidInput)
    );
    assert_eq!(
        t.advance(&BTreeMap::from([(2, 1)])),
        Err(Error::Market(condor_market::Error::UnknownInstrument))
    );
    assert_eq!(t, before);
}

#[test]
fn book_bounds_and_overflow_are_checked() {
    let mut invalid = config();
    invalid.levels = 33;
    assert_eq!(Book::new(100, invalid), Err(Error::InvalidInput));
    assert_eq!(Book::new(i64::MAX, config()), Err(Error::Overflow));
    let book = Book::new(-100, config()).unwrap();
    assert_eq!(book.bids()[0].price, -101);
    assert_eq!(book.asks()[0].price, -99);
}
