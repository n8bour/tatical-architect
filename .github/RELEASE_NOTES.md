## FM27 Tactical Architect 5.8.0

**Tactical Bible Bridge stays at 0.4.5; no plugin reinstall needed when updating from 5.7.0.**

- **Scouting & Transfers**:
  - Release clause data per player, a clause-below-value preset and a clause filter.
  - Similar players in the scouting profile, changes since a baseline from stored save snapshots, and a signings package modal that fits targets to the club budget.
  - Filter dropdowns, nation filters, age/CA/PA ranges, minimum height and a copy-name button.
- **My Team**:
  - Estimated sell-at-peak signal per player, with a Sell column and a Sell candidates chip in the Squad view.
  - Next-match plan on the Opponent screen, applied directly in FM27 with a Next Match / All Matches toggle.
  - **Auto-read whenever FM saves** now works: with the toggle on, the app re-reads the newest save once FM finishes writing it.
- **Fixes**:
  - Best XI pitch follows the IP / OOP / IP+OOP toggle; the generator honours *Consider inverted foot on flanks*, trims the right instructions when capping complexity, and ranks candidates with the team-plan penalty and the synergy switch.
  - Friendly planner places as many friendlies as fit instead of none; Squad sorting keeps missing values last; unstarring removes the player from the shortlist.
  - Guards against out-of-range saved team instructions, out-of-range CSV attributes and non-finite assignment costs.
  - Scouting layout, filters, snapshots and cache sync; GK similarity weights; signings wage bound; tool PATH lookup, fmsave exporter and snapshot storage; bridge reconnects after a reset by the peer; translated toast messages.

### Installation
Download `FM27-Tactical-Architect-5.8.0-setup.exe` (installer) or `FM27-Tactical-Architect-5.8.0-portable.exe` (runs without installing).
