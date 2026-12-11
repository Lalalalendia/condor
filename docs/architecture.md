# M01 accounting foundation

Scope: one linear futures position, one currency, constant integer minor-unit tick value, in memory. Quotes are integer tick indices, not raw exchange points. Signed tick indices are supported. Quantity is positive. PnL = signed tick delta * tick value * quantity. Clearing transfers PnL into cash and rebases; closing settles only the remainder and releases collateral. Margin updates do not alter cash. Negative equity and free collateral are valid risk states. Clearing IDs are strictly increasing per account; duplicates and out-of-order events are rejected. No persistence or actual exchange calendar yet.

M01 acceptance: exact historical arithmetic example, long/short symmetry, clearing conservation, no duplicate settlement, margin-only deficit, invalid inputs, overflow, atomic failure. GitHub CI on Linux and Windows. No source course materials or chat exports are included.

Next: portfolio with multiple contract IDs, order fills/partial reductions, fees, persistent event journal, deterministic market clock, replay and simulation policies. Broker liquidation rules must be explicit scenario configuration, not universal assumptions. No interface or live broker integration in M01.

## M02 portfolio and virtual market

Portfolio uses one shared cash balance, one position per instrument ID, marks and supplied collateral per holding, signed PnL in minor units. All account mutations use strictly increasing event IDs. Batch clearing is atomic at stored marks; closing settles only the remainder and releases only that holding's collateral. The prototype copies the map before committing each event, so rejected input and overflow leave the prior state unchanged. This is intentionally a small educational account model, not an optimized matching engine. Collateral sums are a simplified scenario policy, not exchange portfolio margin.

The market crate is independent of accounting: integer virtual steps, seeded SplitMix64 per instrument, fixed drift, bounded uniform jitter, explicit one-step shocks, configured price floor and ceiling. No wall clock, feeds, or external dependencies. Given the same seed, instrument configurations and shock schedule, prices repeat. Adding a separate instrument before the first tick does not change existing streams. Uniform jitter uses modulo reduction and hard clipping; this is a teaching model, not a calibrated price distribution. A virtual step is not yet a trading minute. Integration tests connect generated marks to ledger clearing and closing. The next package must add an orchestrator with batch mark updates, partial fills, fees, and a persistent event journal; no automatic liquidation or real exchange rules are implied.

## M03 trading engine

Executed trades are represented by Fill, with execution price, separate valuation mark, quantity, fee, and the total margin of the resulting position. Ledger lots use FIFO with integer tick bases; a partial reduction realizes only the closed quantity since its most recent settlement basis. A reversal closes the old side and creates only its residual on the opposite side. Clearing rebases every open lot, so subsequent exits do not count previously settled profit twice. A fill with a negative fee or collateral is invalid; full close requires zero remaining collateral. Risk-increasing trades and reversals require nonnegative projected free equity. Pure reductions may be executed in deficit; this is a teaching policy, not exchange liquidation logic. All mutation failures leave account state and event sequence unchanged.

The engine registers fixed contract and scenario specifications before the first event, executes immediate orders at the current synthetic mark, applies fixed per-contract fees and margin, advances market time and marks atomically, and exposes an ordered in-memory journal of accepted trades, ticks and clearing. Same initial configuration and action sequence reproduce the same state and journal. The journal includes clearing and fill outcomes but does not yet support durable persistence, restart or independently validated replay. Registration must be reproduced separately. A market step does not automatically clear. No limit orders, order book, spread, slippage, partial executions caused by liquidity, expiration, or automatic liquidation yet. All calculations use virtual money.

## M03B order execution

Terminal wraps the accounting simulator with a synthetic external ladder. A fixed half-spread, spacing, level count (1–32), and quantity per level define bid/ask liquidity around the reference mark. Executions consume available level quantities at the actual level price; one virtual step replenishes the ladder. Mark and execution prices remain distinct. Price bounds constrain the reference mark, not ladder prices. Resting orders compete for external liquidity in arrival-ID order, not a full price-time exchange matching algorithm. No user-to-user matching, real queue placement, latency, or hidden liquidity is modeled.

Market orders and triggered stop-market orders are immediate-or-cancel; a limit order rests until filled, rejected or cancelled. Stops trigger against the current reference mark, not the last execution; a gap can lead to worse execution prices. Each fill incurs fees and margin checks in the existing ledger. No margin is reserved for resting orders: insufficient projected collateral rejects the unfilled remainder at execution time. A level is accepted or rejected as a unit (no search for smaller affordable quantity); previously accepted fills are retained on margin rejection. Unexpected arithmetic/configuration errors roll back the entire submitted operation or market step, using copy-on-write. Order events and the existing simulator's trade/clearing/tick records are in-memory; no durable store or external exchange orders. The direct Simulator API remains a simplified reference-mark execution path for earlier lessons and regression tests; use Terminal for liquidity-aware lessons.

## M04A margin and forced liquidation

Per-contract margin can be changed by a scenario event and is applied to existing and future holdings. Changing collateral does not change cash or equity. Simultaneous tick and margin shocks are applied atomically before resting orders are considered. No risk policy is enabled by default; a scenario may opt into monitoring or automatic liquidation before its first event. The teaching maintenance margin is ceil(total collateral * maintenance basis points / 10000), not a broker or exchange rule. Equity equal to maintenance is not a breach. Report states distinguish full coverage, collateral deficit, maintenance breach and negative equity. Automatic mode activates on strict breach with open positions, cancels working orders, blocks new user orders while active, and attempts reductions at available external book prices with normal fees. It closes available level quantities in ascending instrument-ID order until full collateral coverage is restored or no positions remain. This can close more contracts than a minimum-size algorithm; it is not an optimized liquidation strategy. If liquidity runs out, liquidation remains active and retries on a subsequent step or margin update. Negative equity is preserved rather than silently reset. All ordinary accounting events and forced fills use the existing journal; risk assessments and forced-liquidation outcomes are also exposed in a separate in-memory log. Unexpected errors roll back the entire operation. Expiration, settlement/delivery, persistence, real broker-specific risk formulas and exact portfolio margin remain separate work.

## M04B expiration and delivery

Optional per-contract expiry metadata is configured before the first event. A virtual step applies price and margin shocks, expires all due contracts (ascending ID), then refreshes active books, attempts physical deliveries, evaluates risk and processes remaining orders. Expiration cancels the instrument's working orders and settles the remaining PnL at the final synthetic reference mark without a trade fee or use of the book. Released margin is not income. The final mark is frozen; shocks and new orders for expired instruments are rejected. The clock continues even after all contracts expire. This is a scenario schedule, not the exchange's calendar or official settlement methodology.

Physical delivery uses a nonnegative reference price, integer units per contract and the same linear contract tick-value conversion. Cash consideration is final price times tick value times signed net quantity, with the opposite sign for cash; final VM is separate. Delivery is all-or-nothing. The long receives units against settled cash, subject to both available cash and free derivatives equity. A short must own the required inventory; no automatic borrowing or short sale of spot is invented. Inventory is an independent scenario asset bucket, not counted as derivative collateral or marked-to-market equity. A derivative cash balance therefore excludes the value of delivered assets. Insufficient cash or inventory creates an explicit pending obligation, with no transfer or false receipt; pending obligations cancel working orders and block new orders while unresolved. Attempts repeat after subsequent ticks and clearing, with deterministic ID ordering, no cross-obligation netting. Scenario inventory is seeded before trading. There is no spot market, deposit mechanism, default penalty, or real delivery adapter yet. All obligations, journal records and inventory remain in memory. All changes to a tick are atomic on unexpected errors.

## M05A European option valuation

`condor-options` values a European call or put per unit of the underlying. Black–Scholes–Merton uses a spot price and a continuous dividend yield, which can be set to zero. Black-76 uses a futures price and discounts the expected expiry payoff to an upfront premium. Both models take time to option expiry in years, annualized volatility and a continuously compounded risk-free rate. Rates and volatility use decimals, for example `0.20` for 20%. Sources are [University of Kent lecture notes](https://www.kent.ac.uk/learning/documents/slas-documents/black-scholes-merton.pdf) and [Fischer Black, 1976](https://doi.org/10.1016/0304-405X(76)90024-6).

Strike, underlying price and premium use the same price unit. Intrinsic value is the payoff evaluated at the current underlying price. Time value is premium minus current intrinsic value and may be negative for a European option when carry and discounting reduce the premium. At zero remaining time the premium equals the expiry payoff. At zero volatility it equals the discounted deterministic payoff. The lognormal models require a positive strike and nonnegative underlying price. Zero underlying uses the absorbing-zero limit. A negative underlying price requires a different model.

Valuations use floating-point arithmetic without tick rounding or a contract multiplier. The existing ledger continues to settle cash in integer minor units. Option orders, premium transfers and exercise instructions are separate stages.

## M05B Option Greeks

`OptionSpec::greeks` returns the five analytic sensitivities of the theoretical premium per underlying unit. Delta and gamma refer to the current spot price in Black–Scholes–Merton and to the futures price in Black-76. Vega and rho differentiate with respect to the decimal volatility and risk-free rate. Divide either by 100 for an approximate price change per percentage point. Theta differentiates with respect to elapsed time in years, so theta is the negative of the derivative with respect to time remaining. With a 365-day year, theta divided by 365 gives the corresponding daily approximation.

Black–Scholes–Merton rho holds the spot and dividend yield constant. Black-76 rho holds the quoted futures price constant. In that case the rate enters only through the upfront-premium discount factor, so rho equals minus the remaining years times the premium for both calls and puts. See the [spot formulas](https://github.com/JordiCorbilla/Quantitative-Developer-Reference-Library/blob/main/01-options.md#black-scholes-greek-formula-reference) and [Black-76 formulas](https://drillan.github.io/quantforge/models/black76.html#greeks).

The Greeks API requires positive remaining time, volatility and underlying price. It reports `UndefinedGreeks` at zero and `Overflow` if a sensitivity cannot be represented. The pricing API continues to return expiry payoffs and deterministic premiums at those boundaries.

## M06 Strategy builder

A strategy accepts signed option or linear legs, entry premiums or prices, and a multiplier per contract. Options share one underlying and expiration. It calculates net option debit, theoretical marked and expiry P&L, and quantity-weighted Greeks. Expiry P&L is piecewise linear over nonnegative underlying prices. Break-even output includes isolated prices and zero-P&L intervals, including unbounded intervals. These scenarios do not submit orders or settle cash. Amounts use the price currency, based on the units supplied by the caller.

## M07 Historical futures replay

A CSV stream uses the header `timestamp,instrument,price_ticks`; each timestamp is one atomic frame. The first frame supplies the registered starting prices. Later frames supply exactly one price for each active instrument, within the configured scenario bounds. Timestamps are strictly increasing between frames, and prices are signed integer ticks. The replay clock advances by one step per frame irrespective of timestamp gaps. Contract schedules remain virtual step schedules.

Historical frames replace the mark generator, while the terminal retains its configured synthetic liquidity, fills, margin, expiry, and fee rules. A failed frame rolls back the cursor and terminal. Input data is supplied by the caller, with no external market-data feed or exchange execution assumptions.

## M08 Offline learning

The lab runs a short interactive course on futures P&L, clearing, limit orders, option payoff and delta. The local terminal also accepts market, limit and stop-market orders against a demo timeline or a CSV file. Its inputs are deterministic and the console never calls a network service. The strategy command evaluates a multi-leg expiry scenario without requiring a replay session.

## M09 Trading analytics

The lab reports net equity P&L, cash, unrealized P&L, fees, realized P&L on fills, clearing and expiry variation margin, and delivery cash. Counts distinguish individual executions and contracts filled. Equity drawdown is the largest drop from a previous sampled peak. Sampling occurs at the initial frame and after each accepted operation or historical frame, after any orders in that operation have been processed. The journal is also available as CSV rows with execution timestamps, prices, quantities, fees, and realized P&L. Money is reported in integer minor units throughout.

## M10 Offline competitions

A competition replays the same history and initial settings for each named entrant in a separate account. An entrant's orders execute in timestamp and input order against that account's synthetic book. Scores use final marked equity P&L, then lower maximum equity drawdown. Entrants with equal scores share a place. Input files are local and results are reproducible. The competition mode trusts the entered order tapes and operates on a known dataset. It provides no live matchmaking, hidden prices, or anti-cheat guarantees.

## M11 Local browser round

The `condor-game` binary serves its embedded assets and turn API on IPv4 loopback. Each new round has an independent in-memory session and reveals one scenario quote per accepted command. Buy and sell are market orders through the existing Terminal. Close reduces the position to zero. Wait advances the current position unchanged. The final tick is followed by a market close of any remaining position before the score is calculated. Browser refresh recovers the round while its server process is running.

Players can hold up to four contracts. Both scenarios use a virtual opening balance of ₽1,000, a tick value of ₽1, a one-tick half-spread, ₽0.30 per filled contract and ₽125 collateral per contract. Winning requires meeting the profit target while remaining within the maximum-drawdown limit. Drawdown uses the equity measurements already provided by the lab. Prices and order accounting stay in the Rust engine. Repeated turn submissions are rejected using the current turn number, and failed turns preserve both the session and the visible history.

## M12 Round debrief

Each finished browser round exposes separate results for its profit target and drawdown limit. Its gross result equals final closed P&L plus execution costs and commissions. The execution cost sums each fill's signed difference from its reference mark, multiplied by tick value and quantity. These scenarios fill at best bid or ask, so the cost is the spread paid on each execution.

The lab records the earliest peak and subsequent trough of the largest sampled decline. Portfolio equity is sampled after orders, frames and clearing, so both endpoints can occur within the same replay timestamp. The browser's equity chart plots frame-end values and overlays the actual peak and trough, including samples within a frame.

## M13 Variable market

The variable mission generates a 14-step futures history from a 32-bit round code. The generator uses the existing seeded market with three directional phases, bounded jitter and a pullback in each phase. It feeds an ordinary history to the terminal, so execution and scoring use the same path as the fixed missions. The HTTP server supplies a fresh code when omitted and returns it after the round ends. Starting with that code reproduces the prices and allows an independent set of decisions.

## M14 Compare attempts

Repeating a finished round from its review starts an independent account on the same scenario and price path. The server attaches the source attempt's equity samples and its final net P&L, maximum drawdown and total spread plus commissions. It includes the comparison in the response after the repeat finishes. The quote path and execution rules are shared by both attempts, while each attempt uses only its own actions, fills and ledger. A manually entered code still starts an independent round. Browser refresh restores the comparison while the local server is running.

## M15 Fixed-strategy benchmarks

A finished round includes the player's result and three independent control rounds, all reconstructed using the same mission, seed, starting cash, fees, spread, position limit and normal final closing procedure. The controls are fixed before the first price change: no trades, one long contract held until the end, and one short contract held until the end. Each row reports net P&L, maximum sampled equity drawdown, spread plus fees, and whether both mission thresholds were met. The control policies do not use future information to choose their actions. The benchmarks are calculated on demand only after the player finishes; the live round and journal are never modified. The comparison is not risk-normalized and is not an ex-post optimal strategy. It is an educational reference, not a trading recommendation.

## Local beta

A short tutorial uses the ordinary trading terminal and a three-turn fixed path. Its prompts describe the current situation. The daily mission uses the UTC Unix day as its deterministic input, and a running or repeated attempt retains its original day across midnight. Starting the same daily mission on the same UTC day gives independent accounts the same market.

Browser history stores final summaries in one local-storage entry per completed round. A server namespace and round ID distinguish attempts across restarts. Refreshes cannot duplicate a result. Round snapshots and comparison data remain server-local for the lifetime of the process. Completed history stays in the browser's storage for the address used to open the game.

GitHub CI builds Linux x64 and Windows x64 beta archives with embedded web assets and startup instructions. It extracts each archive and checks the executable from the extracted directory with no Rust tools in its PATH, then uploads it with a SHA-256 checksum.

## M16 Margin-stress mission

The margin mission is an educational fixed path. At step 4, while the quote remains at 107, margin per contract rises from 125 to 400 rubles; at step 8 it returns to 125. The automatic policy uses 75% of total required collateral as the maintenance threshold, not an actual exchange rule. Historical price and margin updates use the same atomic terminal frame, before risk evaluation and order execution. Failed updates preserve the replay cursor and terminal. The browser shows current margin per contract, free equity, maintenance requirement, post-event risk status, cumulative forced contracts and the last trigger's pre-liquidation equity and maintenance. Future margin changes are not sent in the live API. Other missions retain their existing settings. All fills, including liquidation fills, enter normal P&L, fee and drawdown accounting. Drawdown samples are frame-level and command-level, not an intratick reconstruction. Existing mission scoring remains based on profit and drawdown. No real money or live broker connection.

## M17 Options round

The options page uses a scripted futures price, annualized volatility and calendar days remaining. Black-76 values one European Call and Put at a strike of ₽100 and a continuously compounded rate of 5%. The screen shows premium, intrinsic and time value, plus delta, vega per volatility point and theta per day. Model prices are rounded to minor units once before quoting. Option buying and closing use a fixed ₽0.10 half-spread with a ₽0.30 fee. Account and settlement sums use checked integer minor-unit arithmetic.

The player may hold one bought option and can sell it back before expiry. The premium is paid upfront and the position is marked to its model value. At expiry the exact nonnegative cash payoff is credited from integer prices, with no spread, exercise fee or remaining position. The quote history only includes observed steps. The browser restores a live option round while the server is running and saves completed results in the common history.

## M18 Long straddle

The option round uses `condor_options::OptionAccount` for cash, marks and European settlement. One price tick equals one kopeck and the contract multiplier is one. A turn is committed only after all fills, marks and settlements succeed. The player can hold a single long or short option, or one long straddle composed of a Call and a Put. For a straddle the round reports a position quantity of one, with one execution per leg and the usual fee per leg on entry and early close. The ledger cash-settles both series at expiry and the browser shows the total payout for the held legs.

The total entry cost is the sum of both asks and two fees. Expiry break-even prices are the strike minus and plus that amount. The preview uses current asks, and the open position retains the cost paid at entry. At expiry, the net result of holding a straddle is the absolute distance from the strike minus the entry cost. Early exit uses both current bids and two exit fees.
