use condor_ledger::{FillReceipt, Side};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrderKind {
    Market,
    Limit { price: i64 },
    StopMarket { trigger: i64 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrderStatus {
    Working,
    Filled,
    Cancelled,
    Rejected,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Order {
    pub id: u64,
    pub instrument: u32,
    pub side: Side,
    pub kind: OrderKind,
    pub quantity: u32,
    pub remaining: u32,
    pub status: OrderStatus,
}

impl Order {
    pub(crate) fn eligible(self, mark: i64) -> bool {
        match (self.kind, self.side) {
            (OrderKind::StopMarket { trigger }, Side::Long) => mark >= trigger,
            (OrderKind::StopMarket { trigger }, Side::Short) => mark <= trigger,
            _ => true,
        }
    }

    pub(crate) fn limit(self) -> Option<i64> {
        match self.kind {
            OrderKind::Limit { price } => Some(price),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrderEvent {
    Submitted(Order),
    Triggered(u64),
    Execution {
        id: u64,
        price: i64,
        quantity: u32,
        receipt: FillReceipt,
    },
    Finished {
        id: u64,
        status: OrderStatus,
        remaining: u32,
    },
}
