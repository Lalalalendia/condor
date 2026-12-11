//! A reproducible, virtual-only trading session.
mod journal;
mod simulator;

pub use journal::{Event, Record};
pub use simulator::{InstrumentSpec, Simulator};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Ledger(condor_ledger::Error),
    Market(condor_market::Error),
    InvalidInput,
    AlreadyStarted,
    UnknownInstrument,
    Overflow,
}

impl From<condor_ledger::Error> for Error {
    fn from(value: condor_ledger::Error) -> Self {
        Self::Ledger(value)
    }
}

impl From<condor_market::Error> for Error {
    fn from(value: condor_market::Error) -> Self {
        Self::Market(value)
    }
}

pub type Result<T> = std::result::Result<T, Error>;
