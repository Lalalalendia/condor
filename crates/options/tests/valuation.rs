use condor_options::{Error, Inputs, OptionKind, OptionSpec, PricingModel};

const INPUTS: Inputs = Inputs {
    years_to_expiry: 1.0,
    volatility: 0.20,
    risk_free_rate: 0.05,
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

fn call(strike: f64) -> OptionSpec {
    OptionSpec::new(OptionKind::Call, strike).unwrap()
}

fn put(strike: f64) -> OptionSpec {
    OptionSpec::new(OptionKind::Put, strike).unwrap()
}

fn close_to(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < 1e-10,
        "expected {expected}, got {actual}"
    );
}

#[test]
fn black_scholes_reference_at_the_money() {
    let call = call(100.0).value(spot(100.0, 0.0), INPUTS).unwrap();
    let put = put(100.0).value(spot(100.0, 0.0), INPUTS).unwrap();

    close_to(call.premium, 10.45058357218555);
    close_to(put.premium, 5.573526022256964);
    assert_eq!(call.intrinsic_value, 0.0);
    assert_eq!(call.time_value, call.premium);
}

#[test]
fn dividend_adjusted_reference_prices_and_parity() {
    let inputs = Inputs {
        years_to_expiry: 1.25,
        volatility: 0.30,
        risk_free_rate: 0.04,
    };
    let model = spot(100.0, 0.015);
    let call = call(105.0).value(model, inputs).unwrap();
    let put = put(105.0).value(model, inputs).unwrap();

    close_to(call.premium, 12.336270020777334);
    close_to(put.premium, 14.072890818574585);
    let parity = 100.0 * (-0.015_f64 * 1.25).exp() - 105.0 * (-0.04_f64 * 1.25).exp();
    close_to(call.premium - put.premium, parity);
    assert_eq!(put.intrinsic_value, 5.0);
    close_to(put.time_value, put.premium - 5.0);
}

#[test]
fn black_76_reference_prices_and_discounted_parity() {
    let inputs = Inputs {
        years_to_expiry: 0.5,
        volatility: 0.30,
        risk_free_rate: 0.04,
    };
    let model = futures(90.0);
    let call = call(100.0).value(model, inputs).unwrap();
    let put = put(100.0).value(model, inputs).unwrap();

    close_to(call.premium, 3.9108293046423697);
    close_to(put.premium, 13.712816037709928);
    close_to(call.premium - put.premium, -10.0 * (-0.02_f64).exp());
}

#[test]
fn models_agree_for_a_futures_price_implied_by_spot_carry() {
    let implied_futures = 100.0 * (0.05_f64 - 0.02).exp();
    for kind in [OptionKind::Call, OptionKind::Put] {
        let option = OptionSpec::new(kind, 105.0).unwrap();
        let spot_quote = option.value(spot(100.0, 0.02), INPUTS).unwrap();
        let futures_quote = option.value(futures(implied_futures), INPUTS).unwrap();
        close_to(spot_quote.premium, futures_quote.premium);
    }
}

#[test]
fn at_expiry_premiums_equal_payoffs_for_both_models() {
    let inputs = Inputs {
        years_to_expiry: 0.0,
        ..INPUTS
    };
    let cases = [(0.0, 0.0, 100.0), (100.0, 0.0, 0.0), (125.0, 25.0, 0.0)];
    for (price, call_payoff, put_payoff) in cases {
        for model in [spot(price, 0.02), futures(price)] {
            for (option, payoff) in [(call(100.0), call_payoff), (put(100.0), put_payoff)] {
                let quote = option.value(model, inputs).unwrap();
                assert_eq!(option.intrinsic_value(price), Ok(payoff));
                assert_eq!(quote.premium, payoff);
                assert_eq!(quote.intrinsic_value, payoff);
                assert_eq!(quote.time_value, 0.0);
            }
        }
    }
}

#[test]
fn zero_volatility_prices_the_deterministic_payoff() {
    let inputs = Inputs {
        volatility: 0.0,
        ..INPUTS
    };
    let spot_call = call(100.0).value(spot(100.0, 0.0), inputs).unwrap();
    let spot_put = put(100.0).value(spot(100.0, 0.0), inputs).unwrap();
    let futures_put = put(100.0).value(futures(80.0), inputs).unwrap();

    close_to(spot_call.premium, 100.0 * (1.0 - (-0.05_f64).exp()));
    assert_eq!(spot_put.premium, 0.0);
    close_to(futures_put.premium, 20.0 * (-0.05_f64).exp());
}

#[test]
fn zero_underlying_uses_the_discounted_strike_for_a_put() {
    for model in [spot(0.0, 0.02), futures(0.0)] {
        assert_eq!(call(100.0).value(model, INPUTS).unwrap().premium, 0.0);
        let put = put(100.0).value(model, INPUTS).unwrap();
        close_to(put.premium, 100.0 * (-0.05_f64).exp());
    }
}

#[test]
fn negative_rates_and_negative_european_time_value_are_preserved() {
    let inputs = Inputs {
        volatility: 0.05,
        ..INPUTS
    };
    let spot_put = put(100.0).value(spot(50.0, 0.0), inputs).unwrap();
    close_to(spot_put.premium, 45.122942450071406);
    assert_eq!(spot_put.intrinsic_value, 50.0);
    assert!(spot_put.time_value < 0.0);

    let negative_rate = Inputs {
        risk_free_rate: -0.02,
        ..INPUTS
    };
    let model = futures(110.0);
    let futures_call = call(100.0).value(model, negative_rate).unwrap();
    let futures_put = put(100.0).value(model, negative_rate).unwrap();
    close_to(
        futures_call.premium - futures_put.premium,
        10.0 * 0.02_f64.exp(),
    );
}

#[test]
fn far_out_of_the_money_premium_keeps_the_normal_tail() {
    let inputs = Inputs {
        volatility: 0.05,
        ..INPUTS
    };
    let quote = call(100.0).value(spot(50.0, 0.0), inputs).unwrap();
    let expected = 9.634134978901285e-39;
    assert!((quote.premium / expected - 1.0).abs() < 1e-9);
}

#[test]
fn validation_rejects_nonfinite_inputs_and_negative_lognormal_prices() {
    for strike in [-1.0, 0.0, f64::NAN, f64::INFINITY] {
        assert_eq!(
            OptionSpec::new(OptionKind::Put, strike),
            Err(Error::InvalidStrike)
        );
    }
    let option = call(100.0);
    for price in [-1.0, f64::NAN, f64::INFINITY] {
        assert_eq!(
            option.value(futures(price), INPUTS),
            Err(Error::InvalidUnderlying)
        );
    }
    for value in [-1.0, f64::NAN, f64::INFINITY] {
        let invalid_time = Inputs {
            years_to_expiry: value,
            ..INPUTS
        };
        let invalid_volatility = Inputs {
            volatility: value,
            ..INPUTS
        };
        assert_eq!(
            option.value(spot(100.0, 0.0), invalid_time),
            Err(Error::InvalidTime)
        );
        assert_eq!(
            option.value(futures(100.0), invalid_volatility),
            Err(Error::InvalidVolatility)
        );
    }
    assert_eq!(
        option.value(spot(100.0, f64::NAN), INPUTS),
        Err(Error::InvalidRate)
    );
    let invalid_rate = Inputs {
        risk_free_rate: f64::INFINITY,
        ..INPUTS
    };
    assert_eq!(
        option.value(futures(100.0), invalid_rate),
        Err(Error::InvalidRate)
    );
}

#[test]
fn overflow_is_an_error_and_valuation_can_be_repeated() {
    let option = call(100.0);
    let model = futures(100.0);
    let first = option.value(model, INPUTS).unwrap();
    let inputs = Inputs {
        risk_free_rate: -1_000.0,
        ..INPUTS
    };
    assert_eq!(option.value(model, inputs), Err(Error::Overflow));
    assert_eq!(option.value(model, INPUTS), Ok(first));
}
