use crate::{Error, Result};
use condor_ledger::Side;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BookConfig {
    pub half_spread: i64,
    pub spacing: i64,
    pub levels: u32,
    pub depth: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Level {
    pub price: i64,
    pub quantity: u32,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Quote {
    pub(crate) index: usize,
    pub(crate) price: i64,
    pub(crate) quantity: u32,
}

/// Synthetic external liquidity, replenished only by a market step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Book {
    bids: Vec<Level>,
    asks: Vec<Level>,
}

impl Book {
    pub fn new(mark: i64, config: BookConfig) -> Result<Self> {
        if config.half_spread <= 0
            || config.spacing <= 0
            || !(1..=32).contains(&config.levels)
            || config.depth == 0
        {
            return Err(Error::InvalidInput);
        }
        let mut book = Self {
            bids: Vec::new(),
            asks: Vec::new(),
        };
        for index in 0..config.levels {
            let distance = i128::from(config.half_spread)
                + i128::from(config.spacing) * i128::from(index);
            let bid = i64::try_from(i128::from(mark) - distance).map_err(|_| Error::Overflow)?;
            let ask = i64::try_from(i128::from(mark) + distance).map_err(|_| Error::Overflow)?;
            book.bids.push(Level {
                price: bid,
                quantity: config.depth,
            });
            book.asks.push(Level {
                price: ask,
                quantity: config.depth,
            });
        }
        Ok(book)
    }

    pub fn bids(&self) -> &[Level] {
        &self.bids
    }

    pub fn asks(&self) -> &[Level] {
        &self.asks
    }

    pub(crate) fn quote(&self, side: Side, limit: Option<i64>, wanted: u32) -> Option<Quote> {
        let levels = match side {
            Side::Long => &self.asks,
            Side::Short => &self.bids,
        };
        levels.iter().enumerate().find_map(|(index, level)| {
            let eligible = limit.is_none_or(|price| match side {
                Side::Long => level.price <= price,
                Side::Short => level.price >= price,
            });
            (eligible && level.quantity > 0).then_some(Quote {
                index,
                price: level.price,
                quantity: wanted.min(level.quantity),
            })
        })
    }

    pub(crate) fn consume(&mut self, side: Side, quote: Quote) {
        let levels = match side {
            Side::Long => &mut self.asks,
            Side::Short => &mut self.bids,
        };
        levels[quote.index].quantity -= quote.quantity;
    }
}
