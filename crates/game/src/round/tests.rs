use super::*;
use crate::scenario::MISSIONS;

fn order(turn: usize, action: Action, quantity: u32) -> Turn {
    Turn {
        turn,
        action,
        quantity: Some(quantity),
    }
}

#[test]
fn only_observed_marks_are_visible_and_buy_uses_bid_ask_spread() {
    let mut round = Round::new(1, &MISSIONS[0], 0).unwrap();
    let before = round.view().unwrap();
    assert_eq!(before.samples.len(), 1);
    assert_eq!((before.bid, before.ask), (99, 101));
    round.play(order(0, Action::Buy, 2)).unwrap();
    let after = round.view().unwrap();
    assert_eq!(after.samples.len(), 2);
    assert_eq!(after.position, 2);
    assert_eq!(after.trades[0].price, 101);
    assert_eq!(after.pnl, 340);
    assert_eq!(after.fees, 60);
    assert_eq!(after.max_drawdown, 260);
}

#[test]
fn invalid_or_duplicate_requests_do_not_advance_the_market() {
    let mut round = Round::new(1, &MISSIONS[0], 0).unwrap();
    assert_eq!(
        round.play(order(0, Action::Buy, 0)),
        Err(RoundError::InvalidQuantity)
    );
    round.play(order(0, Action::Buy, 4)).unwrap();
    let before = serde_json::to_value(round.view().unwrap()).unwrap();
    assert_eq!(
        round.play(order(0, Action::Sell, 1)),
        Err(RoundError::StaleTurn)
    );
    assert_eq!(
        round.play(order(1, Action::Buy, 1)),
        Err(RoundError::PositionLimit)
    );
    assert_eq!(serde_json::to_value(round.view().unwrap()).unwrap(), before);
}

#[test]
fn finished_round_closes_position_once_and_has_reproducible_pnl() {
    let mut round = Round::new(1, &MISSIONS[0], 0).unwrap();
    let mut repeated = round.clone();
    let turns = MISSIONS[0].info().turns;
    for turn in 0..turns {
        let action = if turn == 0 { Action::Buy } else { Action::Wait };
        let command = order(turn, action, 4);
        round.play(command).unwrap();
        repeated.play(command).unwrap();
    }
    let result = round.view().unwrap();
    assert_eq!(result.position, 0);
    assert_eq!(result.pnl, 3360);
    assert_eq!(result.fees, 240);
    assert_eq!(result.trades.len(), 2);
    assert_eq!(result.trades[1].step, turns as u64);
    assert_eq!(result.trades[1].price, 110);
    assert_eq!(result.outcome, Outcome::Missed);
    assert_eq!(
        serde_json::to_value(result).unwrap(),
        serde_json::to_value(repeated.view().unwrap()).unwrap()
    );
    assert_eq!(
        round.play(order(turns, Action::Wait, 0)),
        Err(RoundError::Finished)
    );
}

#[test]
fn both_fixed_scenarios_can_meet_profit_and_drawdown_targets() {
    let strategies = [
        [
            (0, Action::Buy),
            (3, Action::Close),
            (4, Action::Sell),
            (8, Action::Close),
        ],
        [
            (3, Action::Buy),
            (5, Action::Close),
            (6, Action::Sell),
            (7, Action::Close),
        ],
    ];
    for (mission, actions) in MISSIONS.iter().zip(strategies) {
        let mut round = Round::new(1, mission, 0).unwrap();
        for turn in 0..mission.info().turns {
            let action = actions
                .iter()
                .find_map(|&(at, action)| (at == turn).then_some(action))
                .unwrap_or(Action::Wait);
            round.play(order(turn, action, 4)).unwrap();
        }
        assert_eq!(
            round.view().unwrap().outcome,
            Outcome::Won,
            "{}",
            mission.id
        );
    }
}
