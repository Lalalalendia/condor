//! Deterministic synthetic prices in integer ticks, not real market data.
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    InvalidInput,
    DuplicateInstrument,
    UnknownInstrument,
    AlreadyStarted,
    EmptyMarket,
    Overflow,
}

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Scenario {
    pub initial: i64,
    pub drift: i64,
    pub volatility: u32,
    pub floor: i64,
    pub ceiling: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Instrument {
    scenario: Scenario,
    price: i64,
    rng: u64,
}

impl Instrument {
    fn advance(&mut self, shock: i64) -> Result<()> {
        let random = next_random(&mut self.rng);
        let width = 2 * u64::from(self.scenario.volatility) + 1;
        let noise = i128::from(random % width) - i128::from(self.scenario.volatility);
        let price = i128::from(self.price)
            + i128::from(self.scenario.drift)
            + noise
            + i128::from(shock);
        let bounded = price.clamp(
            i128::from(self.scenario.floor),
            i128::from(self.scenario.ceiling),
        );
        self.price = i64::try_from(bounded).map_err(|_| Error::Overflow)?;
        Ok(())
    }
}

/// Each instrument has its own seeded stream. A step is one virtual tick.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Market {
    seed: u64,
    step: u64,
    instruments: BTreeMap<u32, Instrument>,
}

impl Market {
    pub fn new(seed: u64) -> Self {
        Self {
            seed,
            step: 0,
            instruments: BTreeMap::new(),
        }
    }

    pub fn add(&mut self, id: u32, scenario: Scenario) -> Result<()> {
        if self.step != 0 {
            return Err(Error::AlreadyStarted);
        }
        if scenario.floor > scenario.initial || scenario.initial > scenario.ceiling {
            return Err(Error::InvalidInput);
        }
        if self.instruments.contains_key(&id) {
            return Err(Error::DuplicateInstrument);
        }
        let rng = self.seed ^ u64::from(id).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        self.instruments.insert(
            id,
            Instrument {
                scenario,
                price: scenario.initial,
                rng,
            },
        );
        Ok(())
    }

    pub fn step(&self) -> u64 {
        self.step
    }

    pub fn price(&self, id: u32) -> Result<i64> {
        self.instruments
            .get(&id)
            .map(|instrument| instrument.price)
            .ok_or(Error::UnknownInstrument)
    }

    /// Advance all instruments together; shocks apply only to this step.
    pub fn advance(&mut self, shocks: &BTreeMap<u32, i64>) -> Result<()> {
        if self.instruments.is_empty() {
            return Err(Error::EmptyMarket);
        }
        if shocks.keys().any(|id| !self.instruments.contains_key(id)) {
            return Err(Error::UnknownInstrument);
        }
        let step = self.step.checked_add(1).ok_or(Error::Overflow)?;
        let mut next = self.instruments.clone();
        for (id, instrument) in &mut next {
            instrument.advance(shocks.get(id).copied().unwrap_or(0))?;
        }
        self.instruments = next;
        self.step = step;
        Ok(())
    }
}

// SplitMix64: wrapping is deliberate here, never used for money.
fn next_random(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}
