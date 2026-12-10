use condor_ledger::{Account, Contract, Error, Position, Side};

fn position(side: Side, quantity: u32, basis: i64) -> Position {
    Position::new(Contract::new(1483).unwrap(), side, quantity, basis).unwrap()
}

#[test]
fn historical_rts_example() {
    assert_eq!(position(Side::Long, 10, 10810).pnl(10830), Ok(296600));
    assert_eq!(position(Side::Short, 10, 10810).pnl(10830), Ok(-296600));
}

#[test]
fn clearing_and_close_never_double_count() {
    let mut a = Account::new(10_000_000).unwrap();
    a.open(position(Side::Long, 1, 10800), 3_220_500)
        .unwrap();
    assert_eq!(a.clear(1, 10750), Ok(-74150));
    assert_eq!(a.equity(10790), Ok(9_985_170));
    assert_eq!(a.close(2, 10790), Ok(59320));
    assert_eq!(a.cash(), 9_985_170);
    assert_eq!(a.collateral(), 0);
    assert_eq!(a.free(10790), Ok(9_985_170));
}

#[test]
fn duplicate_clearing_is_atomic() {
    let mut a = Account::new(100000).unwrap();
    a.open(position(Side::Long, 1, 100), 20000).unwrap();
    a.clear(7, 101).unwrap();
    let before = a.clone();
    assert_eq!(a.clear(7, 102), Err(Error::StaleEvent));
    assert_eq!(a, before);
}

#[test]
fn margin_increase_can_create_deficit_without_price_change() {
    let mut a = Account::new(100000).unwrap();
    a.open(position(Side::Long, 1, 100), 30000).unwrap();
    a.set_collateral(120000).unwrap();
    assert_eq!(a.free(100), Ok(-20000));
    assert_eq!(a.cash(), 100000);
}

#[test]
fn rejected_open_is_atomic() {
    let mut a = Account::new(100).unwrap();
    let before = a.clone();
    assert_eq!(
        a.open(position(Side::Long, 1, 100), 101),
        Err(Error::InsufficientCollateral)
    );
    assert_eq!(a, before);
}

#[test]
fn overflow_is_reported() {
    let p = Position::new(
        Contract::new(i64::MAX).unwrap(),
        Side::Long,
        u32::MAX,
        i64::MIN,
    )
    .unwrap();
    assert_eq!(p.pnl(i64::MAX), Err(Error::Overflow));
}

#[test]
fn invalid_inputs() {
    assert_eq!(Contract::new(0), Err(Error::InvalidInput));
    assert_eq!(Account::new(-1), Err(Error::InvalidInput));
    assert_eq!(
        Position::new(Contract::new(1).unwrap(), Side::Long, 0, 100),
        Err(Error::InvalidInput)
    );
}
