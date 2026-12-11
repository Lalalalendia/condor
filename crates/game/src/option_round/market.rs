use super::{Contract, Error};
use condor_options::{Inputs, OptionSpec, PricingModel};
use serde::{Deserialize, Serialize};

pub const STRIKE: i64 = 100;
const PRICE_SCALE: i64 = 100;
pub const STRIKE_MINOR: i64 = STRIKE * PRICE_SCALE;
const HALF_SPREAD: i64 = 10;
const RATE: f64 = 0.05;
const TAPE: &[(i64, u32, u32)] = &[
    (100, 14, 24),
    (100, 11, 56),
    (100, 8, 26),
    (103, 5, 32),
    (105, 2, 22),
    (107, 0, 0),
];

pub const TURNS: usize = TAPE.len() - 1;

#[derive(Clone, Copy, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Scenario {
    #[default]
    Volatility,
    Flat,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
struct Sensitivities {
    delta: f64,
    gamma: f64,
    vega_per_point: f64,
    theta_per_day: f64,
    rho_per_point: f64,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Quote {
    pub mark: i64,
    pub bid: i64,
    pub ask: i64,
    intrinsic: i64,
    time_value: i64,
    greeks: Option<Sensitivities>,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Frame {
    future: i64,
    pub days: u32,
    volatility_percent: u32,
    call: Quote,
    put: Quote,
}

#[derive(Serialize)]
pub(super) struct Factors {
    price: i64,
    time: i64,
    volatility: i64,
    total: i64,
}

#[derive(Serialize)]
pub(super) struct Attribution {
    call: Factors,
    put: Factors,
}

impl Frame {
    pub fn settlement_price(self) -> Result<i64, Error> {
        self.future.checked_mul(PRICE_SCALE).ok_or(Error::Overflow)
    }

    /// Exact rounded-price bridge in the documented order: future, time, volatility.
    pub fn change_from(self, previous: Self) -> Result<Attribution, Error> {
        Ok(Attribution {
            call: self.factors(previous, Contract::Call)?,
            put: self.factors(previous, Contract::Put)?,
        })
    }

    fn factors(self, previous: Self, contract: Contract) -> Result<Factors, Error> {
        let before = previous.quote(contract).mark;
        let price = reprice(
            contract,
            self.future,
            previous.days,
            previous.volatility_percent,
        )?;
        let time = reprice(
            contract,
            self.future,
            self.days,
            previous.volatility_percent,
        )?;
        let after = self.quote(contract).mark;
        Ok(Factors {
            price: difference(price, before)?,
            time: difference(time, price)?,
            volatility: difference(after, time)?,
            total: difference(after, before)?,
        })
    }

    pub fn at(step: usize, scenario: Scenario) -> Result<Self, Error> {
        let &(future, days, volatility_percent) = TAPE.get(step).ok_or(Error::Finished)?;
        let future = match scenario {
            Scenario::Volatility => future,
            Scenario::Flat => STRIKE,
        };
        let model = PricingModel::Black76 {
            futures_price: future as f64,
        };
        let inputs = Inputs {
            years_to_expiry: f64::from(days) / 365.0,
            volatility: f64::from(volatility_percent) / 100.0,
            risk_free_rate: RATE,
        };
        Ok(Self {
            future,
            days,
            volatility_percent,
            call: quote(Contract::Call, future, days, model, inputs)?,
            put: quote(Contract::Put, future, days, model, inputs)?,
        })
    }

    pub fn quote(self, contract: Contract) -> Quote {
        match contract {
            Contract::Call => self.call,
            Contract::Put => self.put,
        }
    }
}

fn quote(
    contract: Contract,
    future: i64,
    days: u32,
    model: PricingModel,
    inputs: Inputs,
) -> Result<Quote, Error> {
    let difference = match contract {
        Contract::Call => future.checked_sub(STRIKE),
        Contract::Put => STRIKE.checked_sub(future),
    };
    let intrinsic = difference
        .ok_or(Error::Overflow)?
        .max(0)
        .checked_mul(PRICE_SCALE)
        .ok_or(Error::Overflow)?;
    if days == 0 {
        return Ok(Quote {
            mark: intrinsic,
            bid: intrinsic,
            ask: intrinsic,
            intrinsic,
            time_value: 0,
            greeks: None,
        });
    }

    let spec = OptionSpec::new(contract.kind(), STRIKE as f64).map_err(|_| Error::Pricing)?;
    let value = spec.value(model, inputs).map_err(|_| Error::Pricing)?;
    let greeks = spec.greeks(model, inputs).map_err(|_| Error::Pricing)?;
    let mark = minor_units(value.premium)?;
    Ok(Quote {
        mark,
        bid: mark.checked_sub(HALF_SPREAD).ok_or(Error::Overflow)?.max(0),
        ask: mark.checked_add(HALF_SPREAD).ok_or(Error::Overflow)?,
        intrinsic,
        time_value: mark.checked_sub(intrinsic).ok_or(Error::Overflow)?,
        greeks: Some(Sensitivities {
            delta: greeks.delta,
            gamma: greeks.gamma,
            vega_per_point: greeks.vega / 100.0,
            theta_per_day: greeks.theta / 365.0,
            rho_per_point: greeks.rho / 100.0,
        }),
    })
}

fn reprice(contract: Contract, future: i64, days: u32, volatility: u32) -> Result<i64, Error> {
    let spec = OptionSpec::new(contract.kind(), STRIKE as f64).map_err(|_| Error::Pricing)?;
    let value = spec
        .value(
            PricingModel::Black76 {
                futures_price: future as f64,
            },
            Inputs {
                years_to_expiry: f64::from(days) / 365.0,
                volatility: f64::from(volatility) / 100.0,
                risk_free_rate: RATE,
            },
        )
        .map_err(|_| Error::Pricing)?;
    minor_units(value.premium)
}

fn difference(after: i64, before: i64) -> Result<i64, Error> {
    after.checked_sub(before).ok_or(Error::Overflow)
}

fn minor_units(premium: f64) -> Result<i64, Error> {
    let rounded = (premium * PRICE_SCALE as f64).round();
    if !(0.0..i64::MAX as f64).contains(&rounded) {
        return Err(Error::Overflow);
    }
    Ok(rounded as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flat_market_shares_time_and_volatility_but_settles_at_the_strike() {
        for step in 0..=TURNS {
            let flat = Frame::at(step, Scenario::Flat).unwrap();
            let original = Frame::at(step, Scenario::Volatility).unwrap();
            assert_eq!(flat.future, STRIKE);
            assert_eq!(flat.days, original.days);
            assert_eq!(flat.volatility_percent, original.volatility_percent);
        }

        let start = Frame::at(0, Scenario::Flat).unwrap();
        let shock = Frame::at(1, Scenario::Flat).unwrap();
        assert!(shock.call.mark > start.call.mark && shock.put.mark > start.put.mark);

        let expiry = Frame::at(TURNS, Scenario::Flat).unwrap();
        assert_eq!((expiry.call.mark, expiry.put.mark), (0, 0));
    }

    #[test]
    fn expired_put_has_exact_cash_payoff_and_no_greeks() {
        let option = quote(
            Contract::Put,
            93,
            0,
            PricingModel::Black76 {
                futures_price: 93.0,
            },
            Inputs {
                years_to_expiry: 0.0,
                volatility: 0.0,
                risk_free_rate: RATE,
            },
        )
        .unwrap();
        assert_eq!(
            (option.mark, option.intrinsic, option.time_value),
            (700, 700, 0)
        );
        assert!(option.greeks.is_none());
    }

    #[test]
    fn nonrepresentable_premiums_are_rejected() {
        for premium in [-1.0, f64::MAX, f64::INFINITY, f64::NAN] {
            assert_eq!(minor_units(premium), Err(Error::Overflow));
        }
    }
}
