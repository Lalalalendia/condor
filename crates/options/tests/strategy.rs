use condor_options::{
    BreakEven, Error, Inputs, Leg, OptionKind, OptionSpec, PricingModel, Strategy,
};

fn leg(kind: OptionKind, strike: f64, premium: f64, quantity: i32) -> Leg {
    Leg::option(
        OptionSpec::new(kind, strike).unwrap(),
        premium,
        quantity,
        10,
    )
    .unwrap()
}

fn point(price: f64) -> BreakEven {
    BreakEven {
        from: price,
        through: Some(price),
    }
}

#[test]
fn bull_call_spread_has_capped_profit_and_one_break_even() {
    let spread = Strategy::new(vec![
        leg(OptionKind::Call, 100.0, 7.0, 1),
        leg(OptionKind::Call, 110.0, 3.0, -1),
    ])
    .unwrap();
    assert_eq!(spread.net_option_debit(), Ok(40.0));
    assert_eq!(spread.pnl_at_expiry(95.0), Ok(-40.0));
    assert_eq!(spread.pnl_at_expiry(125.0), Ok(60.0));
    assert_eq!(spread.break_evens(), Ok(vec![point(104.0)]));
}

#[test]
fn straddle_has_two_break_evens_including_the_unbounded_segment() {
    let strategy = Strategy::new(vec![
        leg(OptionKind::Call, 100.0, 6.0, 1),
        leg(OptionKind::Put, 100.0, 4.0, 1),
    ])
    .unwrap();
    assert_eq!(strategy.break_evens(), Ok(vec![point(90.0), point(110.0)]));
    assert_eq!(strategy.pnl_at_expiry(100.0), Ok(-100.0));
}

#[test]
fn zero_cost_payoff_reports_contiguous_zero_ranges() {
    let call = Strategy::new(vec![leg(OptionKind::Call, 100.0, 0.0, 1)]).unwrap();
    assert_eq!(
        call.break_evens(),
        Ok(vec![BreakEven {
            from: 0.0,
            through: Some(100.0)
        }])
    );
    let put = Strategy::new(vec![leg(OptionKind::Put, 100.0, 0.0, 1)]).unwrap();
    assert_eq!(
        put.break_evens(),
        Ok(vec![BreakEven {
            from: 100.0,
            through: None
        }])
    );
}

#[test]
fn covered_call_aggregates_linear_pnl_and_signed_option_greeks() {
    let short_call = leg(OptionKind::Call, 100.0, 4.0, -1);
    let covered = Strategy::new(vec![Leg::linear(95.0, 1, 10).unwrap(), short_call]).unwrap();
    assert_eq!(covered.net_option_debit(), Ok(-40.0));
    assert_eq!(covered.pnl_at_expiry(130.0), Ok(90.0));
    let model = PricingModel::Black76 {
        futures_price: 95.0,
    };
    let inputs = Inputs {
        years_to_expiry: 1.0,
        volatility: 0.20,
        risk_free_rate: 0.05,
    };
    let option = OptionSpec::new(OptionKind::Call, 100.0).unwrap();
    assert_eq!(
        covered.marked_pnl(model, inputs),
        Ok(-10.0 * (option.value(model, inputs).unwrap().premium - 4.0))
    );
    let net = covered.greeks(model, inputs).unwrap();
    let call = option.greeks(model, inputs).unwrap();
    assert_eq!(net.delta, 10.0 - 10.0 * call.delta);
    assert_eq!(net.gamma, -10.0 * call.gamma);
    assert_eq!(net.vega, -10.0 * call.vega);
    assert_eq!(net.theta, -10.0 * call.theta);
    assert_eq!(net.rho, -10.0 * call.rho);
}

#[test]
fn invalid_inputs_and_overflow_leave_the_strategy_reusable() {
    assert_eq!(Strategy::new(vec![]), Err(Error::InvalidLeg));
    assert_eq!(Leg::linear(25.0, 0, 10), Err(Error::InvalidLeg));
    assert_eq!(Leg::linear(-5.0, 1, 10), Err(Error::InvalidLeg));
    let strategy = Strategy::new(vec![Leg::linear(0.0, 1, 10).unwrap()]).unwrap();
    assert_eq!(strategy.pnl_at_expiry(f64::MAX), Err(Error::Overflow));
    assert_eq!(strategy.pnl_at_expiry(-1.0), Err(Error::InvalidUnderlying));
    assert_eq!(strategy.pnl_at_expiry(5.0), Ok(50.0));
}
