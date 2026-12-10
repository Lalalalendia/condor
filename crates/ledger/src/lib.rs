//! Exact accounting for one linear futures contract.
mod account;
mod position;

pub use account::Account;
pub use position::{Contract, Position, Side};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    InvalidInput,
    Overflow,
    InsufficientCollateral,
    PositionAlreadyOpen,
    NoPosition,
    StaleEvent,
}

pub type Result<T> = std::result::Result<T, Error>;
