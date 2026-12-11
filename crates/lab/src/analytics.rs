use condor_engine::{Error, Event, Order, OrderKind, Replay, ReplayError};
use condor_ledger::{Fill, FillReceipt, Side, Snapshot};
use std::collections::BTreeMap;

/// Monetary fields are integer minor units. Drawdown is an absolute peak-to-trough loss.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stats {
    pub initial_equity: i64,
    pub ending_equity: i64,
    pub ending_cash: i64,
    pub pnl: i128,
    pub unrealized: i64,
    pub realized_fills: i128,
    pub variation_margin: i128,
    pub delivery_cash: i128,
    pub fees: i128,
    pub fills: usize,
    pub contracts: u128,
    pub max_drawdown: i128,
}

/// A sampled equity, with timestamp from the replay frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EquityPoint {
    pub timestamp: u64,
    pub equity: i64,
}

/// The earliest peak and subsequent trough of the largest sampled decline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Drawdown {
    pub peak: EquityPoint,
    pub trough: EquityPoint,
}

impl Drawdown {
    pub fn amount(self) -> i128 {
        i128::from(self.peak.equity) - i128::from(self.trough.equity)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TradeRow {
    pub event: u64,
    pub timestamp: u64,
    pub fill: Fill,
    pub receipt: FillReceipt,
}

/// A replay with equity samples after each accepted command and frame.
#[derive(Clone)]
pub struct Session {
    replay: Replay,
    start_time: u64,
    initial_equity: i64,
    peak: EquityPoint,
    worst_drawdown: Option<Drawdown>,
}

impl Session {
    pub fn new(replay: Replay) -> Result<Self, ReplayError> {
        if replay.terminal().simulator().step() != 0
            || !replay.terminal().simulator().journal().is_empty()
            || !replay.terminal().events().is_empty()
        {
            return Err(Error::AlreadyStarted.into());
        }
        let equity = replay.terminal().simulator().snapshot()?.equity;
        let start_time = replay.frame().timestamp;
        Ok(Self {
            replay,
            start_time,
            initial_equity: equity,
            peak: EquityPoint {
                timestamp: start_time,
                equity,
            },
            worst_drawdown: None,
        })
    }

    pub fn replay(&self) -> &Replay {
        &self.replay
    }

    pub fn advance(&mut self) -> Result<bool, ReplayError> {
        self.advance_with_margins(&BTreeMap::new())
    }

    pub fn advance_with_margins(
        &mut self,
        margins: &BTreeMap<u32, i64>,
    ) -> Result<bool, ReplayError> {
        let advanced = self.replay.advance_with_margins(margins)?;
        if advanced {
            self.sample()?;
        }
        Ok(advanced)
    }

    pub fn submit(
        &mut self,
        instrument: u32,
        side: Side,
        kind: OrderKind,
        quantity: u32,
    ) -> Result<Order, ReplayError> {
        let order = self.replay.submit(instrument, side, kind, quantity)?;
        self.sample()?;
        Ok(order)
    }

    pub fn cancel(&mut self, order: u64) -> Result<Order, ReplayError> {
        self.replay.cancel(order)
    }

    pub fn clear(&mut self) -> Result<i64, ReplayError> {
        let amount = self.replay.clear()?;
        self.sample()?;
        Ok(amount)
    }

    pub fn worst_drawdown(&self) -> Option<Drawdown> {
        self.worst_drawdown
    }

    pub fn stats(&self) -> Result<Stats, ReplayError> {
        let snapshot = self.snapshot()?;
        let mut stats = Stats {
            initial_equity: self.initial_equity,
            ending_equity: snapshot.equity,
            ending_cash: snapshot.cash,
            pnl: i128::from(snapshot.equity) - i128::from(self.initial_equity),
            unrealized: snapshot.unrealized,
            realized_fills: 0,
            variation_margin: 0,
            delivery_cash: 0,
            fees: 0,
            fills: 0,
            contracts: 0,
            max_drawdown: self.worst_drawdown.map_or(0, Drawdown::amount),
        };
        for record in self.replay.terminal().simulator().journal() {
            match record.event {
                Event::Trade { fill, receipt } => {
                    stats.realized_fills += i128::from(receipt.realized);
                    stats.fees += i128::from(receipt.fee);
                    stats.fills += 1;
                    stats.contracts += u128::from(fill.quantity);
                }
                Event::Clearing { amount }
                | Event::Expiration {
                    final_vm: amount, ..
                } => {
                    stats.variation_margin += i128::from(amount);
                }
                Event::Delivery { cash_delta, .. } => stats.delivery_cash += i128::from(cash_delta),
                _ => {}
            }
        }
        Ok(stats)
    }

    pub fn trades(&self) -> impl Iterator<Item = TradeRow> + '_ {
        let mut timestamp = self.start_time;
        self.replay
            .terminal()
            .simulator()
            .journal()
            .iter()
            .filter_map(move |record| match record.event {
                Event::HistoricalTick {
                    timestamp: current, ..
                } => {
                    timestamp = current;
                    None
                }
                Event::Trade { fill, receipt } => Some(TradeRow {
                    event: record.sequence,
                    timestamp,
                    fill,
                    receipt,
                }),
                _ => None,
            })
    }

    fn snapshot(&self) -> Result<Snapshot, ReplayError> {
        Ok(self.replay.terminal().simulator().snapshot()?)
    }

    fn sample(&mut self) -> Result<(), ReplayError> {
        let point = EquityPoint {
            timestamp: self.replay.frame().timestamp,
            equity: self.snapshot()?.equity,
        };
        if point.equity > self.peak.equity {
            self.peak = point;
        }
        let drawdown = Drawdown {
            peak: self.peak,
            trough: point,
        };
        if drawdown.amount() > self.worst_drawdown.map_or(0, Drawdown::amount) {
            self.worst_drawdown = Some(drawdown);
        }
        Ok(())
    }
}
