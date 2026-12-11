use crate::{Error, Result};

/// Prices are integer ticks; tick_value is in minor currency units.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Contract {
    tick_value: i64,
}

impl Contract {
    pub fn new(tick_value: i64) -> Result<Self> {
        if tick_value <= 0 {
            return Err(Error::InvalidInput);
        }
        Ok(Self { tick_value })
    }

    pub fn tick_value(self) -> i64 {
        self.tick_value
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Long,
    Short,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Position {
    contract: Contract,
    side: Side,
    quantity: u32,
    basis: i64,
}

impl Position {
    pub fn new(contract: Contract, side: Side, quantity: u32, basis: i64) -> Result<Self> {
        if quantity == 0 {
            return Err(Error::InvalidInput);
        }
        Ok(Self {
            contract,
            side,
            quantity,
            basis,
        })
    }

    pub fn pnl(self, mark: i64) -> Result<i64> {
        let delta = i128::from(mark) - i128::from(self.basis);
        let signed = match self.side {
            Side::Long => delta,
            Side::Short => -delta,
        };
        let value = signed
            .checked_mul(i128::from(self.contract.tick_value))
            .and_then(|v| v.checked_mul(i128::from(self.quantity)))
            .ok_or(Error::Overflow)?;
        i64::try_from(value).map_err(|_| Error::Overflow)
    }

    pub(crate) fn contract(self) -> Contract {
        self.contract
    }

    pub(crate) fn side(self) -> Side {
        self.side
    }

    pub(crate) fn quantity(self) -> u32 {
        self.quantity
    }

    pub(crate) fn basis(self) -> i64 {
        self.basis
    }

    pub(crate) fn rebase(&mut self, mark: i64) {
        self.basis = mark;
    }
}
