use condor_options::{
    AccountError, AccountEvent, OptionAccount, OptionFill, OptionKind, SeriesSpec,
};

fn spec(kind: OptionKind) -> SeriesSpec {
    SeriesSpec {
        kind,
        strike: 100,
        tick_value: 100,
        short_margin: 3_000,
    }
}

fn account(cash: i64, kind: OptionKind) -> OptionAccount {
    let mut account = OptionAccount::new(cash).unwrap();
    account.register(1, spec(kind), 5).unwrap();
    account
}

fn fill(quantity: i32, price: i64, fee: i64) -> OptionFill {
    OptionFill {
        series: 1,
        quantity,
        price,
        fee,
    }
}

#[test]
fn long_call_pays_premium_once_and_receives_intrinsic_at_expiry() {
    let mut account = account(10_000, OptionKind::Call);
    account.trade(1, fill(2, 5, 10)).unwrap();
    let snapshot = account.snapshot().unwrap();
    assert_eq!(snapshot.cash, 8_990);
    assert_eq!(snapshot.market_value, 1_000);
    assert_eq!(snapshot.equity, 9_990);
    assert_eq!(snapshot.collateral, 0);
    account.revalue(2, 1, 9, 3_000).unwrap();
    assert_eq!(account.snapshot().unwrap().cash, 8_990);
    assert_eq!(account.snapshot().unwrap().equity, 10_790);
    let settlement = account.settle(3, 1, 112).unwrap();
    assert_eq!(settlement.payoff_ticks, 12);
    assert_eq!(settlement.cash_delta, 2_400);
    assert_eq!(account.snapshot().unwrap().equity, 11_390);
    assert_eq!(account.snapshot().unwrap().positions, 0);
}

#[test]
fn long_put_expires_worthless_without_an_extra_charge() {
    let mut account = account(10_000, OptionKind::Put);
    account.trade(1, fill(1, 5, 10)).unwrap();
    let settlement = account.settle(2, 1, 110).unwrap();
    assert_eq!(settlement.cash_delta, 0);
    assert_eq!(account.snapshot().unwrap().cash, 9_490);
    assert_eq!(account.snapshot().unwrap().market_value, 0);
}

#[test]
fn short_put_premium_is_cash_but_not_profit_on_entry() {
    let mut account = account(10_000, OptionKind::Put);
    account.trade(1, fill(-2, 5, 10)).unwrap();
    let snapshot = account.snapshot().unwrap();
    assert_eq!(snapshot.cash, 10_990);
    assert_eq!(snapshot.market_value, -1_000);
    assert_eq!(snapshot.equity, 9_990);
    assert_eq!(snapshot.collateral, 6_000);
    assert_eq!(snapshot.free_cash, 4_990);
    assert_eq!(snapshot.free_equity, 3_990);
    let settlement = account.settle(2, 1, 92).unwrap();
    assert_eq!(settlement.cash_delta, -1_600);
    assert_eq!(account.snapshot().unwrap().cash, 9_390);
    assert_eq!(account.snapshot().unwrap().collateral, 0);
}

#[test]
fn short_call_can_owe_more_than_its_reserve() {
    let mut account = account(10_000, OptionKind::Call);
    account.trade(1, fill(-1, 5, 10)).unwrap();
    account.revalue(2, 1, 150, 6_000).unwrap();
    assert_eq!(account.snapshot().unwrap().equity, -4_510);
    let settlement = account.settle(3, 1, 250).unwrap();
    assert_eq!(settlement.cash_delta, -15_000);
    assert_eq!(account.snapshot().unwrap().cash, -4_510);
    assert_eq!(account.snapshot().unwrap().collateral, 0);
}

#[test]
fn partial_exit_and_reversal_keep_signed_position_and_cash_consistent() {
    let mut account = account(20_000, OptionKind::Call);
    account.trade(1, fill(3, 5, 0)).unwrap();
    account.revalue(2, 1, 8, 3_000).unwrap();
    account.trade(3, fill(-1, 8, 0)).unwrap();
    assert_eq!(account.position(1), Ok(2));
    assert_eq!(account.snapshot().unwrap().equity, 20_900);
    account.trade(4, fill(-3, 8, 0)).unwrap();
    assert_eq!(account.position(1), Ok(-1));
    assert_eq!(account.snapshot().unwrap().cash, 21_700);
    assert_eq!(account.snapshot().unwrap().equity, 20_900);
    assert_eq!(account.snapshot().unwrap().collateral, 3_000);
}

#[test]
fn margin_deficit_allows_reduction_but_not_increasing_exposure() {
    let mut account = account(10_000, OptionKind::Call);
    account.trade(1, fill(-2, 5, 0)).unwrap();
    account.revalue(2, 1, 20, 6_000).unwrap();
    assert_eq!(account.snapshot().unwrap().free_equity, -5_000);
    let before = account.clone();
    assert_eq!(
        account.trade(3, fill(-1, 20, 0)),
        Err(AccountError::InsufficientCollateral)
    );
    assert_eq!(account, before);
    account.trade(3, fill(1, 20, 0)).unwrap();
    assert_eq!(account.position(1), Ok(-1));
    assert_eq!(account.snapshot().unwrap().collateral, 6_000);
}

#[test]
fn long_option_assets_do_not_fund_additional_purchases() {
    let mut account = account(1_000, OptionKind::Call);
    account.trade(1, fill(2, 5, 0)).unwrap();
    account.revalue(2, 1, 10, 3_000).unwrap();
    let before = account.clone();
    assert_eq!(
        account.trade(3, fill(1, 10, 0)),
        Err(AccountError::InsufficientCollateral)
    );
    assert_eq!(account, before);
}

#[test]
fn multiple_series_share_cash_and_keep_independent_expiration() {
    let mut account = account(20_000, OptionKind::Call);
    account.register(2, spec(OptionKind::Put), 4).unwrap();
    account.trade(1, fill(1, 5, 0)).unwrap();
    account
        .trade(
            2,
            OptionFill {
                series: 2,
                ..fill(-1, 4, 0)
            },
        )
        .unwrap();
    assert_eq!(account.snapshot().unwrap().equity, 20_000);
    account.settle(3, 1, 110).unwrap();
    assert_eq!(account.is_expired(1), Ok(true));
    assert_eq!(account.position(2), Ok(-1));
    assert_eq!(account.snapshot().unwrap().collateral, 3_000);
    assert_eq!(account.snapshot().unwrap().equity, 20_500);
    account.settle(4, 2, 90).unwrap();
    assert_eq!(account.snapshot().unwrap().cash, 19_900);
}

#[test]
fn stale_and_expired_events_leave_state_and_journal_unchanged() {
    let mut account = account(10_000, OptionKind::Call);
    account.trade(1, fill(1, 5, 0)).unwrap();
    account.settle(2, 1, 100).unwrap();
    let before = account.clone();
    assert_eq!(account.settle(2, 1, 100), Err(AccountError::StaleEvent));
    assert_eq!(account.settle(3, 1, 100), Err(AccountError::ExpiredSeries));
    assert_eq!(
        account.trade(3, fill(1, 5, 0)),
        Err(AccountError::ExpiredSeries)
    );
    assert_eq!(account, before);
    assert!(matches!(
        account.journal()[1].event,
        AccountEvent::Settlement(_)
    ));
}

#[test]
fn invalid_inputs_and_overflow_are_atomic() {
    let mut account = OptionAccount::new(i64::MAX).unwrap();
    let mut large = spec(OptionKind::Call);
    large.tick_value = i64::MAX;
    account.register(1, large, 0).unwrap();
    assert_eq!(
        account.register(1, large, 0),
        Err(AccountError::DuplicateSeries)
    );
    account.trade(1, fill(1, 0, 0)).unwrap();
    let before = account.clone();
    assert_eq!(account.revalue(2, 1, 1, 0), Err(AccountError::Overflow));
    assert_eq!(account.settle(2, 1, 102), Err(AccountError::Overflow));
    assert_eq!(
        account.trade(2, fill(0, 0, 0)),
        Err(AccountError::InvalidInput)
    );
    assert_eq!(account, before);
}

#[test]
fn signed_minimum_premium_cannot_overflow_negation() {
    let mut account = OptionAccount::new(i64::MAX).unwrap();
    let mut large = spec(OptionKind::Call);
    large.tick_value = 1_i64 << 48;
    account.register(1, large, 0).unwrap();
    let before = account.clone();
    assert_eq!(
        account.trade(1, fill(i32::MIN, 1_i64 << 48, 0)),
        Err(AccountError::Overflow)
    );
    assert_eq!(account, before);
}
