use super::{Round, RoundError};
use crate::debrief::Debrief;
use condor_lab::Stats;
use serde::Serialize;

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
struct Metrics {
    pnl: i128,
    max_drawdown: i128,
    costs: i128,
}

impl Metrics {
    fn new(stats: Stats, debrief: &Debrief) -> Result<Self, RoundError> {
        Ok(Self {
            pnl: stats.pnl,
            max_drawdown: stats.max_drawdown,
            costs: debrief.costs()?,
        })
    }
}

#[derive(Clone, Serialize)]
pub(super) struct PreviousAttempt {
    metrics: Metrics,
    equity: Vec<i64>,
}

#[derive(Serialize)]
pub(super) struct Comparison<'a> {
    previous: &'a PreviousAttempt,
    current: Metrics,
}

impl Round {
    pub fn repeat(&self, id: u32) -> Result<Self, RoundError> {
        if !self.finished() {
            return Err(RoundError::ReplayUnavailable);
        }
        let stats = self.session.stats()?;
        let debrief = Debrief::build(&self.session, stats, self.mission)?;
        let mut next = Self::new(id, self.mission, self.seed)?;
        next.previous_attempt = Some(PreviousAttempt {
            metrics: Metrics::new(stats, &debrief)?,
            equity: self.samples.iter().map(|sample| sample.equity).collect(),
        });
        Ok(next)
    }

    pub(super) fn comparison(
        &self,
        stats: Stats,
        debrief: Option<&Debrief>,
    ) -> Result<Option<Comparison<'_>>, RoundError> {
        self.previous_attempt
            .as_ref()
            .zip(debrief)
            .map(|(previous, debrief)| {
                Ok(Comparison {
                    previous,
                    current: Metrics::new(stats, debrief)?,
                })
            })
            .transpose()
    }
}
