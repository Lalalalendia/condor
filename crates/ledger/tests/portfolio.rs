use condor_ledger::{Contract, Error, Portfolio, Position, Side};
use condor_market::{Market, Scenario};
use std::collections::BTreeMap;

fn position(side: Side, quantity: u32, basis: i64) -> Position {
    Position::new(Contract::new(100).unwrap(), side, quantity, basis).unwrap()
}

#[test]
fn portfolio_clear_and_close_conserve_equity() {
    let mut p = Portfolio::new(100_000).unwrap();
    p.open(1, 1, position(Side::Long, 2, 100), 20_000).unwrap();
    p.open(2, 2, position(Side::Short, 3, 200), 30_000).unwrap();
    p.mark(3, 1, 110).unwrap();
    p.mark(4, 2, 190).unwrap();
    assert_eq!(p.snapshot().unwrap().equity, 105_000);
    assert_eq!(p.snapshot().unwrap().free, 55_000);
    assert_eq!(p.clear_all(5), Ok(5_000));
    assert_eq!(p.snapshot().unwrap().unrealized, 0);
    p.mark(6, 1, 105).unwrap();
    assert_eq!(p.close(7, 1), Ok(-1_000));
    assert_eq!(p.snapshot().unwrap().equity, 104_000);
    assert_eq!(p.snapshot().unwrap().positions, 1);
    assert_eq!(p.snapshot().unwrap().collateral, 30_000);
}

#[test]
fn shared_capital_prevents_double_reservation() {
    let mut p = Portfolio::new(100).unwrap();
    p.open(1, 1, position(Side::Long, 1, 100), 60).unwrap();
    let before = p.clone();
    assert_eq!(
        p.open(2, 2, position(Side::Short, 1, 100), 50),
        Err(Error::InsufficientCollateral)
    );
    assert_eq!(p, before);
    p.open(2, 2, position(Side::Short, 1, 100), 40).unwrap();
    assert_eq!(p.snapshot().unwrap().free, 0);
}

#[test]
fn stale_and_unknown_events_are_atomic() {
    let mut p = Portfolio::new(100_000).unwrap();
    p.open(1, 1, position(Side::Long, 1, 100), 10_000).unwrap();
    let before = p.clone();
    assert_eq!(p.mark(1, 1, 101), Err(Error::StaleEvent));
    assert_eq!(p.close(2, 2), Err(Error::NoPosition));
    assert_eq!(p, before);
    p.mark(2, 1, 101).unwrap();
}

#[test]
fn margin_deficit_does_not_change_cash() {
    let mut p = Portfolio::new(100_000).unwrap();
    p.open(1, 1, position(Side::Long, 1, 100), 30_000).unwrap();
    p.set_collateral(2, 1, 120_000).unwrap();
    let snapshot = p.snapshot().unwrap();
    assert_eq!(snapshot.cash, 100_000);
    assert_eq!(snapshot.free, -20_000);
}

#[test]
fn overflow_cannot_mutate_portfolio() {
    let mut p = Portfolio::new(i64::MAX).unwrap();
    p.open(1, 1, position(Side::Long, 1, 100), 1).unwrap();
    let before = p.clone();
    assert_eq!(p.mark(2, 1, 101), Err(Error::Overflow));
    assert_eq!(p, before);
}

#[test]
fn market_price_drives_ledger() {
    let mut market = Market::new(42);
    market
        .add(
            1,
            Scenario {
                initial: 100,
                drift: 2,
                volatility: 0,
                floor: 0,
                ceiling: 200,
            },
        )
        .unwrap();
    let mut p = Portfolio::new(10_000).unwrap();
    let basis = market.price(1).unwrap();
    p.open(1, 1, position(Side::Long, 2, basis), 1_000).unwrap();
    market.advance(&BTreeMap::new()).unwrap();
    p.mark(2, 1, market.price(1).unwrap()).unwrap();
    assert_eq!(p.clear_all(3), Ok(400));
    market.advance(&BTreeMap::from([(1, -5)])).unwrap();
    p.mark(4, 1, market.price(1).unwrap()).unwrap();
    assert_eq!(p.close(5, 1), Ok(-600));
    assert_eq!(p.snapshot().unwrap().cash, 9_800);
}
