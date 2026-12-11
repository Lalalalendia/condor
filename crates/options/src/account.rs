use crate::OptionKind;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountError {
    InvalidInput,
    UnknownSeries,
    DuplicateSeries,
    AlreadyStarted,
    ExpiredSeries,
    StaleEvent,
    InsufficientCollateral,
    Overflow,
}

type Result<T> = std::result::Result<T, AccountError>;

/// Premium, strike and underlying prices are integer ticks in the same unit.
/// Tick value includes the contract multiplier and is in minor money units.
/// Short margin is a supplied educational reserve, not an exchange formula.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SeriesSpec {
    pub kind: OptionKind,
    pub strike: i64,
    pub tick_value: i64,
    pub short_margin: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Series {
    spec: SeriesSpec,
    mark: i64,
    quantity: i32,
    expired: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OptionSnapshot {
    pub cash: i64,
    pub market_value: i64,
    pub equity: i64,
    pub collateral: i64,
    pub free_cash: i64,
    pub free_equity: i64,
    pub positions: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OptionFill {
    pub series: u32,
    /// Positive buys, negative sells.
    pub quantity: i32,
    pub price: i64,
    pub fee: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OptionSettlement {
    pub series: u32,
    pub quantity: i32,
    pub underlying: i64,
    pub payoff_ticks: i64,
    pub cash_delta: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountEvent {
    Trade {
        fill: OptionFill,
        premium_cash: i64,
        remaining: i32,
    },
    Revaluation {
        series: u32,
        mark: i64,
        short_margin: i64,
    },
    Settlement(OptionSettlement),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AccountRecord {
    pub sequence: u64,
    pub event: AccountEvent,
}

/// Standalone premium-style account for cash-settled European options.
/// Cash moves at execution and settlement; revaluation does not settle VM.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OptionAccount {
    cash: i64,
    series: BTreeMap<u32, Series>,
    journal: Vec<AccountRecord>,
}

impl OptionAccount {
    pub fn new(cash: i64) -> Result<Self> {
        if cash < 0 {
            return Err(AccountError::InvalidInput);
        }
        Ok(Self {
            cash,
            series: BTreeMap::new(),
            journal: Vec::new(),
        })
    }

    pub fn register(&mut self, id: u32, spec: SeriesSpec, mark: i64) -> Result<()> {
        if !self.journal.is_empty() {
            return Err(AccountError::AlreadyStarted);
        }
        if spec.strike <= 0 || spec.tick_value <= 0 || spec.short_margin < 0 || mark < 0 {
            return Err(AccountError::InvalidInput);
        }
        if self.series.contains_key(&id) {
            return Err(AccountError::DuplicateSeries);
        }
        self.series.insert(
            id,
            Series {
                spec,
                mark,
                quantity: 0,
                expired: false,
            },
        );
        Ok(())
    }

    pub fn position(&self, id: u32) -> Result<i32> {
        Ok(self
            .series
            .get(&id)
            .ok_or(AccountError::UnknownSeries)?
            .quantity)
    }

    pub fn is_expired(&self, id: u32) -> Result<bool> {
        Ok(self
            .series
            .get(&id)
            .ok_or(AccountError::UnknownSeries)?
            .expired)
    }

    pub fn journal(&self) -> &[AccountRecord] {
        &self.journal
    }

    pub fn snapshot(&self) -> Result<OptionSnapshot> {
        let mut value = 0_i128;
        let mut collateral = 0_i128;
        let mut positions = 0;
        for series in self.series.values().filter(|s| s.quantity != 0) {
            value = value
                .checked_add(amount(
                    series.quantity,
                    series.mark,
                    series.spec.tick_value,
                )?)
                .ok_or(AccountError::Overflow)?;
            if series.quantity < 0 {
                collateral = collateral
                    .checked_add(
                        -i128::from(series.quantity) * i128::from(series.spec.short_margin),
                    )
                    .ok_or(AccountError::Overflow)?;
            }
            positions += 1;
        }
        let equity = i128::from(self.cash)
            .checked_add(value)
            .ok_or(AccountError::Overflow)?;
        Ok(OptionSnapshot {
            cash: self.cash,
            market_value: narrow(value)?,
            equity: narrow(equity)?,
            collateral: narrow(collateral)?,
            free_cash: narrow(i128::from(self.cash) - collateral)?,
            free_equity: narrow(
                equity
                    .checked_sub(collateral)
                    .ok_or(AccountError::Overflow)?,
            )?,
            positions,
        })
    }

    pub fn trade(&mut self, event: u64, fill: OptionFill) -> Result<()> {
        self.transact(event, |next| {
            if fill.quantity == 0 || fill.price < 0 || fill.fee < 0 {
                return Err(AccountError::InvalidInput);
            }
            let series = next.active_mut(fill.series)?;
            let previous = series.quantity;
            let remaining = previous
                .checked_add(fill.quantity)
                .ok_or(AccountError::Overflow)?;
            let premium_cash = amount(fill.quantity, fill.price, series.spec.tick_value)?
                .checked_neg()
                .ok_or(AccountError::Overflow)
                .and_then(narrow)?;
            series.quantity = remaining;
            next.cash =
                narrow(i128::from(next.cash) + i128::from(premium_cash) - i128::from(fill.fee))?;
            let snapshot = next.snapshot()?;
            let reducing = previous != 0
                && (remaining == 0 || remaining.signum() == previous.signum())
                && remaining.unsigned_abs() < previous.unsigned_abs();
            if !reducing && (snapshot.free_cash < 0 || snapshot.free_equity < 0) {
                return Err(AccountError::InsufficientCollateral);
            }
            Ok(AccountEvent::Trade {
                fill,
                premium_cash,
                remaining,
            })
        })
        .map(|_| ())
    }

    /// Reprice one series and update its short reserve without moving cash.
    /// Deficits are observable and do not imply an automatic liquidation.
    pub fn revalue(&mut self, event: u64, id: u32, mark: i64, short_margin: i64) -> Result<()> {
        self.transact(event, |next| {
            if mark < 0 || short_margin < 0 {
                return Err(AccountError::InvalidInput);
            }
            let series = next.active_mut(id)?;
            series.mark = mark;
            series.spec.short_margin = short_margin;
            Ok(AccountEvent::Revaluation {
                series: id,
                mark,
                short_margin,
            })
        })
        .map(|_| ())
    }

    /// Final European cash settlement. The premium was already transferred.
    /// Settlement may create a negative cash balance; obligations are not capped.
    pub fn settle(&mut self, event: u64, id: u32, underlying: i64) -> Result<OptionSettlement> {
        let record = self.transact(event, |next| {
            if underlying < 0 {
                return Err(AccountError::InvalidInput);
            }
            let series = next.active_mut(id)?;
            let payoff_ticks = match series.spec.kind {
                OptionKind::Call => (underlying - series.spec.strike).max(0),
                OptionKind::Put => (series.spec.strike - underlying).max(0),
            };
            let cash_delta = narrow(amount(
                series.quantity,
                payoff_ticks,
                series.spec.tick_value,
            )?)?;
            let settlement = OptionSettlement {
                series: id,
                quantity: series.quantity,
                underlying,
                payoff_ticks,
                cash_delta,
            };
            series.quantity = 0;
            series.mark = payoff_ticks;
            series.expired = true;
            next.cash = narrow(i128::from(next.cash) + i128::from(cash_delta))?;
            Ok(AccountEvent::Settlement(settlement))
        })?;
        match record {
            AccountEvent::Settlement(settlement) => Ok(settlement),
            _ => Err(AccountError::InvalidInput),
        }
    }

    fn active_mut(&mut self, id: u32) -> Result<&mut Series> {
        let series = self
            .series
            .get_mut(&id)
            .ok_or(AccountError::UnknownSeries)?;
        if series.expired {
            return Err(AccountError::ExpiredSeries);
        }
        Ok(series)
    }

    fn transact(
        &mut self,
        sequence: u64,
        change: impl FnOnce(&mut Self) -> Result<AccountEvent>,
    ) -> Result<AccountEvent> {
        if sequence <= self.journal.last().map_or(0, |record| record.sequence) {
            return Err(AccountError::StaleEvent);
        }
        let mut next = self.clone();
        let event = change(&mut next)?;
        next.snapshot()?;
        next.journal.push(AccountRecord { sequence, event });
        *self = next;
        Ok(event)
    }
}

fn amount(quantity: i32, ticks: i64, tick_value: i64) -> Result<i128> {
    i128::from(quantity)
        .checked_mul(i128::from(ticks))
        .and_then(|value| value.checked_mul(i128::from(tick_value)))
        .ok_or(AccountError::Overflow)
}

fn narrow(value: i128) -> Result<i64> {
    i64::try_from(value).map_err(|_| AccountError::Overflow)
}
