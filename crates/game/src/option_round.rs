use crate::scenario::{CASH, FEE, POSITION_LIMIT};
use condor_options::{AccountError, AccountEvent, OptionAccount, OptionFill};
use serde::{Deserialize, Serialize};

mod quotes;

use quotes::{PRICES, RATE_PERCENT, SERIES, SHORT_MARGIN, TURNS, VOLATILITY_PERCENT};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OptionRoundError {
    StaleTurn,
    Finished,
    InvalidOrder,
    PositionLimit,
    NoBid,
    InsufficientCollateral,
    Engine,
}

impl From<AccountError> for OptionRoundError {
    fn from(error: AccountError) -> Self {
        match error {
            AccountError::InsufficientCollateral => Self::InsufficientCollateral,
            _ => Self::Engine,
        }
    }
}

impl From<condor_options::Error> for OptionRoundError {
    fn from(_: condor_options::Error) -> Self {
        Self::Engine
    }
}

type Result<T> = std::result::Result<T, OptionRoundError>;

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Action {
    Buy,
    Sell,
    Close,
    Wait,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OptionTurn {
    turn: usize,
    action: Action,
    series: Option<u32>,
    quantity: Option<u32>,
}

#[derive(Clone, Copy, Serialize)]
struct Sample {
    price: i64,
    equity: i64,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
struct Trade {
    step: usize,
    series: u32,
    quantity: i32,
    price: i64,
    premium_cash: i64,
    fee: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Settlement {
    series: u32,
    quantity: i32,
    payoff: i64,
    cash_delta: i64,
}

#[derive(Serialize)]
struct PositionQuote {
    #[serde(flatten)]
    quote: quotes::Quote,
    position: i32,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View<'a> {
    id: u32,
    turn: usize,
    turns: usize,
    underlying: i64,
    days_left: u32,
    volatility_percent: u32,
    rate_percent: u32,
    position_limit: u32,
    fee_per_contract: i64,
    short_margin_per_contract: i64,
    cash: i64,
    market_value: i64,
    equity: i64,
    pnl: i128,
    collateral: i64,
    free_cash: i64,
    free_equity: i64,
    fees: i64,
    max_drawdown: i128,
    board: Vec<PositionQuote>,
    samples: &'a [Sample],
    trades: &'a [Trade],
    settlements: Vec<Settlement>,
    finished: bool,
}

#[derive(Clone)]
pub struct OptionRound {
    id: u32,
    turn: usize,
    account: OptionAccount,
    samples: Vec<Sample>,
    trades: Vec<Trade>,
    peak: i64,
    max_drawdown: i128,
}

impl OptionRound {
    pub fn new(id: u32) -> Result<Self> {
        let mut account = OptionAccount::new(CASH)?;
        for (quote, &(_, kind, strike)) in quotes::board(0)?.iter().zip(&SERIES) {
            account.register(quote.id, quotes::spec(kind, strike), quote.mark)?;
        }
        let mut round = Self {
            id,
            turn: 0,
            account,
            samples: Vec::new(),
            trades: Vec::new(),
            peak: CASH,
            max_drawdown: 0,
        };
        round.sample()?;
        Ok(round)
    }

    pub fn play(&mut self, turn: OptionTurn) -> Result<()> {
        if turn.turn != self.turn {
            return Err(OptionRoundError::StaleTurn);
        }
        if self.turn == TURNS {
            return Err(OptionRoundError::Finished);
        }
        let mut next = self.clone();
        next.execute(turn)?;
        next.turn += 1;
        next.advance()?;
        next.sample()?;
        *self = next;
        Ok(())
    }

    pub fn view(&self) -> Result<View<'_>> {
        let snapshot = self.account.snapshot()?;
        let board = quotes::board(self.turn)?
            .into_iter()
            .map(|quote| {
                Ok(PositionQuote {
                    quote,
                    position: self.account.position(quote.id)?,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let settlements = self
            .account
            .journal()
            .iter()
            .filter_map(|record| match record.event {
                AccountEvent::Settlement(settlement) if settlement.quantity != 0 => {
                    Some(Settlement {
                        series: settlement.series,
                        quantity: settlement.quantity,
                        payoff: settlement.payoff_ticks,
                        cash_delta: settlement.cash_delta,
                    })
                }
                _ => None,
            })
            .collect();
        Ok(View {
            id: self.id,
            turn: self.turn,
            turns: TURNS,
            underlying: PRICES[self.turn],
            days_left: quotes::days_left(self.turn),
            volatility_percent: VOLATILITY_PERCENT,
            rate_percent: RATE_PERCENT,
            position_limit: POSITION_LIMIT,
            fee_per_contract: FEE,
            short_margin_per_contract: SHORT_MARGIN,
            cash: snapshot.cash,
            market_value: snapshot.market_value,
            equity: snapshot.equity,
            pnl: i128::from(snapshot.equity) - i128::from(CASH),
            collateral: snapshot.collateral,
            free_cash: snapshot.free_cash,
            free_equity: snapshot.free_equity,
            fees: self.trades.iter().map(|trade| trade.fee).sum(),
            max_drawdown: self.max_drawdown,
            board,
            samples: &self.samples,
            trades: &self.trades,
            settlements,
            finished: self.turn == TURNS,
        })
    }

    fn execute(&mut self, command: OptionTurn) -> Result<()> {
        if matches!(command.action, Action::Wait) {
            return if command.series.is_none() && command.quantity.is_none() {
                Ok(())
            } else {
                Err(OptionRoundError::InvalidOrder)
            };
        }
        let id = command.series.ok_or(OptionRoundError::InvalidOrder)?;
        let quote = quotes::board(self.turn)?
            .into_iter()
            .find(|quote| quote.id == id)
            .ok_or(OptionRoundError::InvalidOrder)?;
        let position = self.account.position(id)?;
        let change = order_quantity(command, position)?;
        self.check_limit(id, position, change)?;
        let price = if change > 0 {
            quote.ask.ok_or(OptionRoundError::Finished)?
        } else {
            quote.bid.ok_or(OptionRoundError::NoBid)?
        };
        let fee = i64::from(change.unsigned_abs()) * FEE;
        let event = self.event()?;
        self.account.trade(
            event,
            OptionFill {
                series: id,
                quantity: change,
                price,
                fee,
            },
        )?;
        let premium_cash = self
            .account
            .journal()
            .last()
            .and_then(|record| match record.event {
                AccountEvent::Trade { premium_cash, .. } => Some(premium_cash),
                _ => None,
            })
            .ok_or(OptionRoundError::Engine)?;
        self.trades.push(Trade {
            step: self.turn,
            series: id,
            quantity: change,
            price,
            premium_cash,
            fee,
        });
        self.observe()
    }

    fn check_limit(&self, id: u32, position: i32, change: i32) -> Result<()> {
        let mut exposure = u64::from((position + change).unsigned_abs());
        for &(other, _, _) in &SERIES {
            if other != id {
                exposure += u64::from(self.account.position(other)?.unsigned_abs());
            }
        }
        if exposure > u64::from(POSITION_LIMIT) {
            return Err(OptionRoundError::PositionLimit);
        }
        Ok(())
    }

    fn advance(&mut self) -> Result<()> {
        for quote in quotes::board(self.turn)? {
            let event = self.event()?;
            if self.turn == TURNS {
                self.account.settle(event, quote.id, PRICES[self.turn])?;
            } else {
                self.account
                    .revalue(event, quote.id, quote.mark, SHORT_MARGIN)?;
            }
        }
        Ok(())
    }

    fn event(&self) -> Result<u64> {
        self.account
            .journal()
            .last()
            .map_or(0, |record| record.sequence)
            .checked_add(1)
            .ok_or(OptionRoundError::Engine)
    }

    fn observe(&mut self) -> Result<()> {
        let equity = self.account.snapshot()?.equity;
        self.peak = self.peak.max(equity);
        self.max_drawdown = self
            .max_drawdown
            .max(i128::from(self.peak) - i128::from(equity));
        Ok(())
    }

    fn sample(&mut self) -> Result<()> {
        self.observe()?;
        self.samples.push(Sample {
            price: PRICES[self.turn],
            equity: self.account.snapshot()?.equity,
        });
        Ok(())
    }
}

fn order_quantity(command: OptionTurn, position: i32) -> Result<i32> {
    if matches!(command.action, Action::Close) {
        return if position != 0 && command.quantity.is_none() {
            Ok(-position)
        } else {
            Err(OptionRoundError::InvalidOrder)
        };
    }
    let quantity = command.quantity.ok_or(OptionRoundError::InvalidOrder)?;
    if !(1..=POSITION_LIMIT).contains(&quantity) {
        return Err(OptionRoundError::InvalidOrder);
    }
    match command.action {
        Action::Buy => Ok(quantity as i32),
        Action::Sell => Ok(-(quantity as i32)),
        _ => Err(OptionRoundError::InvalidOrder),
    }
}
