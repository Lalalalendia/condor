use crate::{Error, Result};
use condor_ledger::{FillReceipt, Snapshot};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LiquidationMode {
    Monitor,
    Automatic,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RiskPolicy {
    maintenance_bps: u16,
    mode: LiquidationMode,
}

impl RiskPolicy {
    pub fn new(maintenance_bps: u16, mode: LiquidationMode) -> Result<Self> {
        if !(1..=10_000).contains(&maintenance_bps) {
            return Err(Error::InvalidInput);
        }
        Ok(Self {
            maintenance_bps,
            mode,
        })
    }

    pub fn maintenance_bps(self) -> u16 {
        self.maintenance_bps
    }

    pub fn mode(self) -> LiquidationMode {
        self.mode
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RiskStatus {
    Healthy,
    Deficit,
    MaintenanceBreach,
    Insolvent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RiskReport {
    pub equity: i64,
    pub collateral: i64,
    pub maintenance: i64,
    pub free: i64,
    pub positions: usize,
    pub status: RiskStatus,
}

impl RiskReport {
    pub(crate) fn assess(snapshot: Snapshot, policy: RiskPolicy) -> Result<Self> {
        let scaled = i128::from(snapshot.collateral) * i128::from(policy.maintenance_bps);
        let maintenance = i64::try_from((scaled + 9_999) / 10_000)
            .map_err(|_| Error::Overflow)?;
        let status = if snapshot.equity < 0 {
            RiskStatus::Insolvent
        } else if snapshot.equity < maintenance {
            RiskStatus::MaintenanceBreach
        } else if snapshot.free < 0 {
            RiskStatus::Deficit
        } else {
            RiskStatus::Healthy
        };
        Ok(Self {
            equity: snapshot.equity,
            collateral: snapshot.collateral,
            maintenance,
            free: snapshot.free,
            positions: snapshot.positions,
            status,
        })
    }

    pub(crate) fn needs_liquidation(self) -> bool {
        self.positions > 0 && self.equity < self.maintenance
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RiskEvent {
    Assessment(RiskReport),
    LiquidationStarted(RiskReport),
    LiquidationFill {
        instrument: u32,
        price: i64,
        quantity: u32,
        receipt: FillReceipt,
    },
    LiquidationFinished(RiskReport),
}
