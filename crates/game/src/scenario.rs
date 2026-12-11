use condor_engine::{Error, Frame, History, LiquidationMode, ReplayError, RiskPolicy};
use condor_market::{Market, Scenario};
use serde::Serialize;
use std::collections::BTreeMap;

pub const INSTRUMENT: u32 = 1;
pub const POSITION_LIMIT: u32 = 4;
pub const SPREAD: i64 = 1;
pub const FEE: i64 = 30;
pub const MARGIN: i64 = 12_500;
pub const CASH: i64 = 100_000;
const STRESS_MARGIN: i64 = 40_000;
const MAINTENANCE_BPS: u16 = 7_500;
const GENERATED_TURNS: usize = 14;
const INITIAL_PRICE: i64 = 100;

pub struct Mission {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub target: i64,
    pub drawdown: i64,
    series: PriceSeries,
}

enum PriceSeries {
    Fixed(&'static [i64]),
    Generated,
    Daily,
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
    pub supports_replay: bool,
    pub tutorial: bool,
    pub daily: bool,
}

pub const MISSIONS: &[Mission] = &[
    Mission {
        id: "reversal",
        name: "Рынок с разворотом",
        description: "Следи за сменой направления. Перед каждым новым тиком реши, менять ли позицию.",
        target: 2_500,
        drawdown: 4_000,
        series: PriceSeries::Fixed(&[
            100, 103, 105, 108, 107, 103, 100, 96, 95, 98, 102, 106, 109, 107, 111,
        ]),
    },
    Mission {
        id: "breakout",
        name: "Ложный пробой",
        description: "На коротких движениях спред и комиссия заметнее. Найди момент для сделки.",
        target: 1_800,
        drawdown: 3_000,
        series: PriceSeries::Fixed(&[
            100, 99, 101, 100, 104, 107, 101, 97, 99, 96, 98, 100, 104, 102, 105,
        ]),
    },
    Mission {
        id: "variable",
        name: "Переменный рынок",
        description: "Движение меняется от раунда к раунду. Следи за трендом и учитывай откаты.",
        target: 2_500,
        drawdown: 4_000,
        series: PriceSeries::Generated,
    },
    Mission {
        id: "tutorial",
        name: "Первый раунд",
        description: "Три хода, чтобы открыть позицию, увидеть изменение капитала и закрыть сделку.",
        target: 200,
        drawdown: 500,
        series: PriceSeries::Fixed(&[100, 102, 105, 104]),
    },
    Mission {
        id: "daily",
        name: "Ежедневный рынок",
        description: "Одна траектория для всех игроков в течение суток по UTC.",
        target: 2_500,
        drawdown: 4_000,
        series: PriceSeries::Daily,
    },
    Mission {
        id: "margin",
        name: "Маржинальный стресс",
        description: "ГО может вырасти даже без движения цены. Сохраняй резерв и учитывай риск принудительного закрытия.",
        target: 2_500,
        drawdown: 4_000,
        series: PriceSeries::Fixed(&[
            100, 103, 105, 107, 107, 98, 96, 101, 104, 108, 110, 107, 112, 115, 117,
        ]),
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
            turns: match self.series {
                PriceSeries::Fixed(prices) => prices.len() - 1,
                PriceSeries::Generated | PriceSeries::Daily => GENERATED_TURNS,
            },
            supports_replay: self.supports_replay(),
            tutorial: self.id == "tutorial",
            daily: self.is_daily(),
        }
    }

    pub fn supports_replay(&self) -> bool {
        matches!(self.series, PriceSeries::Generated)
    }

    pub fn is_daily(&self) -> bool {
        matches!(self.series, PriceSeries::Daily)
    }

    pub fn risk_policy(&self) -> Result<Option<RiskPolicy>, Error> {
        if self.id == "margin" {
            Ok(Some(RiskPolicy::new(
                MAINTENANCE_BPS,
                LiquidationMode::Automatic,
            )?))
        } else {
            Ok(None)
        }
    }

    pub fn margin_at(&self, step: usize) -> i64 {
        if self.id == "margin" && (4..8).contains(&step) {
            STRESS_MARGIN
        } else {
            MARGIN
        }
    }

    pub fn margin_changes(&self, step: usize) -> BTreeMap<u32, i64> {
        let amount = self.margin_at(step);
        if amount == self.margin_at(step.saturating_sub(1)) {
            BTreeMap::new()
        } else {
            BTreeMap::from([(INSTRUMENT, amount)])
        }
    }

    pub fn history(&self, seed: u32) -> Result<History, ReplayError> {
        let generated;
        let prices = match self.series {
            PriceSeries::Fixed(prices) => prices,
            PriceSeries::Generated | PriceSeries::Daily => {
                let key = if self.is_daily() {
                    crate::day::market_seed(seed)
                } else {
                    seed
                };
                generated = generated_prices(key)?;
                &generated
            }
        };
        let frames = prices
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

struct Regime {
    turns: usize,
    direction: i64,
    pullback: usize,
}

fn regimes(seed: u32) -> [Regime; 3] {
    let opening = 4 + (seed % 3) as usize;
    let middle = 3 + ((seed >> 2) % 3) as usize;
    let turns = [opening, middle, GENERATED_TURNS - opening - middle];
    std::array::from_fn(|phase| {
        let bits = seed.rotate_right((phase * 9) as u32);
        Regime {
            turns: turns[phase],
            direction: if bits & 1 == 0 { 1 } else { -1 },
            pullback: 1 + ((bits >> 3) as usize % (turns[phase] - 1)),
        }
    })
}

fn generated_prices(seed: u32) -> Result<Vec<i64>, ReplayError> {
    let mut market = Market::new(u64::from(seed));
    market
        .add(
            INSTRUMENT,
            Scenario {
                initial: INITIAL_PRICE,
                drift: 0,
                volatility: 2,
                floor: 1,
                ceiling: 200,
            },
        )
        .map_err(Error::from)?;

    let mut prices = Vec::with_capacity(GENERATED_TURNS + 1);
    prices.push(INITIAL_PRICE);
    for regime in regimes(seed) {
        for turn in 0..regime.turns {
            let drift = if turn == regime.pullback { -1 } else { 5 };
            market
                .advance(&[(INSTRUMENT, drift * regime.direction)].into())
                .map_err(Error::from)?;
            prices.push(market.price(INSTRUMENT).map_err(Error::from)?);
        }
    }
    Ok(prices)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::round::{Action, Round, Turn};
    use std::collections::BTreeSet;

    #[test]
    fn seeded_paths_are_repeatable_bounded_and_varied() {
        let paths: BTreeSet<_> = (0..256)
            .map(|seed| generated_prices(seed).unwrap())
            .collect();
        assert_eq!(generated_prices(0).unwrap(), generated_prices(0).unwrap());
        assert_eq!(
            generated_prices(u32::MAX).unwrap(),
            generated_prices(u32::MAX).unwrap()
        );
        assert!(paths.len() > 250);
        for prices in paths {
            assert_eq!(prices.len(), GENERATED_TURNS + 1);
            assert_eq!(prices[0], INITIAL_PRICE);
            assert!(prices.iter().all(|price| (1..=200).contains(price)));
        }
    }

    #[test]
    fn generated_rounds_have_an_attainable_profit_and_drawdown_target() {
        let mission = MISSIONS
            .iter()
            .find(|mission| mission.supports_replay())
            .unwrap();
        for seed in (0..256).chain([0x1234_5678, u32::MAX]) {
            let mut round = Round::new(1, mission, seed).unwrap();
            let mut position = 0;
            let mut step = 0;
            for regime in regimes(seed) {
                let target = regime.direction * 2;
                let quantity = (target - position).unsigned_abs() as u32;
                let action = match target.cmp(&position) {
                    std::cmp::Ordering::Greater => Action::Buy,
                    std::cmp::Ordering::Less => Action::Sell,
                    std::cmp::Ordering::Equal => Action::Wait,
                };
                round
                    .play(Turn {
                        turn: step,
                        action,
                        quantity: Some(quantity),
                    })
                    .unwrap();
                step += 1;
                position = target;
                for _ in 1..regime.turns {
                    round
                        .play(Turn {
                            turn: step,
                            action: Action::Wait,
                            quantity: None,
                        })
                        .unwrap();
                    step += 1;
                }
            }
            let view = serde_json::to_value(round.view().unwrap()).unwrap();
            assert_eq!(view["outcome"], "won", "seed {seed}: {view}");
        }
    }
}
