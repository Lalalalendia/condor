mod market;

use crate::round::identity::record_key;
use crate::scenario::{CASH, FEE};
use condor_options::{AccountError, OptionAccount, OptionFill, OptionKind, SeriesSpec};
use market::{Frame, STRIKE, STRIKE_MINOR, TURNS};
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

impl From<AccountError> for Error {
    fn from(error: AccountError) -> Self {
        match error {
            AccountError::InsufficientCollateral => Self::InsufficientCash,
            AccountError::Overflow => Self::Overflow,
            _ => Self::Pricing,
        }
    }
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
enum Contract {
    Call,
    Put,
}

impl Contract {
    const ALL: [Self; 2] = [Self::Call, Self::Put];

    fn series(self) -> u32 {
        match self {
            Self::Call => 1,
            Self::Put => 2,
        }
    }

    fn kind(self) -> OptionKind {
        match self {
            Self::Call => OptionKind::Call,
            Self::Put => OptionKind::Put,
        }
    }
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
enum PositionKind {
    Call,
    Put,
    Straddle,
}

impl PositionKind {
    fn legs(self) -> &'static [Contract] {
        match self {
            Self::Call => &[Contract::Call],
            Self::Put => &[Contract::Put],
            Self::Straddle => &Contract::ALL,
        }
    }

    fn entry_cost(self, market: Frame) -> Result<i64, Error> {
        self.legs().iter().try_fold(0_i64, |sum, &contract| {
            sum.checked_add(market.quote(contract).ask)
                .and_then(|sum| sum.checked_add(FEE))
                .ok_or(Error::Overflow)
        })
    }
}

#[derive(Clone, Copy)]
struct Position {
    kind: PositionKind,
    entry_cost: i64,
}

#[derive(Serialize)]
struct StraddleTerms {
    cost: i64,
    lower: i64,
    upper: i64,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    BuyCall,
    BuyPut,
    BuyStraddle,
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
    position: Option<PositionKind>,
    straddle: Option<StraddleTerms>,
    finished: bool,
    market: Frame,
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
    position: Option<Position>,
    history: Vec<Frame>,
    trades: Vec<Trade>,
}

impl OptionRound {
    pub fn new(id: u32) -> Result<Self, Error> {
        let frame = Frame::at(0)?;
        Ok(Self {
            id,
            account: open_account(CASH, frame)?,
            peak: CASH,
            max_drawdown: 0,
            fees: 0,
            position: None,
            history: vec![frame],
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
            Action::BuyCall => next.buy(PositionKind::Call, current)?,
            Action::BuyPut => next.buy(PositionKind::Put, current)?,
            Action::BuyStraddle => next.buy(PositionKind::Straddle, current)?,
            Action::Close => next.sell(current)?,
            Action::Wait => {}
        }
        next.observe()?;
        let frame = Frame::at(step + 1)?;
        next.history.push(frame);
        next.update_market(frame)?;
        next.observe()?;
        *self = next;
        Ok(())
    }

    pub fn view(&self) -> Result<View<'_>, Error> {
        let market = self.current();
        let account = self.account.snapshot()?;
        let finished = self.step() == TURNS;
        Ok(View {
            id: self.id,
            record_key: record_key(self.id),
            turn: self.step(),
            turns: TURNS,
            strike: STRIKE,
            cash: account.cash,
            equity: account.equity,
            pnl: account.equity.checked_sub(CASH).ok_or(Error::Overflow)?,
            fees: self.fees,
            max_drawdown: self.max_drawdown,
            fee_per_trade: FEE,
            position: self.position.map(|position| position.kind),
            straddle: self.straddle_terms(market, finished)?,
            finished,
            market,
            history: &self.history,
            trades: &self.trades,
        })
    }

    fn straddle_terms(
        &self,
        market: Frame,
        finished: bool,
    ) -> Result<Option<StraddleTerms>, Error> {
        let cost = match self.position {
            Some(Position {
                kind: PositionKind::Straddle,
                entry_cost,
            }) => entry_cost,
            None if !finished => PositionKind::Straddle.entry_cost(market)?,
            _ => return Ok(None),
        };
        Ok(Some(StraddleTerms {
            cost,
            lower: STRIKE_MINOR.checked_sub(cost).ok_or(Error::Overflow)?,
            upper: STRIKE_MINOR.checked_add(cost).ok_or(Error::Overflow)?,
        }))
    }

    fn buy(&mut self, kind: PositionKind, market: Frame) -> Result<(), Error> {
        if self.position.is_some() {
            return Err(Error::PositionOpen);
        }
        let entry_cost = kind.entry_cost(market)?;
        if self.account.snapshot()?.free_cash < entry_cost {
            return Err(Error::InsufficientCash);
        }
        for &contract in kind.legs() {
            let price = market.quote(contract).ask;
            self.fill(contract, 1, price)?;
            self.record(contract, TradeKind::Bought, price, FEE)?;
        }
        self.position = Some(Position { kind, entry_cost });
        Ok(())
    }

    fn sell(&mut self, market: Frame) -> Result<(), Error> {
        let position = self.position.take().ok_or(Error::NoPosition)?;
        for &contract in position.kind.legs() {
            let price = market.quote(contract).bid;
            self.fill(contract, -1, price)?;
            self.record(contract, TradeKind::Sold, price, FEE)?;
        }
        Ok(())
    }

    fn fill(&mut self, contract: Contract, quantity: i32, price: i64) -> Result<(), Error> {
        self.account.trade(
            self.next_event()?,
            OptionFill {
                series: contract.series(),
                quantity,
                price,
                fee: FEE,
            },
        )?;
        Ok(())
    }

    fn update_market(&mut self, frame: Frame) -> Result<(), Error> {
        for contract in Contract::ALL {
            let event = self.next_event()?;
            if frame.days == 0 {
                let settlement =
                    self.account
                        .settle(event, contract.series(), frame.future_minor()?)?;
                if settlement.quantity != 0 {
                    self.record(contract, TradeKind::Expired, settlement.cash_delta, 0)?;
                }
            } else {
                self.account
                    .revalue(event, contract.series(), frame.quote(contract).mark, 0)?;
            }
        }
        if frame.days == 0 {
            self.position = None;
        }
        Ok(())
    }

    fn next_event(&self) -> Result<u64, Error> {
        self.account
            .journal()
            .last()
            .map_or(0, |event| event.sequence)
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

fn open_account(cash: i64, market: Frame) -> Result<OptionAccount, Error> {
    let mut account = OptionAccount::new(cash)?;
    for contract in Contract::ALL {
        account.register(
            contract.series(),
            SeriesSpec {
                kind: contract.kind(),
                strike: STRIKE_MINOR,
                tick_value: 1,
                short_margin: 0,
            },
            market.quote(contract).mark,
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
        assert!(round.position.is_none());
        assert!(round.trades.is_empty());
        assert_eq!(round.fees, 0);
        assert_eq!(round.step(), 0);
    }
}
