use crate::{Error, Order, OrderKind, Terminal};
use condor_ledger::Side;
use std::collections::{BTreeMap, btree_map::Entry};
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub timestamp: u64,
    pub prices: BTreeMap<u32, i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct History {
    frames: Arc<[Frame]>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplayError {
    InvalidHeader,
    InvalidRow(usize),
    InvalidTimeline,
    Engine(Error),
}

impl From<Error> for ReplayError {
    fn from(error: Error) -> Self {
        Self::Engine(error)
    }
}

impl History {
    pub fn new(frames: Vec<Frame>) -> Result<Self, ReplayError> {
        if frames.first().is_none_or(|frame| frame.prices.is_empty())
            || frames
                .windows(2)
                .any(|pair| pair[0].timestamp >= pair[1].timestamp)
        {
            return Err(ReplayError::InvalidTimeline);
        }
        Ok(Self {
            frames: frames.into(),
        })
    }

    /// Fields are an integer timestamp, instrument ID, and signed tick price.
    /// Each timestamp forms one atomic frame. Later rows must follow time order.
    pub fn from_csv(csv: &str) -> Result<Self, ReplayError> {
        let mut lines = csv.lines();
        if lines.next().map(str::trim) != Some("timestamp,instrument,price_ticks") {
            return Err(ReplayError::InvalidHeader);
        }
        let mut frames: Vec<Frame> = Vec::new();
        for (index, line) in lines.enumerate() {
            let row = index + 2;
            let (timestamp, instrument, price) =
                parse_row(line).ok_or(ReplayError::InvalidRow(row))?;
            if frames
                .last()
                .is_none_or(|frame| frame.timestamp != timestamp)
            {
                frames.push(Frame {
                    timestamp,
                    prices: BTreeMap::new(),
                });
            }
            let frame = frames.last_mut().ok_or(ReplayError::InvalidRow(row))?;
            match frame.prices.entry(instrument) {
                Entry::Vacant(slot) => {
                    slot.insert(price);
                }
                Entry::Occupied(_) => return Err(ReplayError::InvalidRow(row)),
            }
        }
        Self::new(frames)
    }

    pub fn frames(&self) -> &[Frame] {
        &self.frames
    }
}

fn parse_row(line: &str) -> Option<(u64, u32, i64)> {
    let mut fields = line.split(',').map(str::trim);
    let timestamp = fields.next()?.parse().ok()?;
    let instrument = fields.next()?.parse().ok()?;
    let price = fields.next()?.parse().ok()?;
    fields
        .next()
        .is_none()
        .then_some((timestamp, instrument, price))
}

/// An owned terminal with an immutable sequence of external marks.
/// Only the current frame is exposed while making trading decisions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Replay {
    history: History,
    terminal: Terminal,
    cursor: usize,
}

impl Replay {
    pub fn new(history: History, terminal: Terminal) -> Result<Self, ReplayError> {
        if !terminal.events().is_empty() {
            return Err(Error::AlreadyStarted.into());
        }
        terminal
            .simulator()
            .check_initial_prices(&history.frames[0].prices)?;
        Ok(Self {
            history,
            terminal,
            cursor: 0,
        })
    }

    pub fn terminal(&self) -> &Terminal {
        &self.terminal
    }

    pub fn frame(&self) -> &Frame {
        &self.history.frames[self.cursor]
    }

    /// Return false at the end of the data. A failed frame leaves the cursor
    /// and the terminal at the previous frame.
    pub fn advance(&mut self) -> Result<bool, ReplayError> {
        self.advance_with_margins(&BTreeMap::new())
    }

    /// Apply scenario margin updates atomically with the next historical frame.
    pub fn advance_with_margins(
        &mut self,
        margins: &BTreeMap<u32, i64>,
    ) -> Result<bool, ReplayError> {
        let Some(frame) = self.history.frames.get(self.cursor + 1) else {
            return Ok(false);
        };
        self.terminal
            .advance_historical(frame.timestamp, &frame.prices, margins)?;
        self.cursor += 1;
        Ok(true)
    }

    pub fn submit(
        &mut self,
        instrument: u32,
        side: Side,
        kind: OrderKind,
        quantity: u32,
    ) -> Result<Order, ReplayError> {
        Ok(self.terminal.submit(instrument, side, kind, quantity)?)
    }

    pub fn cancel(&mut self, order: u64) -> Result<Order, ReplayError> {
        Ok(self.terminal.cancel(order)?)
    }

    pub fn clear(&mut self) -> Result<i64, ReplayError> {
        Ok(self.terminal.clear()?)
    }
}
