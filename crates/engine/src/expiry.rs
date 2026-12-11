use crate::{Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettlementKind {
    Cash,
    Physical { asset: u32, units_per_contract: u32 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExpirySpec {
    pub step: u64,
    pub kind: SettlementKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeliveryStatus {
    PendingCash,
    PendingAsset,
    Completed,
}

/// Signed movements from the user's perspective, in whole units and minor money units.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Delivery {
    pub asset: u32,
    pub units_delta: i64,
    pub cash_delta: i64,
    pub status: DeliveryStatus,
}

impl Delivery {
    pub(crate) fn new(
        asset: u32,
        units_per_contract: u32,
        net: i64,
        price: i64,
        tick_value: i64,
    ) -> Result<Self> {
        let units_delta = net
            .checked_mul(i64::from(units_per_contract))
            .ok_or(Error::Overflow)?;
        let cash = i128::from(price)
            .checked_mul(i128::from(tick_value))
            .and_then(|value| value.checked_mul(-i128::from(net)))
            .ok_or(Error::Overflow)?;
        let cash_delta = i64::try_from(cash).map_err(|_| Error::Overflow)?;
        let status = if net > 0 {
            DeliveryStatus::PendingCash
        } else {
            DeliveryStatus::PendingAsset
        };
        Ok(Self {
            asset,
            units_delta,
            cash_delta,
            status,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExpiryReceipt {
    pub instrument: u32,
    pub step: u64,
    pub price: i64,
    pub net: i64,
    pub final_vm: i64,
    pub delivery: Option<Delivery>,
}
