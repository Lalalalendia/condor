mod market;

use crate::round::identity::record_key;
use crate::scenario::{CASH, FEE};
use condor_options::{AccountError, OptionAccount, OptionFill, OptionKind, SeriesSpec};
use market::{Frame, STRIKE, TURNS};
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

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
enum Contract {
    Call,
    Put,
}

const CONTRACTS: [Contract; 2] = [Contract::Call, Contract::Put];

impl Contract {
    fn id(self) -> u32 {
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

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    BuyCall,
    BuyPut,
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
    position: Option<Contract>,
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
    history: Vec<Frame>,
    trades: Vec<Trade>,
}

impl OptionRound {
    pub fn new(id: u32) -> Result<Self, Error> {
        let initial = Frame::at(0)?;
        let mut account = OptionAccount::new(CASH)?;
        for contract in CONTRACTS {
            // The game quotes premiums in kopecks, so a ledger tick is one kopeck.
            account.register(
                contract.id(),
                SeriesSpec {
                    kind: contract.kind(),
                    strike: STRIKE * 100,
                    tick_value: 1,
                    short_margin: SHORT_MARGIN,
                },
                initial.quote(contract).mark,
            )?;
        }
        Ok(Self {
            id,
            account,
            peak: CASH,
            max_drawdown: 0,
            fees: 0,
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
            Action::BuyCall => next.open(Contract::Call, 1, current)?,
            Action::BuyPut => next.open(Contract::Put, 1, current)?,
            Action::SellCall => next.open(Contract::Call, -1, current)?,
            Action::SellPut => next.open(Contract::Put, -1, current)?,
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
            position: position.map(|(contract, _)| contract),
            quantity: position.map_or(0, |(_, quantity)| quantity),
            market_value: snapshot.market_value,
            collateral: snapshot.collateral,
            free_cash: snapshot.free_cash,
            free_equity: snapshot.free_equity,
            short_margin: SHORT_MARGIN,
            finished: self.step() == TURNS,
            market,
            attribution,
            history: &self.history,
            trades: &self.trades,
        })
    }

    fn position(&self) -> Result<Option<(Contract, i32)>, Error> {
        for contract in CONTRACTS {
            let quantity = self.account.position(contract.id())?;
            if quantity != 0 {
                return Ok(Some((contract, quantity)));
            }
        }
        Ok(None)
    }

    fn open(&mut self, contract: Contract, quantity: i32, market: Frame) -> Result<(), Error> {
        if self.position()?.is_some() {
            return Err(Error::PositionOpen);
        }
        let quote = market.quote(contract);
        let (price, kind) = if quantity > 0 {
            let debit = quote.ask.checked_add(FEE).ok_or(Error::Overflow)?;
            if self.account.snapshot()?.cash < debit {
                return Err(Error::InsufficientCash);
            }
            (quote.ask, TradeKind::Bought)
        } else {
            if quote.bid == 0 {
                return Err(Error::NoBid);
            }
            (quote.bid, TradeKind::Written)
        };
        self.fill(contract, quantity, price, kind)
    }

    fn close(&mut self, market: Frame) -> Result<(), Error> {
        let (contract, quantity) = self.position()?.ok_or(Error::NoPosition)?;
        let quote = market.quote(contract);
        let (price, kind) = if quantity > 0 {
            (quote.bid, TradeKind::Sold)
        } else {
            (quote.ask, TradeKind::Covered)
        };
        self.fill(contract, -quantity, price, kind)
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
