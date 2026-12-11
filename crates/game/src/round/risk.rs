use super::{Round, RoundError};
use condor_engine::{RiskEvent, RiskStatus};
use serde::Serialize;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Trigger {
    equity: i64,
    maintenance: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct RiskView {
    margin_per_contract: i64,
    free: i64,
    maintenance: i64,
    status: &'static str,
    forced_contracts: u64,
    last_trigger: Option<Trigger>,
}

impl Round {
    pub(super) fn risk_view(&self) -> Result<Option<RiskView>, RoundError> {
        let terminal = self.session.replay().terminal();
        let Some(report) = terminal.risk_report()? else {
            return Ok(None);
        };
        let forced_contracts = terminal
            .risk_events()
            .iter()
            .filter_map(|event| match event {
                RiskEvent::LiquidationFill { quantity, .. } => Some(u64::from(*quantity)),
                _ => None,
            })
            .sum();
        let last_trigger = terminal
            .risk_events()
            .iter()
            .rev()
            .find_map(|event| match event {
                RiskEvent::LiquidationStarted(trigger) => Some(Trigger {
                    equity: trigger.equity,
                    maintenance: trigger.maintenance,
                }),
                _ => None,
            });
        let status = match report.status {
            RiskStatus::Healthy => "healthy",
            RiskStatus::Deficit => "deficit",
            RiskStatus::MaintenanceBreach => "maintenanceBreach",
            RiskStatus::Insolvent => "insolvent",
        };
        Ok(Some(RiskView {
            margin_per_contract: self.mission.margin_at(self.turn()),
            free: report.free,
            maintenance: report.maintenance,
            status,
            forced_contracts,
            last_trigger,
        }))
    }
}
