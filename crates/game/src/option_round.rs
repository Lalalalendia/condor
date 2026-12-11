mod market;
mod orders;
mod series;

use crate::round::identity::record_key;
use crate::scenario::{CASH, FEE, POSITION_LIMIT};
use condor_options::{AccountError, OptionAccount, SeriesSpec};
use market::{Frame, STRIKE, TURNS};
use serde::{Deserialize, Serialize};
use series::{BoardRow, Contract, SERIES, Series};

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
    InvalidOrder,
    PositionLimit,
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
    SellCall,
    SellPut,
    Buy,
    Sell,
    CloseSeries,
    Close,
    Wait,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Turn {
    turn: usize,
    action: Action,
    series: Option<u32>,
    quantity: Option<u32>,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
enum TradeKind {
    Bought,
    Sold,
    Written,
    Covered,
    ReversedLong,
    ReversedShort,
    Expired,
    ExpiredShort,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
struct Trade {
    step: usize,
    series: u32,
    contract: Contract,
    strike: i64,
    kind: TradeKind,
    quantity: i32,
    price: i64,
    fee: i64,
    cash_delta: i64,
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
    position_count: usize,
    gross_quantity: u32,
    position_limit: u32,
    market_value: i64,
    collateral: i64,
    free_cash: i64,
    free_equity: i64,
    short_margin: i64,
    finished: bool,
    market: Frame,
    board: Vec<BoardRow>,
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
        for series in SERIES {
            account.register(
                series.id,
                SeriesSpec {
                    kind: series.contract.kind(),
                    strike: series.strike * 100,
                    tick_value: 1,
                    short_margin: SHORT_MARGIN,
                },
                initial.quote_series(series)?.mark,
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
        next.execute(command)?;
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
        let positions = self.positions()?;
        let single = if positions.len() == 1 {
            positions.first().copied()
        } else {
            None
        };
        let attribution = self
            .history
            .iter()
            .rev()
            .nth(1)
            .map(|previous| market.change_from(*previous))
            .transpose()?;
        let board = self.board(market)?;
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
            position: single.map(|(series, _)| series.contract),
            quantity: single.map_or(0, |(_, quantity)| quantity),
            position_count: positions.len(),
            gross_quantity: self.gross_quantity()?,
            position_limit: POSITION_LIMIT,
            market_value: snapshot.market_value,
            collateral: snapshot.collateral,
            free_cash: snapshot.free_cash,
            free_equity: snapshot.free_equity,
            short_margin: SHORT_MARGIN,
            finished: self.step() == TURNS,
            market,
            board,
            attribution,
            history: &self.history,
            trades: &self.trades,
        })
    }

    fn board(&self, market: Frame) -> Result<Vec<BoardRow>, Error> {
        SERIES
            .iter()
            .map(|&series| {
                Ok(BoardRow {
                    id: series.id,
                    contract: series.contract,
                    strike: series.strike,
                    quantity: self.account.position(series.id)?,
                    quote: market.quote_series(series)?,
                })
            })
            .collect()
    }

    fn positions(&self) -> Result<Vec<(Series, i32)>, Error> {
        let mut positions = Vec::new();
        for series in SERIES {
            let quantity = self.account.position(series.id)?;
            if quantity != 0 {
                positions.push((series, quantity));
            }
        }
        Ok(positions)
    }

    fn gross_quantity(&self) -> Result<u32, Error> {
        self.positions()?.iter().try_fold(0_u32, |total, (_, quantity)| {
            total.checked_add(quantity.unsigned_abs()).ok_or(Error::Overflow)
        })
    }

    fn advance(&mut self, frame: Frame) -> Result<(), Error> {
        for series in SERIES {
            let event = self.event()?;
            if frame.days == 0 {
                let settlement =
                    self.account
                        .settle(event, series.id, frame.settlement_price()?)?;
                let kind = match settlement.quantity.cmp(&0) {
                    std::cmp::Ordering::Greater => TradeKind::Expired,
                    std::cmp::Ordering::Less => TradeKind::ExpiredShort,
                    std::cmp::Ordering::Equal => continue,
                };
                self.record(Trade {
                    step: self.step(),
                    series: series.id,
                    contract: series.contract,
                    strike: series.strike,
                    kind,
                    quantity: settlement.quantity,
                    price: settlement.payoff_ticks,
                    fee: 0,
                    cash_delta: settlement.cash_delta,
                })?;
            } else {
                self.account.revalue(
                    event,
                    series.id,
                    frame.quote_series(series)?.mark,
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

    fn record(&mut self, trade: Trade) -> Result<(), Error> {
        self.fees = self.fees.checked_add(trade.fee).ok_or(Error::Overflow)?;
        self.trades.push(trade);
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
