use crate::debrief::Debrief;
use crate::scenario::{
    CASH, FEE, INSTRUMENT, MARGIN, Mission, MissionInfo, POSITION_LIMIT, SPREAD,
};
use condor_engine::{BookConfig, OrderKind, OrderStatus, ReplayError};
use condor_lab::{Session, SessionConfig};
use condor_ledger::Side;
use serde::{Deserialize, Serialize};

mod benchmark;
mod comparison;

use benchmark::Benchmark;
use comparison::{Comparison, PreviousAttempt};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoundError {
    StaleTurn,
    Finished,
    ReplayUnavailable,
    InvalidQuantity,
    PositionLimit,
    Rejected,
    Engine,
}

impl From<ReplayError> for RoundError {
    fn from(_: ReplayError) -> Self {
        Self::Engine
    }
}

impl From<condor_engine::Error> for RoundError {
    fn from(_: condor_engine::Error) -> Self {
        Self::Engine
    }
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    Buy,
    Sell,
    Close,
    Wait,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Turn {
    pub turn: usize,
    pub action: Action,
    pub quantity: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
enum Outcome {
    InPlay,
    Won,
    Missed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
struct Sample {
    price: i64,
    equity: i64,
}

#[derive(Serialize)]
struct Trade {
    step: u64,
    side: &'static str,
    price: i64,
    quantity: u32,
    fee: i64,
    realized: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View<'a> {
    id: u32,
    mission: MissionInfo,
    turn: usize,
    price: i64,
    bid: i64,
    ask: i64,
    position: i64,
    position_limit: u32,
    fee_per_contract: i64,
    cash: i64,
    equity: i64,
    pnl: i128,
    fees: i128,
    collateral: i64,
    max_drawdown: i128,
    outcome: Outcome,
    samples: &'a [Sample],
    trades: Vec<Trade>,
    debrief: Option<Debrief>,
    replay_seed: Option<u32>,
    comparison: Option<Comparison<'a>>,
    benchmarks: Option<[Benchmark; 4]>,
}

#[derive(Clone)]
pub struct Round {
    id: u32,
    mission: &'static Mission,
    seed: u32,
    session: Session,
    samples: Vec<Sample>,
    previous_attempt: Option<PreviousAttempt>,
}

impl Round {
    pub fn new(id: u32, mission: &'static Mission, seed: u32) -> Result<Self, RoundError> {
        let config = SessionConfig {
            cash: CASH,
            margin_per_contract: MARGIN,
            fee_per_contract: FEE,
            book: BookConfig {
                half_spread: SPREAD,
                ..SessionConfig::default().book
            },
            ..SessionConfig::default()
        };
        let session = Session::new(config.build(mission.history(seed)?)?)?;
        let mut round = Self {
            id,
            mission,
            seed,
            session,
            samples: Vec::new(),
            previous_attempt: None,
        };
        round.sample()?;
        Ok(round)
    }

    pub fn play(&mut self, command: Turn) -> Result<(), RoundError> {
        if command.turn != self.turn() {
            return Err(RoundError::StaleTurn);
        }
        if self.finished() {
            return Err(RoundError::Finished);
        }
        let mut next = self.clone();
        next.place(command)?;
        if !next.session.advance()? {
            return Err(RoundError::Engine);
        }
        if next.turn() + 1 == next.mission.info().turns {
            next.close()?;
        }
        next.sample()?;
        *self = next;
        Ok(())
    }

    pub fn view(&self) -> Result<View<'_>, RoundError> {
        let terminal = self.session.replay().terminal();
        let stats = self.session.stats()?;
        let book = terminal.book(INSTRUMENT)?;
        let bid = book.bids().first().ok_or(RoundError::Engine)?.price;
        let ask = book.asks().first().ok_or(RoundError::Engine)?.price;
        let debrief = self
            .finished()
            .then(|| Debrief::build(&self.session, stats, self.mission))
            .transpose()?;
        let comparison = self.comparison(stats, debrief.as_ref())?;
        let benchmarks = self.benchmarks(stats, debrief.as_ref())?;
        let outcome = match &debrief {
            None => Outcome::InPlay,
            Some(debrief) if debrief.won() => Outcome::Won,
            Some(_) => Outcome::Missed,
        };
        let trades = self
            .session
            .trades()
            .map(|row| Trade {
                step: row.timestamp,
                side: match row.fill.side {
                    Side::Long => "buy",
                    Side::Short => "sell",
                },
                price: row.fill.price,
                quantity: row.fill.quantity,
                fee: row.receipt.fee,
                realized: row.receipt.realized,
            })
            .collect();
        Ok(View {
            id: self.id,
            mission: self.mission.info(),
            turn: self.turn(),
            price: terminal.simulator().price(INSTRUMENT)?,
            bid,
            ask,
            position: self.position()?,
            position_limit: POSITION_LIMIT,
            fee_per_contract: FEE,
            cash: stats.ending_cash,
            equity: stats.ending_equity,
            pnl: stats.pnl,
            fees: stats.fees,
            collateral: terminal.simulator().snapshot()?.collateral,
            max_drawdown: stats.max_drawdown,
            outcome,
            samples: &self.samples,
            trades,
            debrief,
            replay_seed: (self.finished() && self.mission.supports_replay()).then_some(self.seed),
            comparison,
            benchmarks,
        })
    }

    fn place(&mut self, command: Turn) -> Result<(), RoundError> {
        let side = match command.action {
            Action::Buy => Side::Long,
            Action::Sell => Side::Short,
            Action::Close => return self.close(),
            Action::Wait => return Ok(()),
        };
        let quantity = command.quantity.ok_or(RoundError::InvalidQuantity)?;
        if !(1..=POSITION_LIMIT).contains(&quantity) {
            return Err(RoundError::InvalidQuantity);
        }
        let change = i64::from(quantity) * if matches!(side, Side::Long) { 1 } else { -1 };
        if (self.position()? + change).unsigned_abs() > u64::from(POSITION_LIMIT) {
            return Err(RoundError::PositionLimit);
        }
        self.submit(side, quantity)
    }

    fn close(&mut self) -> Result<(), RoundError> {
        let position = self.position()?;
        if position == 0 {
            return Ok(());
        }
        let side = if position > 0 {
            Side::Short
        } else {
            Side::Long
        };
        let quantity = u32::try_from(position.unsigned_abs()).map_err(|_| RoundError::Engine)?;
        self.submit(side, quantity)
    }

    fn submit(&mut self, side: Side, quantity: u32) -> Result<(), RoundError> {
        let order = self
            .session
            .submit(INSTRUMENT, side, OrderKind::Market, quantity)?;
        if order.status == OrderStatus::Filled {
            Ok(())
        } else {
            Err(RoundError::Rejected)
        }
    }

    fn sample(&mut self) -> Result<(), RoundError> {
        let simulator = self.session.replay().terminal().simulator();
        self.samples.push(Sample {
            price: simulator.price(INSTRUMENT)?,
            equity: simulator.snapshot()?.equity,
        });
        Ok(())
    }

    fn position(&self) -> Result<i64, RoundError> {
        Ok(self
            .session
            .replay()
            .terminal()
            .simulator()
            .net_quantity(INSTRUMENT)?)
    }

    fn turn(&self) -> usize {
        self.samples.len() - 1
    }

    fn finished(&self) -> bool {
        self.turn() == self.mission.info().turns
    }
}

#[cfg(test)]
mod tests {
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
}
