mod market;
mod position;

use crate::round::identity::record_key;
use crate::scenario::{CASH, FEE};
use condor_options::{AccountError, OptionAccount, OptionFill, SeriesSpec};
use market::{Frame, STRIKE, STRIKE_MINOR, TURNS};
use position::{CONTRACTS, Contract, PositionKind, StraddleTerms};
use serde::{Deserialize, Serialize};

const SHORT_MARGIN: i64 = 18_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    StaleTurn,
    Finished,
    PositionOpen,
    NoPosition,
    NoBid,
    InsufficientCash,
    InsufficientCollateral,
    Pricing,
    Overflow,
}

impl From<AccountError> for Error {
    fn from(error: AccountError) -> Self {
        match error {
            AccountError::InsufficientCollateral => Self::InsufficientCollateral,
            _ => Self::Overflow,
        }
    }
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    BuyCall,
    BuyPut,
    BuyStraddle,
    SellCall,
    SellPut,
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
    Written,
    Covered,
    Expired,
    ExpiredShort,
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
    position: Option<PositionKind>,
    straddle: Option<StraddleTerms>,
    quantity: i32,
    market_value: i64,
    collateral: i64,
    free_cash: i64,
    free_equity: i64,
    short_margin: i64,
    finished: bool,
    market: Frame,
    attribution: Option<market::Attribution>,
    history: &'a [Frame],
    trades: &'a [Trade],
}

#[derive(Clone)]
pub struct OptionRound {
    id: u32,
    account: OptionAccount,
    peak: i64,
    max_drawdown: i64,
    fees: i64,
    straddle_cost: Option<i64>,
    history: Vec<Frame>,
    trades: Vec<Trade>,
}

impl OptionRound {
    pub fn new(id: u32) -> Result<Self, Error> {
        let initial = Frame::at(0)?;
        Ok(Self {
            id,
            account: open_account(CASH, initial)?,
            peak: CASH,
            max_drawdown: 0,
            fees: 0,
            straddle_cost: None,
            history: vec![initial],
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
            Action::BuyCall => next.open_long(PositionKind::Call, current)?,
            Action::BuyPut => next.open_long(PositionKind::Put, current)?,
            Action::BuyStraddle => next.open_long(PositionKind::Straddle, current)?,
            Action::SellCall => next.open_short(Contract::Call, current)?,
            Action::SellPut => next.open_short(Contract::Put, current)?,
            Action::Close => next.close(current)?,
            Action::Wait => {}
        }
        next.observe()?;
        let frame = Frame::at(step + 1)?;
        next.history.push(frame);
        next.advance(frame)?;
        next.observe()?;
        *self = next;
        Ok(())
    }

    pub fn view(&self) -> Result<View<'_>, Error> {
        let market = self.current();
        let snapshot = self.account.snapshot()?;
        let position = self.position()?;
        let finished = self.step() == TURNS;
        let straddle_cost = match (self.straddle_cost, position, finished) {
            (Some(paid), Some((PositionKind::Straddle, 1)), false) => Some(paid),
            (_, None, false) => Some(PositionKind::Straddle.entry_cost(market)?),
            _ => None,
        };
        let attribution = self
            .history
            .iter()
            .rev()
            .nth(1)
            .map(|previous| market.change_from(*previous))
            .transpose()?;
        Ok(View {
            id: self.id,
            record_key: record_key(self.id),
            turn: self.step(),
            turns: TURNS,
            strike: STRIKE,
            cash: snapshot.cash,
            equity: snapshot.equity,
            pnl: snapshot.equity.checked_sub(CASH).ok_or(Error::Overflow)?,
            fees: self.fees,
            max_drawdown: self.max_drawdown,
            fee_per_trade: FEE,
            position: position.map(|(kind, _)| kind),
            straddle: straddle_cost.map(StraddleTerms::from_cost).transpose()?,
            quantity: position.map_or(0, |(_, quantity)| quantity),
            market_value: snapshot.market_value,
            collateral: snapshot.collateral,
            free_cash: snapshot.free_cash,
            free_equity: snapshot.free_equity,
            short_margin: SHORT_MARGIN,
            finished,
            market,
            attribution,
            history: &self.history,
            trades: &self.trades,
        })
    }

    fn position(&self) -> Result<Option<(PositionKind, i32)>, Error> {
        let call = self.account.position(Contract::Call.id())?;
        let put = self.account.position(Contract::Put.id())?;
        match (call, put) {
            (0, 0) => Ok(None),
            (1, 1) => Ok(Some((PositionKind::Straddle, 1))),
            (quantity, 0) => Ok(Some((PositionKind::Call, quantity))),
            (0, quantity) => Ok(Some((PositionKind::Put, quantity))),
            _ => Err(Error::Overflow),
        }
    }

    fn ensure_flat(&self) -> Result<(), Error> {
        if self.position()?.is_some() {
            return Err(Error::PositionOpen);
        }
        Ok(())
    }

    fn open_long(&mut self, kind: PositionKind, market: Frame) -> Result<(), Error> {
        self.ensure_flat()?;
        let cost = kind.entry_cost(market)?;
        if self.account.snapshot()?.free_cash < cost {
            return Err(Error::InsufficientCash);
        }
        for &contract in kind.legs() {
            self.fill(contract, 1, market.quote(contract).ask, TradeKind::Bought)?;
        }
        if matches!(kind, PositionKind::Straddle) {
            self.straddle_cost = Some(cost);
        }
        Ok(())
    }

    fn open_short(&mut self, contract: Contract, market: Frame) -> Result<(), Error> {
        self.ensure_flat()?;
        let bid = market.quote(contract).bid;
        if bid == 0 {
            return Err(Error::NoBid);
        }
        self.fill(contract, -1, bid, TradeKind::Written)
    }

    fn close(&mut self, market: Frame) -> Result<(), Error> {
        let (position, quantity) = self.position()?.ok_or(Error::NoPosition)?;
        for &contract in position.legs() {
            let quote = market.quote(contract);
            let (price, kind) = if quantity > 0 {
                (quote.bid, TradeKind::Sold)
            } else {
                (quote.ask, TradeKind::Covered)
            };
            self.fill(contract, -quantity, price, kind)?;
        }
        self.straddle_cost = None;
        Ok(())
    }

    fn fill(
        &mut self,
        contract: Contract,
        quantity: i32,
        price: i64,
        kind: TradeKind,
    ) -> Result<(), Error> {
        let event = self.event()?;
        self.account.trade(
            event,
            OptionFill {
                series: contract.id(),
                quantity,
                price,
                fee: FEE,
            },
        )?;
        self.record(contract, kind, price, FEE)
    }

    fn advance(&mut self, frame: Frame) -> Result<(), Error> {
        for contract in CONTRACTS {
            let event = self.event()?;
            if frame.days == 0 {
                let settlement =
                    self.account
                        .settle(event, contract.id(), frame.settlement_price()?)?;
                let kind = match settlement.quantity {
                    1 => TradeKind::Expired,
                    -1 => TradeKind::ExpiredShort,
                    0 => continue,
                    _ => return Err(Error::Overflow),
                };
                self.record(contract, kind, settlement.payoff_ticks, 0)?;
            } else {
                self.account.revalue(
                    event,
                    contract.id(),
                    frame.quote(contract).mark,
                    SHORT_MARGIN,
                )?;
            }
        }
        if frame.days == 0 {
            self.straddle_cost = None;
        }
        Ok(())
    }

    fn event(&self) -> Result<u64, Error> {
        self.account
            .journal()
            .last()
            .map_or(0, |record| record.sequence)
            .checked_add(1)
            .ok_or(Error::Overflow)
    }

    fn record(
        &mut self,
        contract: Contract,
        kind: TradeKind,
        price: i64,
        fee: i64,
    ) -> Result<(), Error> {
        self.fees = self.fees.checked_add(fee).ok_or(Error::Overflow)?;
        self.trades.push(Trade {
            step: self.step(),
            contract,
            kind,
            price,
            fee,
        });
        Ok(())
    }

    fn observe(&mut self) -> Result<(), Error> {
        let equity = self.account.snapshot()?.equity;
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

fn open_account(cash: i64, initial: Frame) -> Result<OptionAccount, Error> {
    let mut account = OptionAccount::new(cash)?;
    for contract in CONTRACTS {
        account.register(
            contract.id(),
            SeriesSpec {
                kind: contract.kind(),
                strike: STRIKE_MINOR,
                tick_value: 1,
                short_margin: SHORT_MARGIN,
            },
            initial.quote(contract).mark,
        )?;
    }
    Ok(account)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cash_for_only_one_leg_cannot_open_a_straddle() {
        let mut round = OptionRound::new(1).unwrap();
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
}
