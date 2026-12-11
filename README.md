# CONDOR

Educational derivatives simulator. Virtual money only; no real orders or broker credentials.

M01: exact fixed-point futures accounting, clearing and collateral. M02: deterministic market clock and synthetic scenarios. M03: order execution and terminal. M04: margin stress and liquidation policies. M05: options pricing and Greeks. M06: strategy builder. M07: historical replay. M08: lessons. M09: analytics. M10: competitions.

Run `cargo test --workspace --locked`. See `AGENTS.md` and `docs/architecture.md`.

M02 adds a shared multi-contract portfolio and reproducible, seeded synthetic market scenarios. See the architecture notes for limitations.

M03 adds FIFO trading, reductions/reversals, fees and a virtual session journal. Immediate execution at the synthetic mark is a deliberate first-stage model.

M03B adds a synthetic order book, market/limit/stop-market orders, spread and partial executions. See the architecture notes for execution assumptions.

M04A adds scenario margin shocks, maintenance checks, monitor/automatic risk policies, and liquidity-limited forced reductions.

M04B adds scheduled futures expiration, final cash settlement and explicit physical-delivery obligations and inventory transfers.

M05A adds European call and put valuations with Black–Scholes–Merton for spot and Black-76 for futures.

M05B adds analytic delta, gamma, vega, theta and rho for both valuation models.

M06 adds multi-leg option strategies with payoff, marked P&L, aggregated Greeks and break-even regions.

M07 replays caller-supplied historical futures prices through the existing virtual terminal.

M08 adds interactive lessons, an offline replay terminal and a strategy calculator.

Run `cargo run --locked -p condor-lab -- learn` for the course. Use `replay` for the demo or `replay prices.csv` for a local CSV. For a bull call spread, run `cargo run --locked -p condor-lab -- strategy 115 call:100:7:1:10 call:110:3:-1:10`. Option legs are `kind:strike:premium:quantity:multiplier`; linear legs are `linear:entry:quantity:multiplier`. Negative quantities describe short legs.

M09 adds equity and trade analytics to replay. Use `stats` for the summary and `fills` for execution CSV.

M10 adds offline competitions. Run `cargo run --locked -p condor-lab -- contest prices.csv entrants.csv`. The order tape starts with `name,timestamp,instrument,side,quantity`, then one `buy` or `sell` market order per row. Use `name,,,hold,` to enter without trading. Order timestamps must occur in the history. The leaderboard ranks P&L first and lower drawdown second.

M11 adds an offline browser game with two turn-based futures scenarios. Start it with `cargo run --locked -p condor-game` and open [127.0.0.1:8765](http://127.0.0.1:8765). Choose orders as each price is revealed, then compare your closed P&L and drawdown with the mission targets. Use `-- --port PORT` to choose another local port.

M12 shows the profit and drawdown decisions, execution costs and worst drawdown after a browser round. Toggle the chart between quotes and equity, or jump to the drawdown from the review.

M13 adds the variable market mission. Each new round generates a price path. Use the code shown after finishing to repeat that market or share the challenge.

M14 compares two attempts on the same market. Repeat a completed round from its review to compare P&L, drawdown and costs and overlay both equity curves.

M15 compares the finished browser round against three fixed controls on the identical market: no trading, one long contract held to the end, and one short contract held to the end. All controls run through the same virtual execution and accounting engine.

## Local beta

The browser opens with a three-turn tutorial for a new player. The daily market is shared by date in UTC, and the browser keeps a history of completed rounds.

Download the Linux x64 or Windows x64 archive from a successful GitHub Actions run. Unpack it, launch the executable and open the local address it prints. Each archive contains `START.txt`; its SHA-256 file is included in the Actions artifact.

M16 adds a margin-stress mission: a scenario raises collateral while the price is unchanged, with the existing automatic liquidation policy and visible margin reserve, minimum requirement and liquidation explanation.

M17 adds an option round at `/options`. Buy a Call or Put, observe the impact of volatility and time on Black-76 premiums, then close the position or let it settle at expiry.

M18A consolidates the existing option game on `OptionAccount`, adds short Call/Put positions and seller collateral, exposes all five Greeks, and reconciles each observed premium change by price, time and volatility. See `docs/option-game.md`.

The long straddle buys a Call and a Put with the same strike in a single action. The ticket gives the total entry cost and both expiry break-even prices.

Play the same option position in both scenarios. They share the starting quotes and volatility path. In the flat case the futures price stays at the strike through expiry.
