mod market;

use crate::round::identity::record_key;
use crate::scenario::{CASH, FEE};
use market::{Frame, STRIKE, TURNS};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    StaleTurn,
    Finished,
    PositionOpen,
    NoPosition,
    InsufficientCash,
    Pricing,
    Overflow,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
enum Contract {
    Call,
    Put,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    BuyCall,
    BuyPut,
    Close,
    Wait,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Turn {
    turn: usize,
    action: Action,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
enum TradeKind {
    Bought,
    Sold,
    Expired,
}

#[derive(Clone, Copy, Serialize)]
struct Trade {
    step: usize,
    contract: Contract,
    kind: TradeKind,
    price: i64,
    fee: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View<'a> {
    id: u32,
    record_key: String,
    turn: usize,
    turns: usize,
    strike: i64,
    cash: i64,
    equity: i64,
    pnl: i64,
    fees: i64,
    max_drawdown: i64,
    fee_per_trade: i64,
    position: Option<Contract>,
    finished: bool,
    market: Frame,
    history: &'a [Frame],
    trades: &'a [Trade],
}

#[derive(Clone)]
pub struct OptionRound {
    id: u32,
    cash: i64,
    peak: i64,
    max_drawdown: i64,
    fees: i64,
    position: Option<Contract>,
    history: Vec<Frame>,
    trades: Vec<Trade>,
}

impl OptionRound {
    pub fn new(id: u32) -> Result<Self, Error> {
        Ok(Self {
            id,
            cash: CASH,
            peak: CASH,
            max_drawdown: 0,
            fees: 0,
            position: None,
            history: vec![Frame::at(0)?],
            trades: Vec::new(),
        })
    }

    pub fn play(&mut self, command: Turn) -> Result<(), Error> {
        let step = self.step();
        if command.turn != step {
            return Err(Error::StaleTurn);
        }
        if step == TURNS {
            return Err(Error::Finished);
        }
        let mut next = self.clone();
        let current = next.current();
        match command.action {
            Action::BuyCall => next.buy(Contract::Call, current)?,
            Action::BuyPut => next.buy(Contract::Put, current)?,
            Action::Close => next.close(current, TradeKind::Sold, FEE)?,
            Action::Wait => {}
        }
        next.observe(current)?;
        let frame = Frame::at(step + 1)?;
        next.history.push(frame);
        if frame.days == 0 && next.position.is_some() {
            next.close(frame, TradeKind::Expired, 0)?;
        }
        next.observe(frame)?;
        *self = next;
        Ok(())
    }

    pub fn view(&self) -> Result<View<'_>, Error> {
        let market = self.current();
        let equity = self.equity(market)?;
        Ok(View {
            id: self.id,
            record_key: record_key(self.id),
            turn: self.step(),
            turns: TURNS,
            strike: STRIKE,
            cash: self.cash,
            equity,
            pnl: equity.checked_sub(CASH).ok_or(Error::Overflow)?,
            fees: self.fees,
            max_drawdown: self.max_drawdown,
            fee_per_trade: FEE,
            position: self.position,
            finished: self.step() == TURNS,
            market,
            history: &self.history,
            trades: &self.trades,
        })
    }

    fn buy(&mut self, contract: Contract, market: Frame) -> Result<(), Error> {
        if self.position.is_some() {
            return Err(Error::PositionOpen);
        }
        let price = market.quote(contract).ask;
        let debit = price.checked_add(FEE).ok_or(Error::Overflow)?;
        if self.cash < debit {
            return Err(Error::InsufficientCash);
        }
        self.cash = self.cash.checked_sub(debit).ok_or(Error::Overflow)?;
        self.position = Some(contract);
        self.record(contract, TradeKind::Bought, price, FEE)
    }

    fn close(&mut self, market: Frame, kind: TradeKind, fee: i64) -> Result<(), Error> {
        let contract = self.position.take().ok_or(Error::NoPosition)?;
        // At expiry the bid is the exact exercise payoff.
        let price = market.quote(contract).bid;
        self.cash = self
            .cash
            .checked_add(price)
            .and_then(|cash| cash.checked_sub(fee))
            .ok_or(Error::Overflow)?;
        self.record(contract, kind, price, fee)
    }

    fn record(
        &mut self,
        contract: Contract,
        kind: TradeKind,
        price: i64,
        fee: i64,
    ) -> Result<(), Error> {
        self.fees = self.fees.checked_add(fee).ok_or(Error::Overflow)?;
        let step = self.step();
        self.trades.push(Trade {
            step,
            contract,
            kind,
            price,
            fee,
        });
        Ok(())
    }

    fn equity(&self, market: Frame) -> Result<i64, Error> {
        let mark = self
            .position
            .map_or(0, |contract| market.quote(contract).mark);
        self.cash.checked_add(mark).ok_or(Error::Overflow)
    }

    fn observe(&mut self, market: Frame) -> Result<(), Error> {
        let equity = self.equity(market)?;
        self.peak = self.peak.max(equity);
        let drawdown = self.peak.checked_sub(equity).ok_or(Error::Overflow)?;
        self.max_drawdown = self.max_drawdown.max(drawdown);
        Ok(())
    }

    fn step(&self) -> usize {
        self.history.len() - 1
    }

    fn current(&self) -> Frame {
        self.history[self.step()]
    }
}
