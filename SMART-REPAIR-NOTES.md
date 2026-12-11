# Smart Repair — development preview

Base source: OffGrid Launcher 1.6.30 (ZeroTier Native Helper).

## Included in this preview

The existing Diagnostics window now includes a read-only Smart Repair analysis of `logs/latest.log` and the newest file in `crash-reports`. It reports recognized signatures, a short evidence excerpt, severity, and a suggested next check.

## Safety boundaries

- No files are changed, deleted, moved, or disabled by Smart Repair.
- No automatic mod removal or version replacement is performed.
- Recommendations are heuristic, not a guaranteed diagnosis.
- Existing snapshot behavior remains unchanged; worlds remain excluded from snapshots.
- ZeroTier implementation and command contracts were not modified.

## Build / verification

Run `npm install`, then `npm run build`, then `npm run tauri build` on a Windows development machine with the Tauri/Rust toolchain installed. This environment did not have `node_modules`, Cargo, or Rust installed, so compilation has not been verified here.

## Next Smart Repair work

1. Expand parser coverage using real crash reports from supported loaders.
2. Add a guided repair flow with explicit user confirmation and pre-change snapshots.
3. Keep each proposed action reversible and report exactly which files would change.
