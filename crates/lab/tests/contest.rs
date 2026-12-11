use condor_engine::History;
use condor_lab::{ContestError, DEMO_HISTORY, SessionConfig, contest, entrants_from_csv};

const HEADER: &str = "name,timestamp,instrument,side,quantity";

#[test]
fn same_market_yields_repeatable_profit_ranking_and_shared_places() {
    let history = History::from_csv(DEMO_HISTORY).unwrap();
    let csv = format!("{HEADER}\nB,0,1,buy,1\nC,,,hold,\nD,0,1,sell,1\nA,0,1,buy,1");
    let entrants = entrants_from_csv(&csv).unwrap();
    let config = SessionConfig::default();
    let results = contest(&history, config, &entrants).unwrap();
    assert_eq!(results, contest(&history, config, &entrants).unwrap());
    assert_eq!(
        results
            .iter()
            .map(|row| (row.rank, row.name.as_str(), row.stats.pnl))
            .collect::<Vec<_>>(),
        vec![(1, "A", 1090), (1, "B", 1090), (3, "C", 0), (4, "D", -1310)]
    );
    assert!(
        results
            .iter()
            .all(|row| row.stats.initial_equity == config.cash)
    );
}

#[test]
fn malformed_tapes_and_unknown_timestamps_are_rejected() {
    let history = History::from_csv(DEMO_HISTORY).unwrap();
    let invalid = format!("{HEADER}\nA,0,1,buy,-1");
    assert_eq!(
        entrants_from_csv(&invalid),
        Err(ContestError::InvalidRow(2))
    );

    let unknown = format!("{HEADER}\nA,6,1,buy,1\nB,,,hold,");
    let entrants = entrants_from_csv(&unknown).unwrap();
    assert_eq!(
        contest(&history, SessionConfig::default(), &entrants),
        Err(ContestError::UnknownTimestamp {
            name: "A".to_owned(),
            timestamp: 6
        })
    );

    let unsorted = format!("{HEADER}\nA,3,1,buy,1\nA,0,1,sell,1\nB,,,hold,");
    let entrants = entrants_from_csv(&unsorted).unwrap();
    assert_eq!(
        contest(&history, SessionConfig::default(), &entrants),
        Err(ContestError::InvalidEntrant("A".to_owned()))
    );
}

#[test]
fn equal_profit_prefers_lower_drawdown() {
    let history =
        History::from_csv("timestamp,instrument,price_ticks\n0,1,100\n1,1,95\n2,1,100\n3,1,100")
            .unwrap();
    let csv = format!("{HEADER}\nA,0,1,buy,1\nB,2,1,buy,1");
    let entrants = entrants_from_csv(&csv).unwrap();
    let results = contest(&history, SessionConfig::default(), &entrants).unwrap();
    assert_eq!(results[0].stats.pnl, results[1].stats.pnl);
    assert!(results[0].stats.max_drawdown < results[1].stats.max_drawdown);
    assert_eq!(results[0].name, "B");
}
