use super::{Action, Error, FEE, OptionRound, POSITION_LIMIT, Series, Trade, TradeKind, Turn};
use condor_options::{AccountEvent, OptionFill};

impl OptionRound {
    pub(super) fn execute(&mut self, command: Turn) -> Result<(), Error> {
        match command.action {
            Action::Buy | Action::Sell | Action::CloseSeries => self.selected_order(command),
            _ => {
                if command.series.is_some() || command.quantity.is_some() {
                    return Err(Error::InvalidOrder);
                }
                self.quick_order(command.action)
            }
        }
    }

    fn quick_order(&mut self, action: Action) -> Result<(), Error> {
        if matches!(action, Action::Wait) {
            return Ok(());
        }
        let positions = self.positions()?;
        if matches!(action, Action::Close) {
            return match positions.as_slice() {
                [] => Err(Error::NoPosition),
                [(series, quantity)] => self.fill(*series, -*quantity),
                _ => Err(Error::InvalidOrder),
            };
        }
        if !positions.is_empty() {
            return Err(Error::PositionOpen);
        }
        let (id, quantity) = match action {
            Action::BuyCall => (1, 1),
            Action::BuyPut => (2, 1),
            Action::SellCall => (1, -1),
            Action::SellPut => (2, -1),
            _ => return Err(Error::InvalidOrder),
        };
        let series = Series::find(id)?;
        if quantity > 0 {
            let ask = self.current().quote_series(series)?.ask;
            let debit = ask.checked_add(FEE).ok_or(Error::Overflow)?;
            if self.account.snapshot()?.cash < debit {
                return Err(Error::InsufficientCash);
            }
        }
        self.fill(series, quantity)
    }

    fn selected_order(&mut self, command: Turn) -> Result<(), Error> {
        let series = Series::find(command.series.ok_or(Error::InvalidOrder)?)?;
        let previous = self.account.position(series.id)?;
        if matches!(command.action, Action::CloseSeries) {
            if command.quantity.is_some() {
                return Err(Error::InvalidOrder);
            }
            if previous == 0 {
                return Err(Error::NoPosition);
            }
            return self.fill(series, -previous);
        }
        let quantity = command.quantity.ok_or(Error::InvalidOrder)?;
        if !(1..=POSITION_LIMIT).contains(&quantity) {
            return Err(Error::InvalidOrder);
        }
        let quantity = i32::try_from(quantity).map_err(|_| Error::Overflow)?;
        let signed = match command.action {
            Action::Buy => quantity,
            Action::Sell => -quantity,
            _ => return Err(Error::InvalidOrder),
        };
        self.fill(series, signed)
    }

    fn fill(&mut self, series: Series, quantity: i32) -> Result<(), Error> {
        let previous = self.account.position(series.id)?;
        let remaining = previous.checked_add(quantity).ok_or(Error::Overflow)?;
        let gross = self.gross_quantity()? - previous.unsigned_abs() + remaining.unsigned_abs();
        if gross > POSITION_LIMIT {
            return Err(Error::PositionLimit);
        }
        let quote = self.current().quote_series(series)?;
        let price = if quantity > 0 { quote.ask } else { quote.bid };
        // A zero bid may close a long but must not establish a new short.
        if quantity < 0 && remaining < 0 && price == 0 {
            return Err(Error::NoBid);
        }
        let fee = i64::from(quantity.unsigned_abs())
            .checked_mul(FEE)
            .ok_or(Error::Overflow)?;
        let event = self.event()?;
        self.account.trade(
            event,
            OptionFill {
                series: series.id,
                quantity,
                price,
                fee,
            },
        )?;
        let cash_delta = match self.account.journal().last().map(|record| record.event) {
            Some(AccountEvent::Trade { premium_cash, .. }) => premium_cash,
            _ => return Err(Error::Overflow),
        };
        self.record(Trade {
            step: self.step(),
            series: series.id,
            contract: series.contract,
            strike: series.strike,
            kind: trade_kind(previous, remaining, quantity),
            quantity,
            price,
            fee,
            cash_delta,
        })
    }
}

fn trade_kind(previous: i32, remaining: i32, change: i32) -> TradeKind {
    if change > 0 {
        if previous < 0 {
            if remaining > 0 {
                TradeKind::ReversedLong
            } else {
                TradeKind::Covered
            }
        } else {
            TradeKind::Bought
        }
    } else if previous > 0 {
        if remaining < 0 {
            TradeKind::ReversedShort
        } else {
            TradeKind::Sold
        }
    } else {
        TradeKind::Written
    }
}
