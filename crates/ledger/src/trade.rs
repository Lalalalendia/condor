use crate::{Contract, Side};

/// An executed trade, with separate execution and valuation prices.
/// Fee and total post-trade collateral are in minor currency units.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fill {
    pub instrument: u32,
    pub contract: Contract,
    pub side: Side,
    pub quantity: u32,
    pub price: i64,
    pub mark: i64,
    pub fee: i64,
    pub collateral: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FillReceipt {
    /// PnL since the latest clearing basis, realized by this fill only.
    pub realized: i64,
    pub fee: i64,
    pub remaining: i64,
}

pub(crate) fn signed(side: Side, quantity: u32) -> i64 {
    match side {
        Side::Long => i64::from(quantity),
        Side::Short => -i64::from(quantity),
    }
}
