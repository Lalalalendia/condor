use super::{Action, Round, RoundError, Turn};
use crate::debrief::Debrief;
use condor_lab::Stats;
use serde::Serialize;

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
enum Strategy {
    Player,
    NoTrade,
    BuyHold,
    SellHold,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Benchmark {
    strategy: Strategy,
    pnl: i128,
    max_drawdown: i128,
    costs: i128,
    won: bool,
}

impl Benchmark {
    fn new(strategy: Strategy, stats: Stats, debrief: &Debrief) -> Result<Self, RoundError> {
        Ok(Self {
            strategy,
            pnl: stats.pnl,
            max_drawdown: stats.max_drawdown,
            costs: debrief.costs()?,
            won: debrief.won(),
        })
    }
}

impl Round {
    /// Fixed reference policies, simulated independently on the same market.
    /// No final market information is exposed before the player's round ends.
    pub(super) fn benchmarks(
        &self,
        stats: Stats,
        debrief: Option<&Debrief>,
    ) -> Result<Option<[Benchmark; 4]>, RoundError> {
        let Some(debrief) = debrief else {
            return Ok(None);
        };
        Ok(Some([
            Benchmark::new(Strategy::Player, stats, debrief)?,
            self.baseline(Strategy::NoTrade, Action::Wait)?,
            self.baseline(Strategy::BuyHold, Action::Buy)?,
            self.baseline(Strategy::SellHold, Action::Sell)?,
        ]))
    }

    fn baseline(&self, strategy: Strategy, opening: Action) -> Result<Benchmark, RoundError> {
        let mut baseline = Self::new(self.id, self.mission, self.seed)?;
        for turn in 0..self.mission.info().turns {
            baseline.play(Turn {
                turn,
                action: if turn == 0 { opening } else { Action::Wait },
                quantity: Some(1),
            })?;
        }
        let stats = baseline.session.stats()?;
        let debrief = Debrief::build(&baseline.session, stats, self.mission)?;
        Benchmark::new(strategy, stats, &debrief)
    }
}
