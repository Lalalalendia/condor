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
