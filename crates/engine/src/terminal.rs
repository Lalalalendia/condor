use crate::book::Quote;
use crate::{Book, BookConfig, Error, InstrumentSpec, Order, OrderEvent, OrderKind, OrderStatus};
use crate::{ExpiryReceipt, ExpirySpec, Result, RiskEvent, RiskPolicy, Simulator};
use condor_ledger::Side;
use std::collections::BTreeMap;

mod expiry_control;
mod risk_control;

/// Small, single-user educational execution model. No real exchange connection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Terminal {
    sim: Simulator,
    configs: BTreeMap<u32, BookConfig>,
    books: BTreeMap<u32, Book>,
    orders: BTreeMap<u64, Order>,
    events: Vec<OrderEvent>,
    next_id: u64,
    risk_policy: Option<RiskPolicy>,
    risk_events: Vec<RiskEvent>,
    liquidating: bool,
    expiries: BTreeMap<u32, ExpirySpec>,
    settlements: BTreeMap<u32, ExpiryReceipt>,
    inventory: BTreeMap<u32, i64>,
}

impl Terminal {
    pub fn new(seed: u64, cash: i64) -> Result<Self> {
        Ok(Self {
            sim: Simulator::new(seed, cash)?,
            configs: BTreeMap::new(),
            books: BTreeMap::new(),
            orders: BTreeMap::new(),
            events: Vec::new(),
            next_id: 0,
            risk_policy: None,
            risk_events: Vec::new(),
            liquidating: false,
            expiries: BTreeMap::new(),
            settlements: BTreeMap::new(),
            inventory: BTreeMap::new(),
        })
    }

    pub fn register(&mut self, id: u32, spec: InstrumentSpec, config: BookConfig) -> Result<()> {
        if self.next_id != 0 {
            return Err(Error::AlreadyStarted);
        }
        let book = Book::new(spec.scenario.initial, config)?;
        self.sim.register(id, spec)?;
        self.configs.insert(id, config);
        self.books.insert(id, book);
        Ok(())
    }

    pub fn simulator(&self) -> &Simulator {
        &self.sim
    }

    pub fn book(&self, id: u32) -> Result<&Book> {
        if self.settlements.contains_key(&id) {
            return Err(Error::ExpiredInstrument);
        }
        self.books.get(&id).ok_or(Error::UnknownInstrument)
    }

    pub fn order(&self, id: u64) -> Option<Order> {
        self.orders.get(&id).copied()
    }

    pub fn events(&self) -> &[OrderEvent] {
        &self.events
    }

    pub fn submit(
        &mut self,
        instrument: u32,
        side: Side,
        kind: OrderKind,
        quantity: u32,
    ) -> Result<Order> {
        self.book(instrument)?;
        if self.has_pending_delivery() {
            return Err(Error::DeliveryPending);
        }
        if self.liquidating {
            return Err(Error::LiquidationActive);
        }
        if quantity == 0 {
            return Err(Error::InvalidInput);
        }
        let mut next = self.clone();
        let id = next.next_id.checked_add(1).ok_or(Error::Overflow)?;
        next.next_id = id;
        let order = Order {
            id,
            instrument,
            side,
            kind,
            quantity,
            remaining: quantity,
            status: OrderStatus::Working,
        };
        next.orders.insert(id, order);
        next.events.push(OrderEvent::Submitted(order));
        next.process(id)?;
        next.reconcile_risk()?;
        let result = next.order(id).ok_or(Error::UnknownOrder)?;
        *self = next;
        Ok(result)
    }

    pub fn cancel(&mut self, id: u64) -> Result<Order> {
        let mut order = self.order(id).ok_or(Error::UnknownOrder)?;
        if order.status != OrderStatus::Working {
            return Err(Error::OrderNotWorking);
        }
        order.status = OrderStatus::Cancelled;
        self.finish(order);
        self.orders.insert(id, order);
        Ok(order)
    }

    /// Rebuild external liquidity once, then process resting orders by arrival ID.
    pub fn advance(&mut self, shocks: &BTreeMap<u32, i64>) -> Result<()> {
        self.advance_with_margins(shocks, &BTreeMap::new())
    }

    /// Apply simultaneous price and margin shocks before evaluating resting orders.
    pub fn advance_with_margins(
        &mut self,
        shocks: &BTreeMap<u32, i64>,
        margins: &BTreeMap<u32, i64>,
    ) -> Result<()> {
        self.apply_tick(margins, |sim| sim.advance(shocks))
    }

    pub(crate) fn advance_historical(
        &mut self,
        timestamp: u64,
        prices: &BTreeMap<u32, i64>,
        margins: &BTreeMap<u32, i64>,
    ) -> Result<()> {
        self.apply_tick(margins, |sim| {
            sim.advance_historical(timestamp, prices)
        })
    }

    fn apply_tick(
        &mut self,
        margins: &BTreeMap<u32, i64>,
        advance: impl FnOnce(&mut Simulator) -> Result<()>,
    ) -> Result<()> {
        let mut next = self.clone();
        advance(&mut next.sim)?;
        for (&id, &margin) in margins {
            next.sim.set_margin(id, margin)?;
        }
        next.settle_due()?;
        for (&id, &config) in &next.configs {
            let book = Book::new(next.sim.price(id)?, config)?;
            next.books.insert(id, book);
        }
        next.try_deliveries()?;
        next.reconcile_risk()?;
        let working: Vec<u64> = next
            .orders
            .values()
            .filter(|order| order.status == OrderStatus::Working)
            .map(|order| order.id)
            .collect();
        for id in working {
            if next
                .order(id)
                .is_some_and(|o| o.status == OrderStatus::Working)
            {
                next.process(id)?;
                next.reconcile_risk()?;
            }
        }
        *self = next;
        Ok(())
    }

    pub fn clear(&mut self) -> Result<i64> {
        let mut next = self.clone();
        let amount = next.sim.clear()?;
        next.try_deliveries()?;
        next.reconcile_risk()?;
        *self = next;
        Ok(amount)
    }

    fn process(&mut self, id: u64) -> Result<()> {
        let mut order = self.order(id).ok_or(Error::UnknownOrder)?;
        if !order.eligible(self.sim.price(order.instrument)?) {
            return Ok(());
        }
        if matches!(order.kind, OrderKind::StopMarket { .. }) {
            self.events.push(OrderEvent::Triggered(id));
        }
        self.execute(&mut order)?;
        if order.status == OrderStatus::Working {
            if order.remaining == 0 {
                order.status = OrderStatus::Filled;
            } else if order.limit().is_none() {
                order.status = OrderStatus::Cancelled;
            }
        }
        if order.status != OrderStatus::Working {
            self.finish(order);
        }
        self.orders.insert(id, order);
        Ok(())
    }

    fn execute(&mut self, order: &mut Order) -> Result<()> {
        while order.remaining > 0 {
            let Some(quote) =
                self.book(order.instrument)?
                    .quote(order.side, order.limit(), order.remaining)
            else {
                break;
            };
            if !self.execute_level(order, quote)? {
                break;
            }
        }
        Ok(())
    }

    fn execute_level(&mut self, order: &mut Order, quote: Quote) -> Result<bool> {
        let result = self
            .sim
            .execute_at(order.instrument, order.side, quote.quantity, quote.price);
        let receipt = match result {
            Ok(receipt) => receipt,
            Err(Error::Ledger(condor_ledger::Error::InsufficientCollateral)) => {
                order.status = OrderStatus::Rejected;
                return Ok(false);
            }
            Err(error) => return Err(error),
        };
        self.books
            .get_mut(&order.instrument)
            .ok_or(Error::UnknownInstrument)?
            .consume(order.side, quote);
        order.remaining -= quote.quantity;
        self.events.push(OrderEvent::Execution {
            id: order.id,
            price: quote.price,
            quantity: quote.quantity,
            receipt,
        });
        Ok(true)
    }

    fn finish(&mut self, order: Order) {
        self.events.push(OrderEvent::Finished {
            id: order.id,
            status: order.status,
            remaining: order.remaining,
        });
    }
}
