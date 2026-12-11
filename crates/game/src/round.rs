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
pub(crate) mod identity;
mod risk;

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
    #[serde(flatten)]
    identity: identity::Identity,
    risk: Option<risk::RiskView>,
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
        let replay = config.build_with_risk(mission.history(seed)?, mission.risk_policy()?)?;
        let session = Session::new(replay)?;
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
        let margins = next.mission.margin_changes(next.turn() + 1);
        if !next.session.advance_with_margins(&margins)? {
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
            identity: self.identity(),
            risk: self.risk_view()?,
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
mod tests;
