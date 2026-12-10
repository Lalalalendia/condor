use condor_market::{Error, Market, Scenario};
use std::collections::BTreeMap;

fn scenario(volatility: u32) -> Scenario {
    Scenario {
        initial: 100,
        drift: 2,
        volatility,
        floor: -100,
        ceiling: 300,
    }
}

#[test]
fn equal_seed_reproduces_every_step() {
    let mut a = Market::new(123);
    a.add(1, scenario(5)).unwrap();
    let mut b = a.clone();
    for _ in 0..100 {
        a.advance(&BTreeMap::new()).unwrap();
        b.advance(&BTreeMap::new()).unwrap();
        assert_eq!(a, b);
    }
    assert_eq!(a.step(), 100);
}

#[test]
fn instrument_streams_are_independent() {
    let mut a = Market::new(123);
    let mut b = Market::new(123);
    a.add(1, scenario(5)).unwrap();
    b.add(2, scenario(7)).unwrap();
    b.add(1, scenario(5)).unwrap();
    for _ in 0..100 {
        a.advance(&BTreeMap::new()).unwrap();
        b.advance(&BTreeMap::new()).unwrap();
        assert_eq!(a.price(1), b.price(1));
    }
}

#[test]
fn different_seed_changes_path() {
    let mut a = Market::new(1);
    let mut b = Market::new(2);
    a.add(1, scenario(50)).unwrap();
    b.add(1, scenario(50)).unwrap();
    let mut different = false;
    for _ in 0..20 {
        a.advance(&BTreeMap::new()).unwrap();
        b.advance(&BTreeMap::new()).unwrap();
        different |= a.price(1) != b.price(1);
    }
    assert!(different);
}

#[test]
fn shock_is_applied_once_and_price_is_bounded() {
    let mut a = Market::new(1);
    a.add(1, scenario(0)).unwrap();
    a.advance(&BTreeMap::from([(1, -40)])).unwrap();
    assert_eq!(a.price(1), Ok(62));
    a.advance(&BTreeMap::new()).unwrap();
    assert_eq!(a.price(1), Ok(64));
    a.advance(&BTreeMap::from([(1, i64::MIN)])).unwrap();
    assert_eq!(a.price(1), Ok(-100));
    a.advance(&BTreeMap::from([(1, i64::MAX)])).unwrap();
    assert_eq!(a.price(1), Ok(300));
}

#[test]
fn invalid_shock_does_not_advance_clock_or_rng() {
    let mut a = Market::new(1);
    a.add(1, scenario(5)).unwrap();
    let before = a.clone();
    assert_eq!(
        a.advance(&BTreeMap::from([(9, 1)])),
        Err(Error::UnknownInstrument)
    );
    assert_eq!(a, before);
}

#[test]
fn registration_rules() {
    let mut a = Market::new(1);
    assert_eq!(a.advance(&BTreeMap::new()), Err(Error::EmptyMarket));
    let mut invalid = scenario(0);
    invalid.floor = 101;
    assert_eq!(a.add(1, invalid), Err(Error::InvalidInput));
    a.add(1, scenario(0)).unwrap();
    assert_eq!(a.add(1, scenario(0)), Err(Error::DuplicateInstrument));
    a.advance(&BTreeMap::new()).unwrap();
    assert_eq!(a.add(2, scenario(0)), Err(Error::AlreadyStarted));
}
