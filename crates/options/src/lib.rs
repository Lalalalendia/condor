//! Theoretical European option prices and payoffs in price units per underlying unit.
//!
//! ```
//! use condor_options::{Inputs, OptionKind, OptionSpec, PricingModel};
//!
//! let option = OptionSpec::new(OptionKind::Call, 100.0)?;
//! let quote = option.value(
//!     PricingModel::Black76 { futures_price: 100.0 },
//!     Inputs { years_to_expiry: 1.0, volatility: 0.20, risk_free_rate: 0.05 },
//! )?;
//! assert!((quote.premium - 7.57708214642728).abs() < 1e-10);
//! assert_eq!(quote.intrinsic_value, 0.0);
//! # Ok::<(), condor_options::Error>(())
//! ```

use core::f64::consts::FRAC_1_SQRT_2;
use core::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OptionKind {
    Call,
    Put,
}

impl OptionKind {
    fn payoff(self, underlying: f64, strike: f64) -> f64 {
        match self {
            Self::Call => (underlying - strike).max(0.0),
            Self::Put => (strike - underlying).max(0.0),
        }
    }

    fn premium(self, underlying: f64, strike: f64, d1: f64, d2: f64) -> f64 {
        let cdf = |value: f64| 0.5 * libm::erfc(-value * FRAC_1_SQRT_2);
        let (premium, upper_bound) = match self {
            Self::Call => (underlying * cdf(d1) - strike * cdf(d2), underlying),
            Self::Put => (strike * cdf(-d2) - underlying * cdf(-d1), strike),
        };
        premium.clamp(self.payoff(underlying, strike), upper_bound)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OptionSpec {
    kind: OptionKind,
    strike: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PricingModel {
    /// Black–Scholes–Merton with a continuously compounded annual dividend yield.
    BlackScholes {
        spot_price: f64,
        dividend_yield: f64,
    },
    /// Black-76 for an upfront premium on a futures option.
    Black76 { futures_price: f64 },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Inputs {
    /// Remaining time to option expiry, expressed in years.
    pub years_to_expiry: f64,
    /// Annualized volatility as a decimal, such as 0.20 for 20%.
    pub volatility: f64,
    /// Continuously compounded annual risk-free rate as a decimal.
    pub risk_free_rate: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Valuation {
    /// Theoretical premium per underlying unit, before tick rounding.
    pub premium: f64,
    /// Payoff evaluated at the current underlying price.
    pub intrinsic_value: f64,
    /// Premium minus intrinsic value. Can be negative for a European option.
    pub time_value: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    InvalidStrike,
    InvalidUnderlying,
    InvalidTime,
    InvalidVolatility,
    InvalidRate,
    Overflow,
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = match self {
            Self::InvalidStrike => "strike must be finite and positive",
            Self::InvalidUnderlying => "underlying price must be finite and nonnegative",
            Self::InvalidTime => "years to expiry must be finite and nonnegative",
            Self::InvalidVolatility => "volatility must be finite and nonnegative",
            Self::InvalidRate => "interest rate and dividend yield must be finite",
            Self::Overflow => "option valuation exceeded the numeric range",
        };
        formatter.write_str(message)
    }
}

impl std::error::Error for Error {}

impl OptionSpec {
    pub fn new(kind: OptionKind, strike: f64) -> Result<Self, Error> {
        if !strike.is_finite() || strike <= 0.0 {
            return Err(Error::InvalidStrike);
        }
        Ok(Self { kind, strike })
    }

    pub fn kind(self) -> OptionKind {
        self.kind
    }

    pub fn strike(self) -> f64 {
        self.strike
    }

    /// Use the current price for intrinsic value or the settlement price for expiry payoff.
    pub fn intrinsic_value(self, underlying_price: f64) -> Result<f64, Error> {
        if !is_nonnegative(underlying_price) {
            return Err(Error::InvalidUnderlying);
        }
        Ok(self.kind.payoff(underlying_price, self.strike))
    }

    pub fn value(self, model: PricingModel, inputs: Inputs) -> Result<Valuation, Error> {
        let (underlying, underlying_rate) = match model {
            PricingModel::BlackScholes {
                spot_price,
                dividend_yield,
            } => (spot_price, dividend_yield),
            PricingModel::Black76 { futures_price } => (futures_price, inputs.risk_free_rate),
        };
        let intrinsic_value = self.intrinsic_value(underlying)?;
        inputs.validate(underlying_rate)?;
        let premium = if inputs.years_to_expiry == 0.0 {
            intrinsic_value
        } else {
            self.premium(underlying, underlying_rate, inputs)?
        };
        Ok(Valuation {
            premium,
            intrinsic_value,
            time_value: premium - intrinsic_value,
        })
    }

    fn premium(self, underlying: f64, underlying_rate: f64, inputs: Inputs) -> Result<f64, Error> {
        let underlying_exponent = -underlying_rate * inputs.years_to_expiry;
        let strike_exponent = -inputs.risk_free_rate * inputs.years_to_expiry;
        let discounted_underlying = discount(underlying, underlying_exponent)?;
        let discounted_strike = discount(self.strike, strike_exponent)?;
        let total_volatility = inputs.volatility * inputs.years_to_expiry.sqrt();
        if underlying == 0.0 || total_volatility == 0.0 {
            return Ok(self.kind.payoff(discounted_underlying, discounted_strike));
        }
        if !total_volatility.is_finite() {
            return Err(Error::Overflow);
        }

        let log_forward_moneyness =
            log_ratio(underlying, self.strike) + (underlying_exponent - strike_exponent);
        let standardized = log_forward_moneyness / total_volatility;
        let half_volatility = total_volatility * 0.5;
        Ok(self.kind.premium(
            discounted_underlying,
            discounted_strike,
            standardized + half_volatility,
            standardized - half_volatility,
        ))
    }
}

impl Inputs {
    fn validate(self, underlying_rate: f64) -> Result<(), Error> {
        if !is_nonnegative(self.years_to_expiry) {
            return Err(Error::InvalidTime);
        }
        if !is_nonnegative(self.volatility) {
            return Err(Error::InvalidVolatility);
        }
        if !self.risk_free_rate.is_finite() || !underlying_rate.is_finite() {
            return Err(Error::InvalidRate);
        }
        Ok(())
    }
}

fn is_nonnegative(value: f64) -> bool {
    value.is_finite() && value >= 0.0
}

fn log_ratio(underlying: f64, strike: f64) -> f64 {
    let difference = underlying - strike;
    if difference.abs() <= strike * 0.5 {
        (difference / strike).ln_1p()
    } else {
        underlying.ln() - strike.ln()
    }
}

fn discount(price: f64, exponent: f64) -> Result<f64, Error> {
    if price == 0.0 {
        return Ok(0.0);
    }
    if !exponent.is_finite() {
        return Err(Error::Overflow);
    }
    let factor = exponent.exp();
    let discounted = if factor.is_normal() {
        price * factor
    } else {
        // The factor itself can overflow or underflow while the product is representable.
        (price.ln() + exponent).exp()
    };
    if !discounted.is_finite() {
        return Err(Error::Overflow);
    }
    Ok(discounted)
}
