//! Deterministic synthetic prices in integer ticks, not real market data.
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    InvalidInput,
    DuplicateInstrument,
    UnknownInstrument,
    AlreadyStarted,
    EmptyMarket,
    FrozenInstrument,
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
    frozen: bool,
}

impl Instrument {
    fn advance(&mut self, shock: i64) -> Result<()> {
        let random = next_random(&mut self.rng);
        let width = 2 * u64::from(self.scenario.volatility) + 1;
        let noise = i128::from(random % width) - i128::from(self.scenario.volatility);
        let price =
            i128::from(self.price) + i128::from(self.scenario.drift) + noise + i128::from(shock);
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
                frozen: false,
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

    pub fn is_frozen(&self, id: u32) -> Result<bool> {
        self.instruments
            .get(&id)
            .map(|instrument| instrument.frozen)
            .ok_or(Error::UnknownInstrument)
    }

    pub fn freeze(&mut self, id: u32) -> Result<()> {
        let instrument = self
            .instruments
            .get_mut(&id)
            .ok_or(Error::UnknownInstrument)?;
        if instrument.frozen {
            return Err(Error::FrozenInstrument);
        }
        instrument.frozen = true;
        Ok(())
    }

    /// Require one in-range price for every active instrument.
    pub fn validate_marks(&self, marks: &BTreeMap<u32, i64>) -> Result<()> {
        if self.instruments.is_empty() {
            return Err(Error::EmptyMarket);
        }
        for (&id, &mark) in marks {
            let instrument = self.instruments.get(&id).ok_or(Error::UnknownInstrument)?;
            if instrument.frozen {
                return Err(Error::FrozenInstrument);
            }
            if !(instrument.scenario.floor..=instrument.scenario.ceiling).contains(&mark) {
                return Err(Error::InvalidInput);
            }
        }
        if marks.len()
            != self
                .instruments
                .values()
                .filter(|instrument| !instrument.frozen)
                .count()
        {
            return Err(Error::InvalidInput);
        }
        Ok(())
    }

    /// Set all active marks from a replay frame and advance exactly one virtual step.
    pub fn advance_to(&mut self, marks: &BTreeMap<u32, i64>) -> Result<()> {
        self.validate_marks(marks)?;
        let step = self.step.checked_add(1).ok_or(Error::Overflow)?;
        for (id, instrument) in &mut self.instruments {
            if let Some(&mark) = marks.get(id) {
                instrument.price = mark;
            }
        }
        self.step = step;
        Ok(())
    }

    /// Advance active instruments together; shocks apply only to this step.
    pub fn advance(&mut self, shocks: &BTreeMap<u32, i64>) -> Result<()> {
        if self.instruments.is_empty() {
            return Err(Error::EmptyMarket);
        }
        for &id in shocks.keys() {
            if self.is_frozen(id)? {
                return Err(Error::FrozenInstrument);
            }
        }
        let step = self.step.checked_add(1).ok_or(Error::Overflow)?;
        let mut next = self.instruments.clone();
        for (id, instrument) in &mut next {
            if !instrument.frozen {
                instrument.advance(shocks.get(id).copied().unwrap_or(0))?;
            }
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
