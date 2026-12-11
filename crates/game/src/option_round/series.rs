use super::market::{Quote, STRIKE};
use super::Error;
use condor_options::OptionKind;
use serde::Serialize;

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Contract {
    Call,
    Put,
}

impl Contract {
    pub(super) fn kind(self) -> OptionKind {
        match self {
            Self::Call => OptionKind::Call,
            Self::Put => OptionKind::Put,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Series {
    pub id: u32,
    pub contract: Contract,
    pub strike: i64,
}

// Stable IDs retain the legacy at-the-money pair as 1 and 2.
pub(super) const SERIES: [Series; 6] = [
    Series { id: 1, contract: Contract::Call, strike: STRIKE },
    Series { id: 2, contract: Contract::Put, strike: STRIKE },
    Series { id: 3, contract: Contract::Call, strike: 95 },
    Series { id: 4, contract: Contract::Put, strike: 95 },
    Series { id: 5, contract: Contract::Call, strike: 105 },
    Series { id: 6, contract: Contract::Put, strike: 105 },
];

impl Series {
    pub(super) fn find(id: u32) -> Result<Self, Error> {
        SERIES
            .into_iter()
            .find(|series| series.id == id)
            .ok_or(Error::InvalidOrder)
    }
}

#[derive(Serialize)]
pub(super) struct BoardRow {
    pub id: u32,
    pub contract: Contract,
    pub strike: i64,
    pub quantity: i32,
    #[serde(flatten)]
    pub quote: Quote,
}
