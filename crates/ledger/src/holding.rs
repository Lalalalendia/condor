use crate::trade::signed;
use crate::{Contract, Error, Position, Result};
use std::collections::VecDeque;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Holding {
    contract: Contract,
    lots: VecDeque<Position>,
    pub(crate) mark: i64,
    pub(crate) collateral: i64,
}

impl Holding {
    pub(crate) fn new(position: Position, mark: i64, collateral: i64) -> Self {
        Self {
            contract: position.contract(),
            lots: VecDeque::from([position]),
            mark,
            collateral,
        }
    }

    pub(crate) fn net(&self) -> Result<i64> {
        let quantity = self.lots.iter().try_fold(0_u32, |total, lot| {
            total.checked_add(lot.quantity()).ok_or(Error::Overflow)
        })?;
        Ok(self
            .lots
            .front()
            .map_or(0, |lot| signed(lot.side(), quantity)))
    }

    pub(crate) fn pnl(&self) -> Result<i64> {
        let mut total = 0_i128;
        for lot in &self.lots {
            total += i128::from(lot.pnl(self.mark)?);
        }
        narrow(total)
    }

    pub(crate) fn rebase(&mut self) {
        for lot in &mut self.lots {
            lot.rebase(self.mark);
        }
    }

    pub(crate) fn apply(&mut self, incoming: Position) -> Result<i64> {
        if incoming.contract() != self.contract {
            return Err(Error::ContractMismatch);
        }
        if self
            .lots
            .front()
            .is_none_or(|lot| lot.side() == incoming.side())
        {
            self.lots.push_back(incoming);
            self.net()?;
            return Ok(0);
        }
        self.reduce(incoming)
    }

    fn reduce(&mut self, incoming: Position) -> Result<i64> {
        let mut remaining = incoming.quantity();
        let mut realized = 0_i128;
        while remaining > 0 {
            let Some(lot) = self.lots.pop_front() else {
                break;
            };
            let closed = remaining.min(lot.quantity());
            let closed_lot = Position::new(self.contract, lot.side(), closed, lot.basis())?;
            realized += i128::from(closed_lot.pnl(incoming.basis())?);
            remaining -= closed;
            let rest = lot.quantity() - closed;
            if rest > 0 {
                let residual = Position::new(self.contract, lot.side(), rest, lot.basis())?;
                self.lots.push_front(residual);
            }
        }
        if remaining > 0 {
            let residual = Position::new(
                self.contract,
                incoming.side(),
                remaining,
                incoming.basis(),
            )?;
            self.lots.push_back(residual);
        }
        narrow(realized)
    }
}

pub(crate) fn narrow(value: i128) -> Result<i64> {
    i64::try_from(value).map_err(|_| Error::Overflow)
}
