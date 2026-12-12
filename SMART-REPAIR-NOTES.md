# Smart Repair 1.7.0 — Mod Attribution preview

Base source: OffGrid Launcher 1.6.30 with the previously tested Smart Repair v2 changes.

## Added in v3

- Parses Java stack frames and normalizes common `knot//`, `TRANSFORMER/modid@version/`, `BOOTSTRAP/`, and `LOADER/` prefixes.
- Converts class names into `.class` archive paths and searches local mod JAR contents for an exact class match (also accepts multi-release JAR paths).
- Reads common Fabric, Quilt (including nested `quilt_loader`/`metadata` fields), Forge, NeoForge and legacy Forge metadata files to show mod ID, display name and version when available.
- Shows the exact matched class and owning JAR in the diagnostics panel.
- Labels class ownership separately from root-cause certainty. The mod that contains a stack-frame class may be a dependency or a downstream participant rather than the cause.
- Keeps all actions read-only; no mod is disabled, removed, updated or replaced.

## Safety and limitations

- JAR files are inspected as ZIP archives; no files are extracted to disk or modified.
- Invalid/unreadable JARs and missing metadata are skipped; their filename can still be displayed if a class match exists.
- Metadata parsing is intentionally lightweight and supports common fields, not every custom loader metadata schema.
- Stack traces can omit, transform, or obfuscate class names; in those cases attribution may not find an owner.
- This version does not yet build a full dependency graph or prove causality.

## Verification status

- Source-level consistency checks and ZIP integrity check completed.
- Rust/Cargo compilation and TypeScript build were not run in this environment.
- Build this source through the existing GitHub Actions workflow. Keep the previous 1.7.0 artifact/release as rollback until the new installer is tested.

## Next step

Validate against real Fabric, Forge and NeoForge crash reports, then build a loader-aware dependency/causality view before adding any repair actions.

## 1.7.1 diagnostic refinement

- Mixin failures can identify their Mixin class in the error message rather than a third-party Java stack frame. The analyzer now extracts `config:MixinClass from mod <id>` references and confirms the class entry and Mixin config exist in that mod's JAR.
- Generic `OpenGL` capability text is no longer treated as a graphics failure.
- Warning-only `ClassNotFoundException` lines are not promoted to a missing-class finding unless an error/fatal line or crash cause supports it.
- Added Rust unit tests for Mixin-reference extraction and OpenGL capability false-positive suppression.
- Build and test status: not executed here; run the existing GitHub Actions workflow before installing.

## 1.7.2 Mixin parser correction

- Corrected Mixin failure parsing to accept the actual Fabric/Sponge log syntax `config.json:MixinClass from mod <id>` both inside a bracketed Mixin reference and in `Mixin apply for mod ... failed ...` lines.
- Added a regression test using the exact format from the user's Minecraft 1.21.1/Fabric 0.20.1 log.
- Existing WARN-only ClassNotFoundException filtering remains in place; the Adorn optional-target warning must not be promoted as the crash cause.
- Build and test status: not executed here. Run GitHub Actions before installing.

## 1.7.3 build fix

The `if let Some(class_name) = matched_class` binding now supplies `matched_class: class_name` to `ModCandidate`, unwrapping the Option safely without panic.

## 1.7.4 UI and crash flow

Diagnostics is a full-size workspace with fixed header, scrollable content and fixed action footer. After a non-zero Minecraft process exit, the launcher automatically opens diagnostics for that exact instance. No build files are modified.
