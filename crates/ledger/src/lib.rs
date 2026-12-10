//! Exact accounting for linear futures contracts.
mod account;
mod holding;
mod portfolio;
mod position;
mod trade;

pub use account::Account;
pub use portfolio::{Portfolio, Snapshot};
pub use position::{Contract, Position, Side};
pub use trade::{Fill, FillReceipt};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    InvalidInput,
    Overflow,
    InsufficientCollateral,
    PositionAlreadyOpen,
    NoPosition,
    StaleEvent,
    ContractMismatch,
}

pub type Result<T> = std::result::Result<T, Error>;
