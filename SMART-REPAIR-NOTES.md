# Smart Repair 1.7.0 — Intelligent Diagnosis preview

Base source: OffGrid Launcher 1.6.30 (ZeroTier Native Helper).

## Added in this iteration

- Adds a concise primary-signal summary to the diagnostics panel.
- Extracts non-platform Java stack frames from the latest log and crash report.
- Compares package/class names in those frames against local JAR filenames to surface possible mod candidates.
- Shows confidence as a heuristic level and explicitly labels filename matches as candidates, not proof of fault.
- Keeps multiple detected signatures visible instead of suppressing secondary findings.
- Adds Rust unit tests for a Mixin-to-local-JAR candidate match and a clean log with no invented cause.

## Safety boundaries

- Analysis is read-only. No JAR, config, world, log, or launcher file is changed by Smart Repair.
- No mod is automatically disabled, removed, replaced, or updated.
- A package/JAR filename match is only a lead for manual review; it does not prove that a mod caused the crash.
- Existing snapshot behavior remains unchanged; worlds remain excluded from snapshots.
- ZeroTier implementation and command contracts were not modified.

## Verification status

- ZIP integrity and source-level consistency checks completed.
- Rust/Cargo compilation and TypeScript production build have not been run in this environment because Rust/Cargo and the project's installed Node dependencies are unavailable.
- Run `npm install`, `npm run build`, and `npm run tauri build` on Windows with the Tauri/Rust toolchain installed before using this preview as a release build.

## Next work

1. Test the parser against real Fabric, Forge, and NeoForge crash reports.
2. Improve mod attribution with loader metadata and Modrinth project mappings where available.
3. Add guided repair actions only after the diagnostic confidence and rollback workflow are validated.
