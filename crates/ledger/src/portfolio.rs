use crate::holding::{Holding, narrow};
use crate::trade::signed;
use crate::{Error, Fill, FillReceipt, Position, Result};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Snapshot {
    pub cash: i64,
    pub unrealized: i64,
    pub equity: i64,
    pub collateral: i64,
    pub free: i64,
    pub positions: usize,
}

/// One net holding per instrument; collateral is supplied by the scenario.
/// The journal sequence covers every mutation, not just clearing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Portfolio {
    cash: i64,
    holdings: BTreeMap<u32, Holding>,
    last_event: u64,
}

impl Portfolio {
    pub fn new(cash: i64) -> Result<Self> {
        if cash < 0 {
            return Err(Error::InvalidInput);
        }
        Ok(Self {
            cash,
            holdings: BTreeMap::new(),
            last_event: 0,
        })
    }

    pub fn snapshot(&self) -> Result<Snapshot> {
        let mut pnl = 0_i128;
        let mut collateral = 0_i128;
        for holding in self.holdings.values() {
            pnl += i128::from(holding.pnl()?);
            collateral += i128::from(holding.collateral);
        }
        let equity = i128::from(self.cash) + pnl;
        Ok(Snapshot {
            cash: self.cash,
            unrealized: narrow(pnl)?,
            equity: narrow(equity)?,
            collateral: narrow(collateral)?,
            free: narrow(equity - collateral)?,
            positions: self.holdings.len(),
        })
    }

    pub fn instrument_ids(&self) -> impl Iterator<Item = u32> + '_ {
        self.holdings.keys().copied()
    }

    pub fn net_quantity(&self, instrument: u32) -> Result<i64> {
        self.holdings.get(&instrument).map_or(Ok(0), Holding::net)
    }

    pub fn open(
        &mut self,
        event: u64,
        instrument: u32,
        position: Position,
        collateral: i64,
    ) -> Result<()> {
        self.transact(event, |next| {
            if collateral < 0 {
                return Err(Error::InvalidInput);
            }
            if next.holdings.contains_key(&instrument) {
                return Err(Error::PositionAlreadyOpen);
            }
            next.holdings.insert(
                instrument,
                Holding::new(position, position.basis(), collateral),
            );
            if next.snapshot()?.free < 0 {
                return Err(Error::InsufficientCollateral);
            }
            Ok(())
        })
    }

    pub fn fill(&mut self, event: u64, fill: Fill) -> Result<FillReceipt> {
        self.transact(event, |next| next.apply_fill(fill))
    }

    fn apply_fill(&mut self, fill: Fill) -> Result<FillReceipt> {
        if fill.fee < 0 || fill.collateral < 0 {
            return Err(Error::InvalidInput);
        }
        let incoming = Position::new(fill.contract, fill.side, fill.quantity, fill.price)?;
        let before = self.net_quantity(fill.instrument)?;
        let change = signed(fill.side, fill.quantity);
        let reducing = before.signum() == -change.signum() && change.abs() <= before.abs();
        let realized = self.update_holding(fill, incoming)?;
        let remaining = self.net_quantity(fill.instrument)?;
        self.cash = narrow(i128::from(self.cash) + i128::from(realized) - i128::from(fill.fee))?;
        if !reducing && self.snapshot()?.free < 0 {
            return Err(Error::InsufficientCollateral);
        }
        Ok(FillReceipt {
            realized,
            fee: fill.fee,
            remaining,
        })
    }

    fn update_holding(&mut self, fill: Fill, incoming: Position) -> Result<i64> {
        let Some(holding) = self.holdings.get_mut(&fill.instrument) else {
            self.holdings.insert(
                fill.instrument,
                Holding::new(incoming, fill.mark, fill.collateral),
            );
            return Ok(0);
        };
        let realized = holding.apply(incoming)?;
        holding.mark = fill.mark;
        holding.collateral = fill.collateral;
        if holding.net()? == 0 {
            if fill.collateral != 0 {
                return Err(Error::InvalidInput);
            }
            self.holdings.remove(&fill.instrument);
        }
        Ok(realized)
    }

    pub fn mark(&mut self, event: u64, instrument: u32, price: i64) -> Result<()> {
        self.transact(event, |next| {
            next.holding_mut(instrument)?.mark = price;
            Ok(())
        })
    }

    /// The mark set must contain exactly the currently held instruments.
    pub fn mark_all(&mut self, event: u64, marks: &BTreeMap<u32, i64>) -> Result<()> {
        self.transact(event, |next| {
            if marks.len() != next.holdings.len() {
                return Err(Error::InvalidInput);
            }
            for (&instrument, &price) in marks {
                next.holding_mut(instrument)?.mark = price;
            }
            Ok(())
        })
    }

    pub fn set_collateral(&mut self, event: u64, instrument: u32, amount: i64) -> Result<()> {
        self.transact(event, |next| {
            if amount < 0 {
                return Err(Error::InvalidInput);
            }
            next.holding_mut(instrument)?.collateral = amount;
            Ok(())
        })
    }

    /// Settle all holdings at their stored marks as one atomic event.
    pub fn clear_all(&mut self, event: u64) -> Result<i64> {
        self.transact(event, |next| {
            let snapshot = next.snapshot()?;
            next.cash = snapshot.equity;
            for holding in next.holdings.values_mut() {
                holding.rebase();
            }
            Ok(snapshot.unrealized)
        })
    }

    /// Close one entire holding at its stored mark, leaving others open.
    pub fn close(&mut self, event: u64, instrument: u32) -> Result<i64> {
        self.transact(event, |next| {
            let holding = next.holdings.remove(&instrument).ok_or(Error::NoPosition)?;
            let pnl = holding.pnl()?;
            next.cash = next.cash.checked_add(pnl).ok_or(Error::Overflow)?;
            Ok(pnl)
        })
    }

    /// Transfer settled cash without treating collateral as cash.
    /// A debit must be covered by both settled cash and free equity.
    pub fn transfer_cash(&mut self, event: u64, delta: i64) -> Result<()> {
        self.transact(event, |next| {
            let cash = i128::from(next.cash) + i128::from(delta);
            if delta < 0 {
                let free = i128::from(next.snapshot()?.free) + i128::from(delta);
                if cash < 0 || free < 0 {
                    return Err(Error::InsufficientCollateral);
                }
            }
            next.cash = narrow(cash)?;
            Ok(())
        })
    }

    fn holding_mut(&mut self, instrument: u32) -> Result<&mut Holding> {
        self.holdings.get_mut(&instrument).ok_or(Error::NoPosition)
    }

    fn transact<T>(
        &mut self,
        event: u64,
        update: impl FnOnce(&mut Self) -> Result<T>,
    ) -> Result<T> {
        if event <= self.last_event {
            return Err(Error::StaleEvent);
        }
        let mut next = self.clone();
        let value = update(&mut next)?;
        next.snapshot()?;
        next.last_event = event;
        *self = next;
        Ok(value)
    }
}
