use crate::{Error, Inputs, NormalArguments, OptionKind, OptionSpec, PricingModel, PricingTerms};
use crate::{discount, normal_cdf};
use core::f64::consts::{LN_2, TAU};

/// Local sensitivities of the theoretical premium per underlying unit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Greeks {
    /// First derivative with respect to the spot or futures price.
    pub delta: f64,
    /// Second derivative with respect to the spot or futures price.
    pub gamma: f64,
    /// Derivative with respect to absolute annual volatility (1.0 equals 100 percentage points).
    pub vega: f64,
    /// Derivative with respect to elapsed time in years.
    pub theta: f64,
    /// Derivative with respect to the absolute annual risk-free rate at a fixed underlying price.
    pub rho: f64,
}

impl OptionSpec {
    /// Evaluate analytic Greeks with the other model inputs held constant.
    ///
    /// Greeks require positive time, volatility and underlying price. At those boundaries
    /// use [Self::value] to obtain the premium.
    pub fn greeks(self, model: PricingModel, inputs: Inputs) -> Result<Greeks, Error> {
        let (underlying, underlying_rate) = model.parameters(inputs)?;
        if inputs.years_to_expiry == 0.0 || inputs.volatility == 0.0 || underlying == 0.0 {
            return Err(Error::UndefinedGreeks);
        }
        let terms = PricingTerms::new(self.strike, underlying, underlying_rate, inputs)?;
        let &NormalArguments { d1, d2 } = terms.normal_arguments.as_ref().ok_or(Error::Overflow)?;
        let direction = match self.kind {
            OptionKind::Call => 1.0,
            OptionKind::Put => -1.0,
        };
        let underlying_probability = normal_cdf(direction * d1);
        let delta = direction * discount(underlying_probability, terms.underlying_exponent)?;
        let log_density = (-0.5 * d1) * d1 - 0.5 * TAU.ln();
        // Combine density factors in log space to avoid intermediate overflow and underflow.
        let gamma = (terms.underlying_exponent + log_density
            - underlying.ln()
            - terms.total_volatility.ln())
        .exp();
        let log_weighted_density = underlying.ln() + terms.underlying_exponent + log_density;
        let log_sqrt_years = terms.sqrt_years.ln();
        let vega = (log_weighted_density + log_sqrt_years).exp();
        let diffusion =
            (log_weighted_density + inputs.volatility.ln() - log_sqrt_years - LN_2).exp();
        let (theta, rho) = match model {
            PricingModel::BlackScholes { dividend_yield, .. } => {
                let underlying_weight =
                    direction * terms.discounted_underlying * underlying_probability;
                let strike_weight =
                    direction * terms.discounted_strike * normal_cdf(direction * d2);
                (
                    dividend_yield * underlying_weight
                        - inputs.risk_free_rate * strike_weight
                        - diffusion,
                    inputs.years_to_expiry * strike_weight,
                )
            }
            PricingModel::Black76 { .. } => {
                let premium = terms.premium(self.kind);
                (
                    inputs.risk_free_rate * premium - diffusion,
                    -inputs.years_to_expiry * premium,
                )
            }
        };
        if ![delta, gamma, vega, theta, rho]
            .into_iter()
            .all(f64::is_finite)
        {
            return Err(Error::Overflow);
        }
        Ok(Greeks {
            delta,
            gamma,
            vega,
            theta,
            rho,
        })
    }
}
