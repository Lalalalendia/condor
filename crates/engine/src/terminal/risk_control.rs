use super::Terminal;
use crate::{Error, LiquidationMode, OrderStatus, Result, RiskEvent, RiskPolicy, RiskReport};
use condor_ledger::Side;

impl Terminal {
    /// Risk rules are scenario configuration, frozen once the session starts.
    pub fn configure_risk(&mut self, policy: RiskPolicy) -> Result<()> {
        if self.next_id != 0 || !self.sim.journal().is_empty() {
            return Err(Error::AlreadyStarted);
        }
        self.risk_policy = Some(policy);
        Ok(())
    }

    pub fn risk_report(&self) -> Result<Option<RiskReport>> {
        self.risk_policy
            .map(|policy| RiskReport::assess(self.sim.snapshot()?, policy))
            .transpose()
    }

    pub fn risk_events(&self) -> &[RiskEvent] {
        &self.risk_events
    }

    pub fn is_liquidating(&self) -> bool {
        self.liquidating
    }

    pub fn set_margin(&mut self, id: u32, amount: i64) -> Result<()> {
        let mut next = self.clone();
        next.sim.set_margin(id, amount)?;
        next.reconcile_risk()?;
        *self = next;
        Ok(())
    }

    pub(super) fn reconcile_risk(&mut self) -> Result<()> {
        let Some(policy) = self.risk_policy else {
            return Ok(());
        };
        let report = RiskReport::assess(self.sim.snapshot()?, policy)?;
        self.risk_events.push(RiskEvent::Assessment(report));
        if policy.mode() == LiquidationMode::Monitor {
            return Ok(());
        }
        if !self.liquidating && report.needs_liquidation() {
            self.liquidating = true;
            self.risk_events
                .push(RiskEvent::LiquidationStarted(report));
            self.cancel_working()?;
        }
        if self.liquidating {
            self.liquidate()?;
            self.assess_after_liquidation(policy)?;
        }
        Ok(())
    }

    fn cancel_working(&mut self) -> Result<()> {
        let ids: Vec<u64> = self
            .orders
            .values()
            .filter(|order| order.status == OrderStatus::Working)
            .map(|order| order.id)
            .collect();
        for id in ids {
            self.cancel(id)?;
        }
        Ok(())
    }

    fn liquidate(&mut self) -> Result<()> {
        for id in self.sim.held_instruments() {
            if self.sim.snapshot()?.free >= 0 {
                break;
            }
            self.liquidate_instrument(id)?;
        }
        Ok(())
    }

    fn liquidate_instrument(&mut self, id: u32) -> Result<()> {
        while self.sim.snapshot()?.free < 0 {
            let net = self.sim.net_quantity(id)?;
            if net == 0 {
                break;
            }
            let side = if net > 0 { Side::Short } else { Side::Long };
            let quantity = u32::try_from(net.unsigned_abs()).map_err(|_| Error::Overflow)?;
            let Some(quote) = self.book(id)?.quote(side, None, quantity) else {
                break;
            };
            let receipt = self
                .sim
                .execute_at(id, side, quote.quantity, quote.price)?;
            self.books
                .get_mut(&id)
                .ok_or(Error::UnknownInstrument)?
                .consume(side, quote);
            self.risk_events.push(RiskEvent::LiquidationFill {
                instrument: id,
                price: quote.price,
                quantity: quote.quantity,
                receipt,
            });
        }
        Ok(())
    }

    fn assess_after_liquidation(&mut self, policy: RiskPolicy) -> Result<()> {
        let report = RiskReport::assess(self.sim.snapshot()?, policy)?;
        self.risk_events.push(RiskEvent::Assessment(report));
        if report.positions == 0 || report.free >= 0 {
            self.liquidating = false;
            self.risk_events
                .push(RiskEvent::LiquidationFinished(report));
        }
        Ok(())
    }
}
