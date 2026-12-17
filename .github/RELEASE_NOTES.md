## FM27 Tactical Architect 5.6.1

**Verified on FM27 27.2.1 with Tactical Bible Bridge 0.4.3 (no plugin update needed if already on 0.4.3).**

- **Fix infinite busy hang on `.fmf` Schedule Import errors** (#34):
  - Added a RAII `DoneGuard` (`Drop`) to background bridge jobs in **Training** (`spawn_batch_import_fmf_schedules`, `spawn_apply_season_schedules`) and **Scouting Focus** (`spawn_create`) so the completion flag is always signaled on early `?` error returns or panics.
  - Previously, when **Import All `.fmf` to FM** returned an error (for example, prompting to open *Training › Schedules › Custom › Load* once in FM27), the UI busy spinner stayed stuck indefinitely instead of clearing and showing the error toast.

### Installation
Download `FM27-Tactical-Architect-5.6.1-setup.exe` (installer) or `FM27-Tactical-Architect-portable.exe` (runs without installing).
