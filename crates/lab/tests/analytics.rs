use condor_engine::{History, OrderKind};
use condor_lab::{DEMO_HISTORY, Session, SessionConfig};
use condor_ledger::Side;

fn session() -> Session {
    let history = History::from_csv(DEMO_HISTORY).unwrap();
    Session::new(SessionConfig::default().build(history).unwrap()).unwrap()
}

#[test]
fn fees_clearing_and_fill_pnl_reconcile_to_equity() {
    let mut session = session();
    session.submit(1, Side::Long, OrderKind::Market, 2).unwrap();
    assert!(session.advance().unwrap());
    assert_eq!(session.clear().unwrap(), -1200);
    assert!(session.advance().unwrap());
    session
        .submit(1, Side::Short, OrderKind::Market, 1)
        .unwrap();
    let stats = session.stats().unwrap();
    assert_eq!(stats.fees, 30);
    assert_eq!(stats.variation_margin, -1200);
    assert_eq!(stats.realized_fills, 1200);
    assert_eq!(stats.unrealized, 1300);
    assert_eq!(stats.pnl, 1270);
    assert_eq!(stats.ending_equity, 101_270);
    assert_eq!(stats.fills, 2);
    assert_eq!(stats.contracts, 3);
    assert_eq!(stats.max_drawdown, 1220);
    let window = session.worst_drawdown().unwrap();
    assert_eq!(window.amount(), stats.max_drawdown);
    assert_eq!((window.peak.timestamp, window.peak.equity), (0, 100_000));
    assert_eq!((window.trough.timestamp, window.trough.equity), (1, 98_780));
    assert_eq!(
        session
            .trades()
            .map(|row| row.timestamp)
            .collect::<Vec<_>>(),
        vec![0, 2]
    );
}

#[test]
fn failed_order_and_observations_do_not_mutate_statistics() {
    let mut session = session();
    let initial = session.stats().unwrap();
    assert_eq!(session.worst_drawdown(), None);
    assert!(
        session
            .submit(99, Side::Long, OrderKind::Market, 1)
            .is_err()
    );
    assert_eq!(session.stats().unwrap(), initial);
    assert!(session.trades().next().is_none());
}
