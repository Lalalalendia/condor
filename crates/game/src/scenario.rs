use condor_engine::{Frame, History, ReplayError};
use serde::Serialize;

pub const INSTRUMENT: u32 = 1;
pub const POSITION_LIMIT: u32 = 4;
pub const SPREAD: i64 = 1;
pub const FEE: i64 = 30;
pub const MARGIN: i64 = 12_500;
pub const CASH: i64 = 100_000;

pub struct Mission {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub target: i64,
    pub drawdown: i64,
    prices: &'static [i64],
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MissionInfo {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub target: i64,
    pub drawdown: i64,
    pub turns: usize,
}

pub const MISSIONS: &[Mission] = &[
    Mission {
        id: "reversal",
        name: "Рынок с разворотом",
        description: "Следи за сменой направления. Перед каждым новым тиком реши, менять ли позицию.",
        target: 2_500,
        drawdown: 4_000,
        prices: &[
            100, 103, 105, 108, 107, 103, 100, 96, 95, 98, 102, 106, 109, 107, 111,
        ],
    },
    Mission {
        id: "breakout",
        name: "Ложный пробой",
        description: "На коротких движениях спред и комиссия заметнее. Найди момент для сделки.",
        target: 1_800,
        drawdown: 3_000,
        prices: &[
            100, 99, 101, 100, 104, 107, 101, 97, 99, 96, 98, 100, 104, 102, 105,
        ],
    },
];

impl Mission {
    pub fn info(&self) -> MissionInfo {
        MissionInfo {
            id: self.id,
            name: self.name,
            description: self.description,
            target: self.target,
            drawdown: self.drawdown,
            turns: self.prices.len() - 1,
        }
    }

    pub fn history(&self) -> Result<History, ReplayError> {
        let frames = self
            .prices
            .iter()
            .enumerate()
            .map(|(index, &price)| Frame {
                timestamp: index as u64,
                prices: [(INSTRUMENT, price)].into(),
            })
            .collect();
        History::new(frames)
    }
}
