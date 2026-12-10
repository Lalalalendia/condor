# Engineering rules

One main branch, scoped PRs, no direct pushes after bootstrap. Do not merge before CI success. No real trading, credentials, or private course/chat content in this public repository.

Domain crates must not depend on UI, network, or databases. Use checked integer minor-unit arithmetic for settled money; document units and rounding. Separate simulation assumptions from exchange/broker rules. Tests must cover negative inputs, overflow, replay and atomic failure. Production Rust files: target 400 lines, hard limit 600; tests target 800, hard limit 1000. Clippy cognitive complexity 20; functions max 80 lines via Clippy, warnings denied. No unsafe. Future fan-out enforcement requires an explicit dependency graph; do not claim it exists yet.
