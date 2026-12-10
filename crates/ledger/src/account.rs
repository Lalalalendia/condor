use crate::{Error, Position, Result};

/// Single-position, single-currency, in-memory ledger for M01.
/// Collateral is a reservation, never an expense.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    cash: i64,
    collateral: i64,
    position: Option<Position>,
    last_event: u64,
}

impl Account {
    pub fn new(cash: i64) -> Result<Self> {
        if cash < 0 {
            return Err(Error::InvalidInput);
        }
        Ok(Self {
            cash,
            collateral: 0,
            position: None,
            last_event: 0,
        })
    }

    pub fn cash(&self) -> i64 {
        self.cash
    }

    pub fn collateral(&self) -> i64 {
        self.collateral
    }

    pub fn equity(&self, mark: i64) -> Result<i64> {
        let pnl = self.position.map_or(Ok(0), |p| p.pnl(mark))?;
        self.cash.checked_add(pnl).ok_or(Error::Overflow)
    }

    pub fn free(&self, mark: i64) -> Result<i64> {
        self.equity(mark)?
            .checked_sub(self.collateral)
            .ok_or(Error::Overflow)
    }

    pub fn open(&mut self, position: Position, collateral: i64) -> Result<()> {
        if self.position.is_some() {
            return Err(Error::PositionAlreadyOpen);
        }
        if collateral < 0 {
            return Err(Error::InvalidInput);
        }
        if collateral > self.cash {
            return Err(Error::InsufficientCollateral);
        }
        self.position = Some(position);
        self.collateral = collateral;
        Ok(())
    }

    /// Apply a strictly increasing clearing sequence. Failure is atomic.
    pub fn clear(&mut self, event: u64, mark: i64) -> Result<i64> {
        if event <= self.last_event {
            return Err(Error::StaleEvent);
        }
        let mut position = self.position.ok_or(Error::NoPosition)?;
        let pnl = position.pnl(mark)?;
        let cash = self.cash.checked_add(pnl).ok_or(Error::Overflow)?;
        position.rebase(mark);
        self.cash = cash;
        self.position = Some(position);
        self.last_event = event;
        Ok(pnl)
    }

    /// Set externally supplied total margin; deficit is allowed and observable.
    pub fn set_collateral(&mut self, collateral: i64) -> Result<()> {
        if self.position.is_none() {
            return Err(Error::NoPosition);
        }
        if collateral < 0 {
            return Err(Error::InvalidInput);
        }
        self.collateral = collateral;
        Ok(())
    }

    pub fn close(&mut self, event: u64, mark: i64) -> Result<i64> {
        let pnl = self.clear(event, mark)?;
        self.position = None;
        self.collateral = 0;
        Ok(pnl)
    }
}
