# M01 accounting foundation

Scope: one linear futures position, one currency, constant integer minor-unit tick value, in memory. Quotes are integer tick indices, not raw exchange points. Signed tick indices are supported. Quantity is positive. PnL = signed tick delta * tick value * quantity. Clearing transfers PnL into cash and rebases; closing settles only the remainder and releases collateral. Margin updates do not alter cash. Negative equity and free collateral are valid risk states. Clearing IDs are strictly increasing per account; duplicates and out-of-order events are rejected. No persistence or actual exchange calendar yet.

M01 acceptance: exact historical arithmetic example, long/short symmetry, clearing conservation, no duplicate settlement, margin-only deficit, invalid inputs, overflow, atomic failure. GitHub CI on Linux and Windows. No source course materials or chat exports are included.

Next: portfolio with multiple contract IDs, order fills/partial reductions, fees, persistent event journal, deterministic market clock, replay and simulation policies. Broker liquidation rules must be explicit scenario configuration, not universal assumptions. No interface or live broker integration in M01.
