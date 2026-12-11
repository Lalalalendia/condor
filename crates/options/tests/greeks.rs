use condor_options::{Error, Greeks, Inputs, OptionKind, OptionSpec, PricingModel};

const INPUTS: Inputs = Inputs {
    years_to_expiry: 1.25,
    volatility: 0.30,
    risk_free_rate: 0.04,
};

fn spot(spot_price: f64, dividend_yield: f64) -> PricingModel {
    PricingModel::BlackScholes {
        spot_price,
        dividend_yield,
    }
}

fn futures(futures_price: f64) -> PricingModel {
    PricingModel::Black76 { futures_price }
}

fn close_to(actual: f64, expected: f64, tolerance: f64) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "expected {expected}, got {actual}"
    );
}

fn central_difference(price: impl Fn(f64) -> f64, bump: f64) -> f64 {
    (price(bump) - price(-bump)) / (2.0 * bump)
}

fn assert_greeks(actual: Greeks, expected: Greeks, tolerance: f64) {
    close_to(actual.delta, expected.delta, tolerance);
    close_to(actual.gamma, expected.gamma, tolerance);
    close_to(actual.vega, expected.vega, tolerance);
    close_to(actual.theta, expected.theta, tolerance);
    close_to(actual.rho, expected.rho, tolerance);
}

#[test]
fn dividend_adjusted_spot_call_reference() {
    let call = OptionSpec::new(OptionKind::Call, 105.0).unwrap();
    let actual = call.greeks(spot(100.0, 0.015), INPUTS).unwrap();
    assert_greeks(
        actual,
        Greeks {
            delta: 0.5357990872,
            gamma: 0.0115957400,
            vega: 43.4840256620,
            theta: -6.0641299967,
            rho: 51.5545483577,
        },
        1e-7,
    );
}

#[test]
fn black_76_futures_put_reference() {
    let put = OptionSpec::new(OptionKind::Put, 100.0).unwrap();
    let inputs = Inputs {
        years_to_expiry: 0.5,
        ..INPUTS
    };
    let actual = put.greeks(futures(90.0), inputs).unwrap();
    assert_greeks(
        actual,
        Greeks {
            delta: -0.6390469693,
            gamma: 0.0189777274,
            vega: 23.0579395055,
            theta: -6.3688692112,
            rho: -6.8564080188,
        },
        1e-7,
    );
}

fn numerical_greeks(option: OptionSpec, model: PricingModel, inputs: Inputs) -> Greeks {
    let premium = |model, inputs| option.value(model, inputs).unwrap().premium;
    let underlying = |bump| match model {
        PricingModel::BlackScholes {
            spot_price,
            dividend_yield,
        } => premium(spot(spot_price + bump, dividend_yield), inputs),
        PricingModel::Black76 { futures_price } => premium(futures(futures_price + bump), inputs),
    };
    let price_step = 0.01_f64;
    let input_step = 1e-5;
    let gamma = (underlying(price_step) - 2.0 * underlying(0.0) + underlying(-price_step))
        / price_step.powi(2);
    Greeks {
        delta: central_difference(underlying, price_step),
        gamma,
        vega: central_difference(
            |bump| {
                premium(
                    model,
                    Inputs {
                        volatility: inputs.volatility + bump,
                        ..inputs
                    },
                )
            },
            input_step,
        ),
        theta: central_difference(
            |elapsed| {
                premium(
                    model,
                    Inputs {
                        years_to_expiry: inputs.years_to_expiry - elapsed,
                        ..inputs
                    },
                )
            },
            input_step,
        ),
        rho: central_difference(
            |bump| {
                premium(
                    model,
                    Inputs {
                        risk_free_rate: inputs.risk_free_rate + bump,
                        ..inputs
                    },
                )
            },
            input_step,
        ),
    }
}

#[test]
fn analytics_match_central_differences_for_calls_and_puts() {
    let negative_rate = Inputs {
        years_to_expiry: 0.3,
        volatility: 0.42,
        risk_free_rate: -0.025,
    };
    let scenarios = [
        (spot(100.0, 0.015), INPUTS),
        (spot(96.0, 0.04), negative_rate),
        (futures(110.0), INPUTS),
        (futures(98.0), negative_rate),
    ];
    for (model, inputs) in scenarios {
        for kind in [OptionKind::Call, OptionKind::Put] {
            let option = OptionSpec::new(kind, 100.0).unwrap();
            let analytics = option.greeks(model, inputs).unwrap();
            assert_greeks(analytics, numerical_greeks(option, model, inputs), 1e-6);
        }
    }
}

#[test]
fn differentiated_put_call_parity_preserves_delta_gamma_and_vega() {
    let call = OptionSpec::new(OptionKind::Call, 100.0).unwrap();
    let put = OptionSpec::new(OptionKind::Put, 100.0).unwrap();
    let scenarios = [
        (spot(95.0, 0.02), 0.02),
        (futures(95.0), INPUTS.risk_free_rate),
    ];
    for (model, underlying_rate) in scenarios {
        let call = call.greeks(model, INPUTS).unwrap();
        let put = put.greeks(model, INPUTS).unwrap();
        let discount = (-underlying_rate * INPUTS.years_to_expiry).exp();
        close_to(call.delta - put.delta, discount, 1e-12);
        assert_eq!(call.gamma, put.gamma);
        assert_eq!(call.vega, put.vega);
    }
}

#[test]
fn black_76_rho_at_fixed_futures_price_is_negative_for_calls_and_puts() {
    for kind in [OptionKind::Call, OptionKind::Put] {
        let option = OptionSpec::new(kind, 100.0).unwrap();
        let model = futures(110.0);
        let premium = option.value(model, INPUTS).unwrap().premium;
        let greeks = option.greeks(model, INPUTS).unwrap();
        close_to(greeks.rho, -INPUTS.years_to_expiry * premium, 1e-12);
        assert!(greeks.rho < 0.0);
    }
}

#[test]
fn near_expiry_at_the_money_retains_finite_greeks() {
    let call = OptionSpec::new(OptionKind::Call, 100.0).unwrap();
    let inputs = Inputs {
        years_to_expiry: 1e-8,
        ..INPUTS
    };
    let greeks = call.greeks(futures(100.0), inputs).unwrap();
    close_to(greeks.delta, 0.5, 1e-5);
    assert!(greeks.gamma.is_finite() && greeks.gamma > 0.0);
    assert!(greeks.theta.is_finite() && greeks.theta < 0.0);
}

#[test]
fn large_total_volatility_preserves_finite_limits_even_when_time_is_tiny() {
    let call = OptionSpec::new(OptionKind::Call, 1.0).unwrap();
    let inputs = Inputs {
        years_to_expiry: f64::MIN_POSITIVE,
        volatility: 1e200,
        ..INPUTS
    };
    let greeks = call.greeks(futures(1.0), inputs).unwrap();
    assert_eq!(greeks.delta, 1.0);
    assert_eq!(greeks.gamma, 0.0);
    assert_eq!(greeks.vega, 0.0);
    assert_eq!(greeks.theta, inputs.risk_free_rate);
}

#[test]
fn degenerate_boundaries_supply_premiums_without_analytic_greeks() {
    let put = OptionSpec::new(OptionKind::Put, 100.0).unwrap();
    let zero_time = Inputs {
        years_to_expiry: 0.0,
        ..INPUTS
    };
    let zero_volatility = Inputs {
        volatility: 0.0,
        ..INPUTS
    };
    for (model, inputs) in [
        (futures(100.0), zero_time),
        (spot(100.0, 0.02), zero_volatility),
        (futures(0.0), INPUTS),
    ] {
        assert_eq!(put.greeks(model, inputs), Err(Error::UndefinedGreeks));
        assert!(put.value(model, inputs).unwrap().premium.is_finite());
    }
}

#[test]
fn invalid_inputs_and_overflow_do_not_affect_repeatability() {
    let call = OptionSpec::new(OptionKind::Call, 1.0).unwrap();
    let model = futures(1.0);
    let original = call.greeks(model, INPUTS).unwrap();
    assert_eq!(
        call.greeks(futures(-1.0), INPUTS),
        Err(Error::InvalidUnderlying)
    );
    assert_eq!(
        call.greeks(spot(1.0, f64::NAN), INPUTS),
        Err(Error::InvalidRate)
    );
    let negative_volatility = Inputs {
        volatility: -0.1,
        ..INPUTS
    };
    assert_eq!(
        call.greeks(model, negative_volatility),
        Err(Error::InvalidVolatility)
    );
    let tiny_volatility = Inputs {
        volatility: 1e-310,
        ..INPUTS
    };
    assert_eq!(call.greeks(model, tiny_volatility), Err(Error::Overflow));
    assert_eq!(call.greeks(model, INPUTS), Ok(original));
}
