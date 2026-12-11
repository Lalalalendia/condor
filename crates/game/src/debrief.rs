use crate::round::RoundError;
use crate::scenario::Mission;
use condor_lab::{Drawdown, Session, Stats};
use condor_ledger::{Fill, Side};
use serde::Serialize;

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Debrief {
    profit_reached: bool,
    drawdown_within_limit: bool,
    pnl_before_costs: i128,
    spread_cost: i128,
    fees: i128,
    worst_drawdown: Option<DrawdownView>,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
struct DrawdownView {
    peak_step: u64,
    peak_equity: i64,
    trough_step: u64,
    trough_equity: i64,
}

impl From<Drawdown> for DrawdownView {
    fn from(drawdown: Drawdown) -> Self {
        Self {
            peak_step: drawdown.peak.timestamp,
            peak_equity: drawdown.peak.equity,
            trough_step: drawdown.trough.timestamp,
            trough_equity: drawdown.trough.equity,
        }
    }
}

impl Debrief {
    pub fn build(session: &Session, stats: Stats, mission: &Mission) -> Result<Self, RoundError> {
        let spread_cost = session.trades().try_fold(0_i128, |cost, trade| {
            cost.checked_add(execution_cost(trade.fill)?)
                .ok_or(RoundError::Engine)
        })?;
        let pnl_before_costs = stats
            .pnl
            .checked_add(stats.fees)
            .and_then(|pnl| pnl.checked_add(spread_cost))
            .ok_or(RoundError::Engine)?;
        Ok(Self {
            profit_reached: stats.pnl >= i128::from(mission.target),
            drawdown_within_limit: stats.max_drawdown <= i128::from(mission.drawdown),
            pnl_before_costs,
            spread_cost,
            fees: stats.fees,
            worst_drawdown: session.worst_drawdown().map(Into::into),
        })
    }

    pub fn costs(&self) -> Result<i128, RoundError> {
        self.spread_cost
            .checked_add(self.fees)
            .ok_or(RoundError::Engine)
    }

    pub fn won(&self) -> bool {
        self.profit_reached && self.drawdown_within_limit
    }
}

fn execution_cost(fill: Fill) -> Result<i128, RoundError> {
    let move_from_mark = i128::from(fill.price) - i128::from(fill.mark);
    let ticks = match fill.side {
        Side::Long => move_from_mark,
        Side::Short => -move_from_mark,
    };
    ticks
        .checked_mul(i128::from(fill.contract.tick_value()))
        .and_then(|amount| amount.checked_mul(i128::from(fill.quantity)))
        .ok_or(RoundError::Engine)
}

#[cfg(test)]
mod tests {
    use super::*;
    use condor_ledger::Contract;

    fn fill(side: Side, price: i64, mark: i64) -> Fill {
        Fill {
            instrument: 1,
            contract: Contract::new(100).unwrap(),
            side,
            quantity: 3,
            price,
            mark,
            fee: 0,
            collateral: 0,
        }
    }

    #[test]
    fn execution_cost_uses_the_side_mark_quantity_and_tick_value() {
        assert_eq!(execution_cost(fill(Side::Long, 101, 100)), Ok(300));
        assert_eq!(execution_cost(fill(Side::Short, 99, 100)), Ok(300));
        assert_eq!(execution_cost(fill(Side::Short, 101, 100)), Ok(-300));
    }

    #[test]
    fn execution_cost_checks_overflow_for_large_fills() {
        let mut fill = fill(Side::Long, i64::MAX, i64::MIN);
        fill.quantity = u32::MAX;
        fill.contract = Contract::new(i64::MAX).unwrap();
        assert_eq!(execution_cost(fill), Err(RoundError::Engine));
    }
}
