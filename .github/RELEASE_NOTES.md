## FM27 Tactical Architect 5.9.0

**Tactical Bible Bridge stays at 0.4.6 (no plugin reinstall needed).**

- **Tactic Generator & Best XI**:
  - Added complete tested tactics (**LXS 3133 WB** and **LXS 2143 v29.6 WB**) under the FM27 match-engine role fit, ranked by estimated season points, position ratings, and relearning cost, with sharpness warnings, by-hand setting lists, and calmer audit notices on unchanged tested tactics.
  - Added the far-post crossing pattern (`Cross to far post` PI) and stopped sending `Target Near Post/Centre/Far Post` to Crossing Strategy during Apply in FM.
  - Switched generator defaults to the tested FM27 team-instruction core, simple defensive out-of-possession roles, and squad-fit-first ranking with meta tie-breakers.
  - Added FM masters tactical fixes, PVI, Moneyball profiles, youth advisor, Maddux cautious possession plan, smart striker OIs, OOP DM diagnostics, and league/team-strength calibration.
  - Improved squad reading (keeping loaned-in players and excluding loaned-out/away players), best-XI selection, and interactive generator UX.
- **Active Tactic & Save Integration**:
  - Load the first team's tactics directly from the save (including opening the tactic selected in FM and listing them on Home), working around `fmsave` skipping the first team when set-piece routines fail to parse.
  - Added **Refresh from FM** to Home, Analyse, and the empty tactic screen to pull shapes, XI, roles, mentality, team instructions, and custom player instructions from the live game, only rewriting changed PIs on apply.
- **Training & Mentoring**:
  - Stage and refresh individual training focuses from FM (including goalkeeper focuses 29–32), add `fmb training focuses`, and react to players' training complaints.
  - Train players only in positions they play (accomplished for XI starters, natural for backups, otherwise their best position).
  - Stop overloading pre-season with fitness sessions (capped at two Conditioning sessions, no Heavy Conditioning).
  - Fixed mentoring group ID discovery and active member eligibility in the bridge client.
- **Team Selling & Opponent Advice**:
  - Added the **Sell** tab with a sale plan, offer desk, open-bid export, sell-on/buyout reminders, and real FM27 steps for offering a player.
  - Fitted opponent match advice and tactic versions to your own team, formation, and XI.
- **Scouting & App UX**:
  - Added an **Important Matches** filter under hidden attributes.
  - Fixed expiring-contract search to include season-end contracts (without the undocumented age 32 cap) and fixed the pagination double-ceil crash on the last page.
  - Start without a preloaded built-in 4-3-3 tactic, showing a single entry card on screens that need a tactic.

### Installation
Download `FM27-Tactical-Architect-5.9.0-setup.exe` (installer) or `FM27-Tactical-Architect-5.9.0-portable.exe` (runs without installing).
