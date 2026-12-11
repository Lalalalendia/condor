use crate::{Session, SessionConfig, Stats};
use condor_engine::{History, OrderKind, ReplayError};
use condor_ledger::Side;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScheduledOrder {
    pub timestamp: u64,
    pub instrument: u32,
    pub side: Side,
    pub kind: OrderKind,
    pub quantity: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entrant {
    pub name: String,
    pub orders: Vec<ScheduledOrder>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Standing {
    pub rank: usize,
    pub name: String,
    pub stats: Stats,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContestError {
    InvalidHeader,
    InvalidRow(usize),
    InvalidEntrant(String),
    TooFewEntrants,
    UnknownTimestamp { name: String, timestamp: u64 },
    Replay { name: String, error: ReplayError },
}

/// Parse a CSV in which order rows are executed in file order within each timestamp.
/// A `name,,,hold,` row declares an entrant without an order.
pub fn entrants_from_csv(csv: &str) -> Result<Vec<Entrant>, ContestError> {
    let mut lines = csv.lines();
    if lines.next().map(str::trim) != Some("name,timestamp,instrument,side,quantity") {
        return Err(ContestError::InvalidHeader);
    }
    let mut entrants: BTreeMap<String, Vec<ScheduledOrder>> = BTreeMap::new();
    for (index, line) in lines.enumerate() {
        let fields: Vec<_> = line.split(',').map(str::trim).collect();
        let [name, timestamp, instrument, side, quantity] = fields.as_slice() else {
            return Err(ContestError::InvalidRow(index + 2));
        };
        if name.is_empty() || name.chars().any(char::is_control) {
            return Err(ContestError::InvalidRow(index + 2));
        }
        let orders = entrants.entry((*name).to_owned()).or_default();
        if (*timestamp, *instrument, *side, *quantity) == ("", "", "hold", "") {
            continue;
        }
        let order = parse_order(timestamp, instrument, side, quantity)
            .ok_or(ContestError::InvalidRow(index + 2))?;
        orders.push(order);
    }
    Ok(entrants
        .into_iter()
        .map(|(name, orders)| Entrant { name, orders })
        .collect())
}

fn parse_order(
    timestamp: &str,
    instrument: &str,
    side: &str,
    quantity: &str,
) -> Option<ScheduledOrder> {
    let side = match side {
        "buy" => Side::Long,
        "sell" => Side::Short,
        _ => return None,
    };
    let quantity = quantity.parse().ok()?;
    (quantity > 0).then_some(ScheduledOrder {
        timestamp: timestamp.parse().ok()?,
        instrument: instrument.parse().ok()?,
        side,
        kind: OrderKind::Market,
        quantity,
    })
}

/// Run independent virtual accounts under the same starting balance and market tape.
pub fn contest(
    history: &History,
    config: SessionConfig,
    entrants: &[Entrant],
) -> Result<Vec<Standing>, ContestError> {
    if entrants.len() < 2 {
        return Err(ContestError::TooFewEntrants);
    }
    let mut names = BTreeSet::new();
    let timestamps: BTreeSet<_> = history
        .frames()
        .iter()
        .map(|frame| frame.timestamp)
        .collect();
    let mut standings = Vec::with_capacity(entrants.len());
    for entrant in entrants {
        validate_entrant(entrant, &mut names, &timestamps)?;
        let stats = run_entrant(history.clone(), config, &entrant.orders).map_err(|error| {
            ContestError::Replay {
                name: entrant.name.clone(),
                error,
            }
        })?;
        standings.push(Standing {
            rank: 0,
            name: entrant.name.clone(),
            stats,
        });
    }
    rank(&mut standings);
    Ok(standings)
}

fn validate_entrant<'a>(
    entrant: &'a Entrant,
    names: &mut BTreeSet<&'a str>,
    timestamps: &BTreeSet<u64>,
) -> Result<(), ContestError> {
    if entrant.name.trim().is_empty()
        || entrant
            .name
            .chars()
            .any(|character| character.is_control() || character == ',')
        || !names.insert(&entrant.name)
        || entrant
            .orders
            .windows(2)
            .any(|pair| pair[0].timestamp > pair[1].timestamp)
    {
        return Err(ContestError::InvalidEntrant(entrant.name.clone()));
    }
    for order in &entrant.orders {
        if !timestamps.contains(&order.timestamp) {
            return Err(ContestError::UnknownTimestamp {
                name: entrant.name.clone(),
                timestamp: order.timestamp,
            });
        }
    }
    Ok(())
}

fn run_entrant(
    history: History,
    config: SessionConfig,
    orders: &[ScheduledOrder],
) -> Result<Stats, ReplayError> {
    let mut session = Session::new(config.build(history)?)?;
    let mut orders = orders.iter().peekable();
    loop {
        let timestamp = session.replay().frame().timestamp;
        while let Some(order) = orders.next_if(|order| order.timestamp == timestamp) {
            session.submit(order.instrument, order.side, order.kind, order.quantity)?;
        }
        if !session.advance()? {
            return session.stats();
        }
    }
}

fn rank(standings: &mut [Standing]) {
    standings.sort_by(|left, right| {
        right
            .stats
            .pnl
            .cmp(&left.stats.pnl)
            .then(left.stats.max_drawdown.cmp(&right.stats.max_drawdown))
            .then(left.name.cmp(&right.name))
    });
    let mut previous_score = None;
    let mut rank = 0;
    for (index, standing) in standings.iter_mut().enumerate() {
        let score = (standing.stats.pnl, standing.stats.max_drawdown);
        if previous_score != Some(score) {
            rank = index + 1;
            previous_score = Some(score);
        }
        standing.rank = rank;
    }
}
