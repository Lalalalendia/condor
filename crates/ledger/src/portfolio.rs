use crate::{Error, Position, Result};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Holding {
    position: Position,
    mark: i64,
    collateral: i64,
}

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
            pnl += i128::from(holding.position.pnl(holding.mark)?);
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
                Holding {
                    position,
                    mark: position.basis(),
                    collateral,
                },
            );
            if next.snapshot()?.free < 0 {
                return Err(Error::InsufficientCollateral);
            }
            Ok(())
        })
    }

    pub fn mark(&mut self, event: u64, instrument: u32, price: i64) -> Result<()> {
        self.transact(event, |next| {
            let holding = next.holding_mut(instrument)?;
            holding.mark = price;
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
                holding.position.rebase(holding.mark);
            }
            Ok(snapshot.unrealized)
        })
    }

    /// Close one entire holding at its stored mark, leaving others open.
    pub fn close(&mut self, event: u64, instrument: u32) -> Result<i64> {
        self.transact(event, |next| {
            let holding = next.holdings.remove(&instrument).ok_or(Error::NoPosition)?;
            let pnl = holding.position.pnl(holding.mark)?;
            next.cash = next.cash.checked_add(pnl).ok_or(Error::Overflow)?;
            Ok(pnl)
        })
    }

    fn holding_mut(&mut self, instrument: u32) -> Result<&mut Holding> {
        self.holdings.get_mut(&instrument).ok_or(Error::NoPosition)
    }

    // Copy-on-write prototype: validate the entire projected account first.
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

fn narrow(value: i128) -> Result<i64> {
    i64::try_from(value).map_err(|_| Error::Overflow)
}
