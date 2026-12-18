## FM27 Tactical Architect 5.6.2

**Verified on FM27 27.2.1 with Tactical Bible Bridge 0.4.3 (no plugin update needed if already on 0.4.3).**

- **2.5× Faster Save Reading (Single-Pass `fmsave` Export)**:
  - `Read Save` now runs a single-pass `fmsave` export (managed squad + full 100k+ scouting DB in one `.fm` decompression instead of decompressing the save twice back-to-back), paired with a direct column CSV writer (~3.6× faster CSV output).
  - Caches the working `fmsave`/Python runner per session, prefers offline `uvx --offline` before online fallback, and defers the 24h background `fmsave` update check by 60 seconds after launch so it never contends with initial save reads.
- **Training Schedule Apply Fixes & Speedups**:
  - Removed invalid FM27 calendar session ID `109` (which FM27 rejected on live calendars, causing pre-match slot edits to fail and trigger slow retries) and replaced it with live-verified Match Preparation sessions (`101` Ball Progression / `102` Final Third, keeping `109` aliased to `101` for legacy JSON imports).
  - Sped up `apply_calendar_edits` (~4× faster slot spacing + batched per-week retry instead of single-slot retry loops), `apply_week_fm_schedule` (~3× faster season apply), and `apply_individual_training` (~2.4× faster per-player spacing).
  - Persisted auto-promoted native FM27 season schedule rules immediately after scanning so rules stop reverting to grid-only presets on restart, and added 5-step live progress feedback to **Apply All in FM**.
- **`.fmf` Schedule Import Improvements**:
  - Respects `custom_save_dir` when scanning FM27's `schedules/` folder, highlights error guidance in the Season Planner status banner, and reports the exact `.fmf` file count found on disk when FM27's *Training › Schedules › Custom › Load* popup needs to be open.

### Installation
Download `FM27-Tactical-Architect-5.6.2-setup.exe` (installer) or `FM27-Tactical-Architect-portable.exe` (runs without installing).
