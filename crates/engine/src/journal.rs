use condor_ledger::{Fill, FillReceipt};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Trade {
        fill: Fill,
        receipt: FillReceipt,
    },
    Tick {
        step: u64,
        shocks: BTreeMap<u32, i64>,
        marks: BTreeMap<u32, i64>,
    },
    MarginChanged {
        instrument: u32,
        previous: i64,
        current: i64,
        collateral: i64,
    },
    Clearing {
        amount: i64,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    pub sequence: u64,
    pub event: Event,
}
