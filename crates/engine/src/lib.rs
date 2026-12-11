//! A reproducible, virtual-only trading session.
mod book;
mod history;
mod expiry;
mod journal;
mod orders;
mod risk;
mod simulator;
mod terminal;

pub use book::{Book, BookConfig, Level};
pub use expiry::{Delivery, DeliveryStatus, ExpiryReceipt, ExpirySpec, SettlementKind};
pub use history::{Frame, History, Replay, ReplayError};
pub use journal::{Event, Record};
pub use orders::{Order, OrderEvent, OrderKind, OrderStatus};
pub use risk::{LiquidationMode, RiskEvent, RiskPolicy, RiskReport, RiskStatus};
pub use simulator::{InstrumentSpec, Simulator};
pub use terminal::Terminal;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Ledger(condor_ledger::Error),
    Market(condor_market::Error),
    InvalidInput,
    AlreadyStarted,
    UnknownInstrument,
    Overflow,
    UnknownOrder,
    OrderNotWorking,
    LiquidationActive,
    ExpiredInstrument,
    DeliveryPending,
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
