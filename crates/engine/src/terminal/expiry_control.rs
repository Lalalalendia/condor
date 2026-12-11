use super::Terminal;
use crate::{Delivery, DeliveryStatus, Error, ExpiryReceipt, ExpirySpec, OrderStatus};
use crate::{Result, SettlementKind};

impl Terminal {
    pub fn configure_expiry(&mut self, id: u32, expiry: ExpirySpec) -> Result<()> {
        self.check_configuration()?;
        let spec = self.sim.spec(id)?;
        if expiry.step == 0 {
            return Err(Error::InvalidInput);
        }
        match expiry.kind {
            SettlementKind::Physical {
                units_per_contract, ..
            } if units_per_contract == 0 || spec.scenario.floor < 0 => {
                return Err(Error::InvalidInput);
            }
            _ => {}
        }
        self.expiries.insert(id, expiry);
        Ok(())
    }

    /// Allocate scenario-owned inventory before trading. Not derivative collateral.
    pub fn seed_inventory(&mut self, asset: u32, units: i64) -> Result<()> {
        self.check_configuration()?;
        if units < 0 {
            return Err(Error::InvalidInput);
        }
        self.inventory.insert(asset, units);
        Ok(())
    }

    fn check_configuration(&self) -> Result<()> {
        if self.next_id != 0 || !self.sim.journal().is_empty() {
            return Err(Error::AlreadyStarted);
        }
        Ok(())
    }

    pub fn inventory(&self, asset: u32) -> i64 {
        self.inventory.get(&asset).copied().unwrap_or(0)
    }

    pub fn settlement(&self, id: u32) -> Option<ExpiryReceipt> {
        self.settlements.get(&id).copied()
    }

    pub fn has_pending_delivery(&self) -> bool {
        self.settlements.values().any(|receipt| {
            receipt
                .delivery
                .is_some_and(|delivery| delivery.status != DeliveryStatus::Completed)
        })
    }

    pub(super) fn settle_due(&mut self) -> Result<()> {
        let step = self.sim.step();
        let due: Vec<u32> = self
            .expiries
            .iter()
            .filter(|(id, expiry)| expiry.step <= step && !self.settlements.contains_key(*id))
            .map(|(&id, _)| id)
            .collect();
        for id in due {
            self.settle_one(id)?;
        }
        Ok(())
    }

    fn settle_one(&mut self, id: u32) -> Result<()> {
        let expiry = *self.expiries.get(&id).ok_or(Error::UnknownInstrument)?;
        let spec = self.sim.spec(id)?;
        let price = self.sim.price(id)?;
        let net = self.sim.net_quantity(id)?;
        let delivery = match expiry.kind {
            SettlementKind::Physical {
                asset,
                units_per_contract,
            } if net != 0 => Some(Delivery::new(
                asset,
                units_per_contract,
                net,
                price,
                spec.contract.tick_value(),
            )?),
            _ => None,
        };
        self.cancel_selected(Some(id))?;
        let final_vm = self.sim.expire(id)?;
        self.configs.remove(&id);
        self.books.remove(&id);
        self.settlements.insert(
            id,
            ExpiryReceipt {
                instrument: id,
                step: self.sim.step(),
                price,
                net,
                final_vm,
                delivery,
            },
        );
        Ok(())
    }

    fn cancel_selected(&mut self, instrument: Option<u32>) -> Result<()> {
        let ids: Vec<u64> = self
            .orders
            .values()
            .filter(|order| {
                order.status == OrderStatus::Working
                    && instrument.is_none_or(|id| order.instrument == id)
            })
            .map(|order| order.id)
            .collect();
        for id in ids {
            self.cancel(id)?;
        }
        Ok(())
    }

    pub(super) fn try_deliveries(&mut self) -> Result<()> {
        let pending: Vec<(u32, Delivery)> = self
            .settlements
            .iter()
            .filter_map(|(&id, receipt)| {
                let delivery = receipt.delivery?;
                (delivery.status != DeliveryStatus::Completed).then_some((id, delivery))
            })
            .collect();
        for (id, mut delivery) in pending {
            delivery.status = self.try_delivery(id, delivery)?;
            let receipt = self
                .settlements
                .get_mut(&id)
                .ok_or(Error::UnknownInstrument)?;
            receipt.delivery = Some(delivery);
        }
        if self.has_pending_delivery() {
            self.cancel_selected(None)?;
        }
        Ok(())
    }

    fn try_delivery(&mut self, id: u32, delivery: Delivery) -> Result<DeliveryStatus> {
        let units = self
            .inventory(delivery.asset)
            .checked_add(delivery.units_delta)
            .ok_or(Error::Overflow)?;
        if units < 0 {
            return Ok(DeliveryStatus::PendingAsset);
        }
        match self.sim.deliver(id, delivery) {
            Ok(()) => {
                self.inventory.insert(delivery.asset, units);
                Ok(DeliveryStatus::Completed)
            }
            Err(Error::Ledger(condor_ledger::Error::InsufficientCollateral)) => {
                Ok(DeliveryStatus::PendingCash)
            }
            Err(error) => Err(error),
        }
    }
}
