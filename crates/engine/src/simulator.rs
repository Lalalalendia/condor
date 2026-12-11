use crate::{Delivery, Error, Event, Record, Result};
use condor_ledger::{Contract, Fill, FillReceipt, Portfolio, Side, Snapshot};
use condor_market::{Market, Scenario};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InstrumentSpec {
    pub contract: Contract,
    pub scenario: Scenario,
    pub margin_per_contract: i64,
    pub fee_per_contract: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Simulator {
    market: Market,
    portfolio: Portfolio,
    specs: BTreeMap<u32, InstrumentSpec>,
    journal: Vec<Record>,
    sequence: u64,
}

impl Simulator {
    pub fn new(seed: u64, cash: i64) -> Result<Self> {
        Ok(Self {
            market: Market::new(seed),
            portfolio: Portfolio::new(cash)?,
            specs: BTreeMap::new(),
            journal: Vec::new(),
            sequence: 0,
        })
    }

    pub fn register(&mut self, id: u32, spec: InstrumentSpec) -> Result<()> {
        if self.sequence != 0 {
            return Err(Error::AlreadyStarted);
        }
        if spec.margin_per_contract < 0 || spec.fee_per_contract < 0 {
            return Err(Error::InvalidInput);
        }
        self.market.add(id, spec.scenario)?;
        self.specs.insert(id, spec);
        Ok(())
    }

    pub fn snapshot(&self) -> Result<Snapshot> {
        Ok(self.portfolio.snapshot()?)
    }

    pub fn price(&self, id: u32) -> Result<i64> {
        Ok(self.market.price(id)?)
    }

    pub fn step(&self) -> u64 {
        self.market.step()
    }

    pub fn journal(&self) -> &[Record] {
        &self.journal
    }

    /// Immediate virtual execution at the current mark, no liquidity model.
    pub fn trade(&mut self, id: u32, side: Side, quantity: u32) -> Result<FillReceipt> {
        self.execute(id, side, quantity, None)
    }

    pub(crate) fn execute_at(
        &mut self,
        id: u32,
        side: Side,
        quantity: u32,
        price: i64,
    ) -> Result<FillReceipt> {
        self.execute(id, side, quantity, Some(price))
    }

    fn execute(
        &mut self,
        id: u32,
        side: Side,
        quantity: u32,
        execution: Option<i64>,
    ) -> Result<FillReceipt> {
        let event = self.next_event()?;
        let fill = self.make_fill(id, side, quantity, execution)?;
        let receipt = self.portfolio.fill(event, fill)?;
        self.record(event, Event::Trade { fill, receipt });
        Ok(receipt)
    }

    fn make_fill(
        &self,
        id: u32,
        side: Side,
        quantity: u32,
        execution: Option<i64>,
    ) -> Result<Fill> {
        let spec = self.spec(id)?;
        self.ensure_active(id)?;
        if quantity == 0 {
            return Err(Error::InvalidInput);
        }
        let current = self.portfolio.net_quantity(id)?;
        let change = match side {
            Side::Long => i64::from(quantity),
            Side::Short => -i64::from(quantity),
        };
        let remaining = (current + change).abs();
        let mark = self.market.price(id)?;
        Ok(Fill {
            instrument: id,
            contract: spec.contract,
            side,
            quantity,
            price: execution.unwrap_or(mark),
            mark,
            fee: multiply(spec.fee_per_contract, i64::from(quantity))?,
            collateral: multiply(spec.margin_per_contract, remaining)?,
        })
    }

    pub fn advance(&mut self, shocks: &BTreeMap<u32, i64>) -> Result<()> {
        let mut market = self.market.clone();
        market.advance(shocks)?;
        let step = market.step();
        self.commit_tick(market, |marks| Event::Tick {
            step,
            shocks: shocks.clone(),
            marks,
        })
    }

    pub(crate) fn advance_historical(
        &mut self,
        timestamp: u64,
        prices: &BTreeMap<u32, i64>,
    ) -> Result<()> {
        let mut market = self.market.clone();
        market.advance_to(prices)?;
        let step = market.step();
        self.commit_tick(market, |_| Event::HistoricalTick {
            step,
            timestamp,
            prices: prices.clone(),
        })
    }

    pub(crate) fn check_initial_prices(&self, prices: &BTreeMap<u32, i64>) -> Result<()> {
        if self.step() != 0 || !self.journal.is_empty() {
            return Err(Error::AlreadyStarted);
        }
        self.market.validate_marks(prices)?;
        for (&id, &price) in prices {
            if self.price(id)? != price {
                return Err(Error::InvalidInput);
            }
        }
        Ok(())
    }

    fn commit_tick(
        &mut self,
        market: Market,
        journal_event: impl FnOnce(BTreeMap<u32, i64>) -> Event,
    ) -> Result<()> {
        let event = self.next_event()?;
        let marks = self
            .portfolio
            .instrument_ids()
            .map(|id| Ok((id, market.price(id)?)))
            .collect::<Result<BTreeMap<_, _>>>()?;
        self.portfolio.mark_all(event, &marks)?;
        self.market = market;
        self.record(event, journal_event(marks));
        Ok(())
    }

    pub fn net_quantity(&self, id: u32) -> Result<i64> {
        Ok(self.portfolio.net_quantity(id)?)
    }

    pub(crate) fn held_instruments(&self) -> Vec<u32> {
        self.portfolio.instrument_ids().collect()
    }

    /// Update the scenario's per-contract margin without moving cash.
    pub fn set_margin(&mut self, id: u32, amount: i64) -> Result<()> {
        self.ensure_active(id)?;
        if amount < 0 {
            return Err(Error::InvalidInput);
        }
        let event = self.next_event()?;
        let spec = self.specs.get_mut(&id).ok_or(Error::UnknownInstrument)?;
        let previous = spec.margin_per_contract;
        let quantity = self.portfolio.net_quantity(id)?.abs();
        let collateral = multiply(amount, quantity)?;
        if quantity > 0 {
            self.portfolio.set_collateral(event, id, collateral)?;
        }
        spec.margin_per_contract = amount;
        self.record(
            event,
            Event::MarginChanged {
                instrument: id,
                previous,
                current: amount,
                collateral,
            },
        );
        Ok(())
    }

    pub(crate) fn spec(&self, id: u32) -> Result<InstrumentSpec> {
        self.specs.get(&id).copied().ok_or(Error::UnknownInstrument)
    }

    fn ensure_active(&self, id: u32) -> Result<()> {
        self.spec(id)?;
        if self.market.is_frozen(id)? {
            return Err(Error::ExpiredInstrument);
        }
        Ok(())
    }

    pub(crate) fn expire(&mut self, id: u32) -> Result<i64> {
        self.ensure_active(id)?;
        let event = self.next_event()?;
        let price = self.market.price(id)?;
        let net = self.portfolio.net_quantity(id)?;
        let final_vm = if net == 0 {
            0
        } else {
            self.portfolio.close(event, id)?
        };
        self.market.freeze(id)?;
        self.record(
            event,
            Event::Expiration {
                instrument: id,
                step: self.market.step(),
                price,
                net,
                final_vm,
            },
        );
        Ok(final_vm)
    }

    pub(crate) fn deliver(&mut self, id: u32, delivery: Delivery) -> Result<()> {
        let event = self.next_event()?;
        self.portfolio.transfer_cash(event, delivery.cash_delta)?;
        self.record(
            event,
            Event::Delivery {
                instrument: id,
                asset: delivery.asset,
                units_delta: delivery.units_delta,
                cash_delta: delivery.cash_delta,
            },
        );
        Ok(())
    }

    pub fn clear(&mut self) -> Result<i64> {
        let event = self.next_event()?;
        let amount = self.portfolio.clear_all(event)?;
        self.record(event, Event::Clearing { amount });
        Ok(amount)
    }

    fn next_event(&self) -> Result<u64> {
        self.sequence.checked_add(1).ok_or(Error::Overflow)
    }

    fn record(&mut self, sequence: u64, event: Event) {
        self.sequence = sequence;
        self.journal.push(Record { sequence, event });
    }
}

fn multiply(left: i64, right: i64) -> Result<i64> {
    left.checked_mul(right).ok_or(Error::Overflow)
}
