## FM27 Tactical Architect 5.5.0

**Verified on FM27 27.2.1 with Tactical Bible Bridge 0.4.2 (no plugin update needed).**

- **Full FM27 Training Optimizer & Apply in FM** (#23):
  - **Individual Squad Training** (XI or full squad): assigns IP Position/Role, all 36 FM27 OOP training roles, all 25 real FM27 Additional Focuses scored against role & meta attribute deficits, and `Double`/`Automatic`/`Half` intensity by age, `PA - CA` headroom, and injury proneness.
  - **Weekly Schedule Optimizer**: Pre-Season, 1-Match, 2-Match, and No-Match modes over all 29 verified FM27 sessions, adapting dynamically around live match days and skipping locked slots when applied to FM's Training Calendar.
  - **Rest & Condition Intensity (`0..=4`)**: automatic condition-tier intensity rules calibrated to tactical pressing/tempo load and squad stamina/injury proneness.
  - **Mentoring Groups**: personality-scored grouping (Professionalism, Ambition, Pressure, Loyalty, Temperament) by unit, excluding unsafe low-Professionalism/Determination veterans.
  - **Coach Assignment Optimizer**: scans live club coaches from FM, locks specialist coaches (GK/Fitness), and balances generalists across all 9 categories for light workloads.
  - One-click **Apply in FM** per section + **Apply All in FM**, plus `fmb training` CLI subcommands (`--yes` guarded).
- **Cohesion-First Tactic Generator & Clean Launch State** (#22):
  - Cohesion-first, squad-aware generator objective (36% suitability, 34% synergy, 30% full audit) with joint player×role local search, post-TI role polish, and conservative rule-validated player instructions.
  - Clean session startup state (preserving preferences, paths, and saved tactics library) with silent 24h `fmsave` refresh check.
  - Bridge context ignores stale-session `REFS` entries from previous saves and caps rejected out-of-possession moves cleanly.

### Installation
Download `FM27-Tactical-Architect-5.5.0-setup.exe` (installer) or `FM27-Tactical-Architect-portable.exe` (runs without installing).
