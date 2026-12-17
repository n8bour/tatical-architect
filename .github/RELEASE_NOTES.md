## FM27 Tactical Architect 5.6.0

**Verified on FM27 27.2.1 with Tactical Bible Bridge 0.4.3 (update the bridge plugin from the app for `.fmf` batch schedule import).**

- **Season Schedule Planner, Live Schedule Library & Calendar Fixes** (#26, #28):
  - **Season Schedule Planner & Library**: scans live FM27 fixtures and months (`TeamReference` + `CalendarReference`), classifies every Monday–Sunday week (`Pre-Season`, `No Match`, `1 Match`, `2+ Matches`), reads all loaded Custom `.fmf` + 34 built-in FM27 schedules, and applies any native FM27 schedule in 1 event per week (with slot-by-slot fallback for App/JSON schedules).
  - **Per-Week Overrides & Single-Week Apply**: pick a custom schedule per week row (with `★` highlight and reset/clear-all controls) and apply a single week or all season weeks directly to FM.
  - **Calendar Reliability Fixes**: fixed false-positive match-day detection on *Match Preparation* / *Match Review* sessions, added 2-week overview fallback when *Training › Calendar* is closed, and added read-back verification with single-slot retry.
  - **JSON Schedule Import/Export**: import and export single schedules or schedule packs by session ID or EN/PT name.
- **Bridge Plugin `0.4.3` & Batch `.fmf` Custom Schedule Import** (#27, #28):
  - Embedded `TacticalBibleBridge.dll` `0.4.3` supporting `FM.UI.ApplicationReference` file-list reads and `EventLoadAddOn` imports.
  - One-click **Import All `.fmf` to FM** in the Season Schedule Planner (and `fmb training import-fmf [--dir DIR]`) imports multiple `.fmf` schedules consecutively without closing FM's Load dialog, skipping already-loaded schedules and falling back to scanning FM27's `schedules/` folder on disk with read-back verification.
- **Cross-App FM27 Bridge Speedups** (#29):
  - Replaced fixed post-write sleeps with bounded adaptive read-back polling (`poll_until`) across tactic moves/roles, XI placement (reusing polled tactic state without redundant reads), `create_tactic`, `find_person`, `create_focus`, and calendar commit verification.
  - Batched per-player Focus/OOP/Position `READ`s in Individual Training and added diff-before-write skips across Individual Training, Rest Intensity, and Mentoring Groups (`MG_PROP_NAME` + `MG_PROP_MEMBERS`).

### Installation
Download `FM27-Tactical-Architect-5.6.0-setup.exe` (installer) or `FM27-Tactical-Architect-portable.exe` (runs without installing).
