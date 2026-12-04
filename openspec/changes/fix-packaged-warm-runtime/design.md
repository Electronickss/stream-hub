# Design

## Root Cause

`App::start_refresh` runs `load_data_with_services` inside a Tokio runtime. That function calls the synchronous `WarmDiscoveryRunner::run`. `NetworkWarmRunner::run` then created another Tokio runtime and called `block_on` on the same thread, which Tokio rejects.

The GUI tests use a mock warm runner, so they did not exercise `NetworkWarmRunner`. The packaged app did.

## Fix

`NetworkWarmRunner::run` now runs its runtime on a scoped worker thread. The refresh runtime waits for the worker instead of nesting another runtime on its own thread. Warm passes that already run on their own thread keep working, at the cost of one extra thread per network warm pass.

## Verification

- Regression test starts a Tokio runtime, calls `NetworkWarmRunner::run` inside it, and expects an empty bounded pass without a panic.
- Debug app launched with isolated data loads the schedule and shows games.
- Full workspace gate and local packaged DMG check run before release.
