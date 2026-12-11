use super::{OptionRoundError, Result};
use condor_options::{Inputs, OptionKind, OptionSpec, PricingModel, SeriesSpec};
use serde::Serialize;

pub(super) const PRICES: [i64; 9] = [100, 103, 103, 99, 94, 96, 101, 110, 115];
pub(super) const TURNS: usize = PRICES.len() - 1;
pub(super) const DAYS_PER_TURN: u32 = 7;
pub(super) const VOLATILITY_PERCENT: u32 = 30;
pub(super) const RATE_PERCENT: u32 = 5;
pub(super) const TICK_VALUE: i64 = 100;
pub(super) const SHORT_MARGIN: i64 = 18_000;

pub(super) const SERIES: [(u32, OptionKind, i64); 6] = [
    (1, OptionKind::Call, 90),
    (2, OptionKind::Call, 100),
    (3, OptionKind::Call, 110),
    (4, OptionKind::Put, 90),
    (5, OptionKind::Put, 100),
    (6, OptionKind::Put, 110),
];

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Quote {
    pub(super) id: u32,
    kind: &'static str,
    strike: i64,
    pub(super) mark: i64,
    intrinsic: i64,
    time_value: i64,
    pub(super) bid: Option<i64>,
    pub(super) ask: Option<i64>,
}

pub(super) fn days_left(step: usize) -> u32 {
    (TURNS - step) as u32 * DAYS_PER_TURN
}

pub(super) fn spec(kind: OptionKind, strike: i64) -> SeriesSpec {
    SeriesSpec {
        kind,
        strike,
        tick_value: TICK_VALUE,
        short_margin: SHORT_MARGIN,
    }
}

pub(super) fn board(step: usize) -> Result<Vec<Quote>> {
    SERIES
        .iter()
        .map(|&(id, kind, strike)| quote(step, id, kind, strike))
        .collect()
}

fn quote(step: usize, id: u32, kind: OptionKind, strike: i64) -> Result<Quote> {
    let underlying = PRICES[step];
    let option = OptionSpec::new(kind, strike as f64)?;
    let value = option.value(
        PricingModel::Black76 {
            futures_price: underlying as f64,
        },
        Inputs {
            years_to_expiry: f64::from(days_left(step)) / 365.0,
            volatility: f64::from(VOLATILITY_PERCENT) / 100.0,
            risk_free_rate: f64::from(RATE_PERCENT) / 100.0,
        },
    )?;
    let mark = round_ticks(value.premium)?;
    let intrinsic = round_ticks(value.intrinsic_value)?;
    Ok(Quote {
        id,
        kind: match kind {
            OptionKind::Call => "Call",
            OptionKind::Put => "Put",
        },
        strike,
        mark,
        intrinsic,
        time_value: mark - intrinsic,
        bid: (step < TURNS && mark > 1).then_some(mark - 1),
        ask: (step < TURNS).then_some(mark + 1),
    })
}

/// The bounded game series use integer ticks, rounded once at valuation.
/// A zero or negative bid is not an executable offer.
fn round_ticks(value: f64) -> Result<i64> {
    let rounded = value.round();
    if !(0.0..=f64::from(u32::MAX)).contains(&rounded) {
        return Err(OptionRoundError::Engine);
    }
    Ok(rounded as i64)
}
