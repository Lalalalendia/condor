use crate::replay_ui::{debug, number};
use condor_options::{Leg, OptionKind, OptionSpec, Strategy};
use std::io::Write;

pub fn strategy(args: &[String], mut output: impl Write) -> Result<(), String> {
    let [price, legs @ ..] = args else {
        return Err("strategy PRICE LEG [LEG ...]".to_owned());
    };
    let legs = legs
        .iter()
        .map(|text| parse_leg(text))
        .collect::<Result<Vec<_>, _>>()?;
    let strategy = Strategy::new(legs).map_err(debug)?;
    writeln!(
        output,
        "Премия к уплате: {}",
        strategy.net_option_debit().map_err(debug)?
    )
    .map_err(debug)?;
    writeln!(
        output,
        "P&L на экспирации: {}",
        strategy.pnl_at_expiry(number(price)?).map_err(debug)?
    )
    .map_err(debug)?;
    for region in strategy.break_evens().map_err(debug)? {
        match region.through {
            Some(end) if region.from == end => writeln!(output, "Безубыточность: {}", region.from),
            Some(end) => writeln!(output, "Безубыточность: {}…{end}", region.from),
            None => writeln!(output, "Безубыточность: от {}", region.from),
        }
        .map_err(debug)?;
    }
    Ok(())
}

fn parse_leg(text: &str) -> Result<Leg, String> {
    let parts: Vec<_> = text.split(':').collect();
    match parts.as_slice() {
        [
            kind @ ("call" | "put"),
            strike,
            premium,
            quantity,
            multiplier,
        ] => {
            let kind = if *kind == "call" {
                OptionKind::Call
            } else {
                OptionKind::Put
            };
            let option = OptionSpec::new(kind, number(strike)?).map_err(debug)?;
            Leg::option(
                option,
                number(premium)?,
                number(quantity)?,
                number(multiplier)?,
            )
            .map_err(debug)
        }
        ["linear", entry, quantity, multiplier] => {
            Leg::linear(number(entry)?, number(quantity)?, number(multiplier)?).map_err(debug)
        }
        _ => Err(format!("некорректная нога {text}")),
    }
}
