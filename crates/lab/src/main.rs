use condor_engine::History;
use condor_lab::{
    DEMO_HISTORY, SessionConfig, contest, entrants_from_csv, learn, replay, strategy,
};
use std::io::Write;
use std::{env, fs, io, process::ExitCode};

fn main() -> ExitCode {
    let args: Vec<_> = env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[String]) -> Result<(), String> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    match args {
        [mode] if mode == "learn" => learn(stdin.lock(), stdout.lock()).map_err(|error| error.to_string()),
        [mode, legs @ ..] if mode == "strategy" => strategy(legs, stdout.lock()),
        [mode, files @ ..] if mode == "replay" && files.len() <= 1 => {
            let csv = match files {
                [path] => fs::read_to_string(path).map_err(|error| error.to_string())?,
                _ => DEMO_HISTORY.to_owned(),
            };
            let history = History::from_csv(&csv).map_err(|error| format!("{error:?}"))?;
            let session = SessionConfig::default().build(history).map_err(|error| format!("{error:?}"))?;
            replay(session, stdin.lock(), stdout.lock())
        }
        [mode, prices, orders] if mode == "contest" => show_contest(prices, orders, stdout.lock()),
        _ => Err("Использование: condor-lab learn | replay [prices.csv] | strategy PRICE LEG [LEG ...] | contest prices.csv entrants.csv".to_owned()),
    }
}

fn show_contest(prices: &str, orders: &str, mut output: impl Write) -> Result<(), String> {
    let prices = fs::read_to_string(prices).map_err(|error| error.to_string())?;
    let orders = fs::read_to_string(orders).map_err(|error| error.to_string())?;
    let history = History::from_csv(&prices).map_err(|error| format!("{error:?}"))?;
    let entrants = entrants_from_csv(&orders).map_err(|error| format!("{error:?}"))?;
    let standings = contest(&history, SessionConfig::default(), &entrants)
        .map_err(|error| format!("{error:?}"))?;
    writeln!(output, "rank,name,pnl,max_drawdown,fills").map_err(|error| error.to_string())?;
    for standing in standings {
        let stats = standing.stats;
        writeln!(
            output,
            "{},{},{},{},{}",
            standing.rank, standing.name, stats.pnl, stats.max_drawdown, stats.fills
        )
        .map_err(|error| error.to_string())?;
    }
    Ok(())
}
