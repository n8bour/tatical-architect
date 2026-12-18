## FM27 Tactical Architect 5.7.0

**Verified on FM27 27.2.1.2536568 with Tactical Bible Bridge 0.4.5 (reinstall the plugin from *Settings › Integrations* and restart FM27 if updating from 0.4.3/0.4.4).**

- **Training & Season Planning**:
  - Freedom78 season schedule planner with whole-week apply, read-back verification, and youth team support (`--youth` in `fmb` / team selector in the app; youth staff remain in charge when applying).
  - Live FM27 **Tactical Effectiveness** reading to weight Tactical Understanding training priorities toward the weakest areas, plus **friendly day suggestions** to book by hand before the opener and around fixtures.
  - Updated **ZaZ FM27 rest rules** and TU areas weighted by tested points.
  - **Mentoring fixes**: groups of 3 built from FM27's live eligible player pool (works for any save or team), writes `MG_PROP_MEMBERS` (`1919492167`) before `MG_EV_EDIT` (`64`) so FM27 `27.2.1` persists members, discovers existing groups via `UIKEYS` fallback, updates existing groups in place (deleting extras), and adds a **Delete in FM** button.
- **Tactics, Role Fit & Scouting**:
  - FM27's 21 tactical tweaks with greyed-out and clash rules, plus tactic switching-cost warnings when changing shape or instructions.
  - Per-position FM27 engine role-fit weights and in-possession-led familiarity.
  - FM27 engine-physicals scouting preset and set-piece notes/test tips.
- **Bridge 0.4.5 & Architecture Hardening**:
  - Split `Plugin.cs` into modular files, fixed `RunOnMain` `ManualResetEventSlim` timeout-disposal race, and replaced per-write `Thread.Sleep` cleanup threads with `DeferredCloses` drained in `Update()`.
  - Prevented mutating bridge command retries after timeout/EOF, typed backend errors with `thiserror`, removed global `FIT_MODE` atomic, split large core/UI modules, memoized expensive render analyses, centralized theme colors into `pal::`, and gated `clippy -D warnings` in CI.

### Installation
Download `FM27-Tactical-Architect-5.7.0-setup.exe` (installer) or `FM27-Tactical-Architect-5.7.0-portable.exe` (runs without installing).
