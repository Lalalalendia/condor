use crate::Session;
use condor_engine::{OrderKind, Replay};
use condor_ledger::Side;
use std::fmt::Debug;
use std::io::{BufRead, Write};
use std::str::FromStr;

pub fn replay(replay: Replay, input: impl BufRead, mut output: impl Write) -> Result<(), String> {
    let mut session = Session::new(replay).map_err(debug)?;
    writeln!(output, "Команды: show, next, buy ID QTY [limit PRICE|stop PRICE], sell ID QTY [limit PRICE|stop PRICE], cancel ID, clear, stats, fills, quit").map_err(debug)?;
    for line in input.lines() {
        let line = line.map_err(debug)?;
        let words: Vec<_> = line.split_whitespace().collect();
        if words == ["quit"] {
            break;
        }
        match command(&mut session, &words) {
            Ok(Some(message)) => writeln!(output, "{message}").map_err(debug)?,
            Ok(None) => {}
            Err(error) => writeln!(output, "Ошибка: {error}").map_err(debug)?,
        }
        output.flush().map_err(debug)?;
    }
    Ok(())
}

fn command(session: &mut Session, words: &[&str]) -> Result<Option<String>, String> {
    let message = match words {
        [] => return Ok(None),
        ["show"] => {
            let equity = session
                .replay()
                .terminal()
                .simulator()
                .snapshot()
                .map_err(debug)?;
            let frame = session.replay().frame();
            format!(
                "t={} цены={:?} деньги={} капитал={} ГО={}",
                frame.timestamp, frame.prices, equity.cash, equity.equity, equity.collateral
            )
        }
        ["next"] => {
            if session.advance().map_err(debug)? {
                format!("t={}", session.replay().frame().timestamp)
            } else {
                "История закончилась".to_owned()
            }
        }
        ["stats"] => {
            let stats = session.stats().map_err(debug)?;
            format!(
                "P&L={} комиссии={} вариационная маржа={} нереализованный P&L={} макс. просадка={} исполнений={}",
                stats.pnl,
                stats.fees,
                stats.variation_margin,
                stats.unrealized,
                stats.max_drawdown,
                stats.fills
            )
        }
        ["fills"] => format_trades(session),
        ["clear"] => format!("Клиринг: {}", session.clear().map_err(debug)?),
        ["cancel", id] => format!("{:?}", session.cancel(number(id)?).map_err(debug)?),
        [
            direction @ ("buy" | "sell"),
            instrument,
            quantity,
            rest @ ..,
        ] => {
            let side = if *direction == "buy" {
                Side::Long
            } else {
                Side::Short
            };
            let kind = match rest {
                [] => OrderKind::Market,
                ["limit", price] => OrderKind::Limit {
                    price: number(price)?,
                },
                ["stop", trigger] => OrderKind::StopMarket {
                    trigger: number(trigger)?,
                },
                _ => {
                    return Err(
                        "ожидается limit PRICE, stop PRICE или рыночная заявка без цены".to_owned(),
                    );
                }
            };
            let order = session
                .submit(number(instrument)?, side, kind, number(quantity)?)
                .map_err(debug)?;
            format!(
                "Заявка {}: {:?}, остаток {}",
                order.id, order.status, order.remaining
            )
        }
        _ => return Err("неизвестная команда".to_owned()),
    };
    Ok(Some(message))
}

fn format_trades(session: &Session) -> String {
    use std::fmt::Write;
    let mut output = "timestamp,event,instrument,side,price_ticks,quantity,fee,realized".to_owned();
    for row in session.trades() {
        let fill = row.fill;
        let _ = write!(
            output,
            "\n{},{},{},{:?},{},{},{},{}",
            row.timestamp,
            row.event,
            fill.instrument,
            fill.side,
            fill.price,
            fill.quantity,
            row.receipt.fee,
            row.receipt.realized
        );
    }
    output
}

pub(crate) fn number<T: FromStr>(text: &str) -> Result<T, String> {
    text.parse()
        .map_err(|_| format!("некорректное число {text}"))
}

pub(crate) fn debug(error: impl Debug) -> String {
    format!("{error:?}")
}
