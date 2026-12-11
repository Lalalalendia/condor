use crate::{Error, Greeks, Inputs, OptionKind, OptionSpec, PricingModel};

/// A signed position in an option or a linear exposure on the same underlying.
/// Quantities are positive for long legs and negative for short legs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Leg {
    option: Option<OptionSpec>,
    entry: f64,
    units: f64,
}

impl Leg {
    pub fn option(
        option: OptionSpec,
        entry_premium: f64,
        quantity: i32,
        multiplier: u32,
    ) -> Result<Self, Error> {
        Self::new(Some(option), entry_premium, quantity, multiplier)
    }

    pub fn linear(entry_price: f64, quantity: i32, multiplier: u32) -> Result<Self, Error> {
        Self::new(None, entry_price, quantity, multiplier)
    }

    fn new(
        option: Option<OptionSpec>,
        entry: f64,
        quantity: i32,
        multiplier: u32,
    ) -> Result<Self, Error> {
        if !entry.is_finite() || entry < 0.0 || quantity == 0 || multiplier == 0 {
            return Err(Error::InvalidLeg);
        }
        Ok(Self {
            option,
            entry,
            units: f64::from(quantity) * f64::from(multiplier),
        })
    }
}

/// A point (equal endpoints) or a closed interval with zero expiry P&L.
/// An absent right endpoint represents a range extending to infinity.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BreakEven {
    pub from: f64,
    pub through: Option<f64>,
}

/// Option legs share an underlying, expiry and pricing model. Results are
/// theoretical amounts in the input price currency after quantity and multiplier.
#[derive(Debug, Clone, PartialEq)]
pub struct Strategy {
    legs: Vec<Leg>,
}

impl Strategy {
    pub fn new(legs: Vec<Leg>) -> Result<Self, Error> {
        if legs.is_empty() {
            return Err(Error::InvalidLeg);
        }
        Ok(Self { legs })
    }

    pub fn legs(&self) -> &[Leg] {
        &self.legs
    }

    /// Positive for a net option debit and negative for a credit.
    pub fn net_option_debit(&self) -> Result<f64, Error> {
        finite(
            self.legs
                .iter()
                .filter(|leg| leg.option.is_some())
                .map(|leg| leg.units * leg.entry)
                .sum(),
        )
    }

    pub fn pnl_at_expiry(&self, price: f64) -> Result<f64, Error> {
        crate::validate_underlying(price)?;
        self.pnl(|leg| match leg.option {
            Some(option) => option.intrinsic_value(price),
            None => Ok(price),
        })
    }

    pub fn marked_pnl(&self, model: PricingModel, inputs: Inputs) -> Result<f64, Error> {
        let (underlying, _) = model.parameters(inputs)?;
        self.pnl(|leg| match leg.option {
            Some(option) => Ok(option.value(model, inputs)?.premium),
            None => Ok(underlying),
        })
    }

    pub fn greeks(&self, model: PricingModel, inputs: Inputs) -> Result<Greeks, Error> {
        model.parameters(inputs)?;
        let mut totals = [0.0; 5];
        for leg in &self.legs {
            let values = match leg.option {
                Some(option) => {
                    let Greeks {
                        delta,
                        gamma,
                        vega,
                        theta,
                        rho,
                    } = option.greeks(model, inputs)?;
                    [delta, gamma, vega, theta, rho]
                }
                None => [1.0, 0.0, 0.0, 0.0, 0.0],
            };
            for (total, value) in totals.iter_mut().zip(values) {
                *total = finite(*total + value * leg.units)?;
            }
        }
        let [delta, gamma, vega, theta, rho] = totals;
        Ok(Greeks {
            delta,
            gamma,
            vega,
            theta,
            rho,
        })
    }

    pub fn break_evens(&self) -> Result<Vec<BreakEven>, Error> {
        let mut knots = vec![0.0];
        knots.extend(
            self.legs
                .iter()
                .filter_map(|leg| leg.option.map(OptionSpec::strike)),
        );
        knots.sort_by(f64::total_cmp);
        knots.dedup();

        let mut regions = Vec::new();
        let mut left = 0.0;
        let mut left_pnl = self.pnl_at_expiry(left)?;
        for right in knots.into_iter().skip(1) {
            let right_pnl = self.pnl_at_expiry(right)?;
            if left_pnl == 0.0 {
                let end = if right_pnl == 0.0 { right } else { left };
                add_region(&mut regions, left, Some(end));
            } else if right_pnl != 0.0
                && left_pnl.is_sign_positive() != right_pnl.is_sign_positive()
            {
                let scale = left_pnl.abs().max(right_pnl.abs());
                let left_weight = left_pnl.abs() / scale;
                let right_weight = right_pnl.abs() / scale;
                let weight_sum = left_weight + right_weight;
                let root = if left_weight <= right_weight {
                    left + (left_weight / weight_sum) * (right - left)
                } else {
                    right - (right_weight / weight_sum) * (right - left)
                };
                add_region(&mut regions, root, Some(root));
            }
            left = right;
            left_pnl = right_pnl;
        }
        let slope = finite(
            self.legs
                .iter()
                .filter(|leg| {
                    leg.option
                        .is_none_or(|option| option.kind() == OptionKind::Call)
                })
                .map(|leg| leg.units)
                .sum(),
        )?;
        if left_pnl == 0.0 {
            add_region(&mut regions, left, (slope != 0.0).then_some(left));
        } else if slope != 0.0 && left_pnl.is_sign_positive() != slope.is_sign_positive() {
            let root = finite(left - left_pnl / slope)?;
            add_region(&mut regions, root, Some(root));
        }
        Ok(regions)
    }

    fn pnl(&self, price: impl Fn(&Leg) -> Result<f64, Error>) -> Result<f64, Error> {
        self.legs.iter().try_fold(0.0, |pnl, leg| {
            finite(pnl + leg.units * (price(leg)? - leg.entry))
        })
    }
}

fn add_region(regions: &mut Vec<BreakEven>, from: f64, through: Option<f64>) {
    if let Some(previous) = regions
        .last_mut()
        .filter(|previous| previous.through == Some(from))
    {
        previous.through = through;
    } else {
        regions.push(BreakEven { from, through });
    }
}

fn finite(value: f64) -> Result<f64, Error> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(Error::Overflow)
    }
}
