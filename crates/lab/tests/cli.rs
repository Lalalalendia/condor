use std::{env, fs, process::Command};

#[test]
fn cli_runs_a_local_competition_and_returns_ranked_csv() {
    let path = env::temp_dir().join(format!("condor-lab-contest-{}", std::process::id()));
    fs::create_dir_all(&path).unwrap();
    let prices = path.join("prices.csv");
    let entrants = path.join("entrants.csv");
    fs::write(
        &prices,
        "timestamp,instrument,price_ticks\n0,1,100\n1,1,110\n",
    )
    .unwrap();
    fs::write(
        &entrants,
        "name,timestamp,instrument,side,quantity\nBuyer,0,1,buy,1\nFlat,,,hold,\n",
    )
    .unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_condor-lab"))
        .arg("contest")
        .arg(&prices)
        .arg(&entrants)
        .output();
    fs::remove_dir_all(path).unwrap();
    let result = result.unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let output = String::from_utf8(result.stdout).unwrap();
    assert_eq!(
        output.lines().collect::<Vec<_>>(),
        [
            "rank,name,pnl,max_drawdown,fills",
            "1,Buyer,890,110,1",
            "2,Flat,0,0,0"
        ]
    );
}
