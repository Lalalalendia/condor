use super::{Error, FEE, Frame, STRIKE_MINOR};
use condor_options::OptionKind;
use serde::Serialize;

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Contract {
    Call,
    Put,
}

pub(super) const CONTRACTS: [Contract; 2] = [Contract::Call, Contract::Put];

impl Contract {
    pub fn id(self) -> u32 {
        match self {
            Self::Call => 1,
            Self::Put => 2,
        }
    }

    pub fn kind(self) -> OptionKind {
        match self {
            Self::Call => OptionKind::Call,
            Self::Put => OptionKind::Put,
        }
    }
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum PositionKind {
    Call,
    Put,
    Straddle,
}

impl PositionKind {
    pub fn legs(self) -> &'static [Contract] {
        match self {
            Self::Call => &[Contract::Call],
            Self::Put => &[Contract::Put],
            Self::Straddle => &CONTRACTS,
        }
    }

    pub fn entry_cost(self, market: Frame) -> Result<i64, Error> {
        self.legs().iter().try_fold(0_i64, |sum, &contract| {
            sum.checked_add(market.quote(contract).ask)
                .and_then(|sum| sum.checked_add(FEE))
                .ok_or(Error::Overflow)
        })
    }
}

#[derive(Serialize)]
pub(super) struct StraddleTerms {
    cost: i64,
    lower: i64,
    upper: i64,
}

impl StraddleTerms {
    pub fn from_cost(cost: i64) -> Result<Self, Error> {
        Ok(Self {
            cost,
            lower: STRIKE_MINOR.checked_sub(cost).ok_or(Error::Overflow)?,
            upper: STRIKE_MINOR.checked_add(cost).ok_or(Error::Overflow)?,
        })
    }
}
