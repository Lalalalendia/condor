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
    HistoricalTick {
        step: u64,
        timestamp: u64,
        prices: BTreeMap<u32, i64>,
    },
    MarginChanged {
        instrument: u32,
        previous: i64,
        current: i64,
        collateral: i64,
    },
    Expiration {
        instrument: u32,
        step: u64,
        price: i64,
        net: i64,
        final_vm: i64,
    },
    Delivery {
        instrument: u32,
        asset: u32,
        units_delta: i64,
        cash_delta: i64,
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
