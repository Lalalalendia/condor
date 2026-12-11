use condor_ledger::{Contract, Error, Fill, Portfolio, Side};

fn fill(side: Side, quantity: u32, price: i64, mark: i64, collateral: i64) -> Fill {
    Fill {
        instrument: 1,
        contract: Contract::new(100).unwrap(),
        side,
        quantity,
        price,
        mark,
        fee: 0,
        collateral,
    }
}

#[test]
fn execution_and_mark_are_distinct() {
    let mut p = Portfolio::new(10_000).unwrap();
    p.fill(1, fill(Side::Long, 2, 101, 100, 1_000)).unwrap();
    assert_eq!(p.snapshot().unwrap().unrealized, -200);
    let receipt = p.fill(2, fill(Side::Short, 1, 99, 100, 500)).unwrap();
    assert_eq!(receipt.realized, -200);
    assert_eq!(p.snapshot().unwrap().unrealized, -100);
    assert_eq!(p.snapshot().unwrap().equity, 9_700);
}

#[test]
fn full_close_rejects_nonzero_collateral_atomically() {
    let mut p = Portfolio::new(10_000).unwrap();
    p.fill(1, fill(Side::Long, 1, 100, 100, 1_000)).unwrap();
    let before = p.clone();
    assert_eq!(
        p.fill(2, fill(Side::Short, 1, 100, 100, 1)),
        Err(Error::InvalidInput)
    );
    assert_eq!(p, before);
    p.fill(2, fill(Side::Short, 1, 100, 100, 0)).unwrap();
    assert_eq!(p.snapshot().unwrap().positions, 0);
}

#[test]
fn contract_mismatch_is_rejected() {
    let mut p = Portfolio::new(10_000).unwrap();
    p.fill(1, fill(Side::Long, 1, 100, 100, 1_000)).unwrap();
    let mut invalid = fill(Side::Short, 1, 100, 100, 0);
    invalid.contract = Contract::new(101).unwrap();
    let before = p.clone();
    assert_eq!(p.fill(2, invalid), Err(Error::ContractMismatch));
    assert_eq!(p, before);
}

#[test]
fn quantity_overflow_is_atomic() {
    let mut p = Portfolio::new(10_000).unwrap();
    p.fill(1, fill(Side::Long, u32::MAX, 100, 100, 0)).unwrap();
    let before = p.clone();
    assert_eq!(
        p.fill(2, fill(Side::Long, 1, 100, 100, 0)),
        Err(Error::Overflow)
    );
    assert_eq!(p, before);
}
