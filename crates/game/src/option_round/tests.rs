use super::*;

#[test]
fn cash_for_only_one_leg_cannot_open_a_straddle() {
    let mut round = OptionRound::new(1, Scenario::Volatility).unwrap();
    let frame = round.current();
    let cash = PositionKind::Call.entry_cost(frame).unwrap();
    round.account = open_account(cash, frame).unwrap();
    let account = round.account.clone();

    assert_eq!(
        round.play(Turn {
            turn: 0,
            action: Action::BuyStraddle,
        }),
        Err(Error::InsufficientCash)
    );
    assert_eq!(round.account, account);
    assert!(round.position().unwrap().is_none());
    assert!(round.straddle_cost.is_none());
    assert!(round.trades.is_empty());
    assert_eq!(round.fees, 0);
    assert_eq!(round.step(), 0);
}
