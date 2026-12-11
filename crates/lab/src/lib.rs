//! Offline trading and training with virtual funds.
mod analytics;
mod contest;
mod lessons;
mod replay_ui;
mod strategy_ui;

pub use analytics::{Drawdown, EquityPoint, Session, Stats, TradeRow};
pub use contest::{ContestError, Entrant, ScheduledOrder, Standing, contest, entrants_from_csv};
pub use lessons::learn;
pub use replay_ui::replay;
pub use strategy_ui::strategy;

use condor_engine::{
    BookConfig, Error, History, InstrumentSpec, Replay, ReplayError, RiskPolicy, Terminal,
};
use condor_ledger::Contract;
use condor_market::Scenario;

pub const DEMO_HISTORY: &str =
    "timestamp,instrument,price_ticks\n0,1,100\n1,1,95\n2,1,108\n3,1,93\n4,1,112\n";

/// Educational virtual money and liquidity settings shared by every session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SessionConfig {
    pub cash: i64,
    pub tick_value: i64,
    pub margin_per_contract: i64,
    pub fee_per_contract: i64,
    pub book: BookConfig,
}

impl Default for SessionConfig {
    fn default() -> Self {
        Self {
            cash: 100_000,
            tick_value: 100,
            margin_per_contract: 1_000,
            fee_per_contract: 10,
            book: BookConfig {
                half_spread: 1,
                spacing: 1,
                levels: 3,
                depth: 20,
            },
        }
    }
}

impl SessionConfig {
    pub fn build(self, history: History) -> Result<Replay, ReplayError> {
        self.build_with_risk(history, None)
    }

    pub fn build_with_risk(
        self,
        history: History,
        policy: Option<RiskPolicy>,
    ) -> Result<Replay, ReplayError> {
        let contract = Contract::new(self.tick_value).map_err(Error::from)?;
        let mut terminal = Terminal::new(0, self.cash)?;
        for (&instrument, &initial) in &history.frames()[0].prices {
            let spec = InstrumentSpec {
                contract,
                margin_per_contract: self.margin_per_contract,
                fee_per_contract: self.fee_per_contract,
                scenario: Scenario {
                    initial,
                    drift: 0,
                    volatility: 0,
                    floor: i64::MIN,
                    ceiling: i64::MAX,
                },
            };
            terminal.register(instrument, spec, self.book)?;
        }
        if let Some(policy) = policy {
            terminal.configure_risk(policy)?;
        }
        Replay::new(history, terminal)
    }
}
