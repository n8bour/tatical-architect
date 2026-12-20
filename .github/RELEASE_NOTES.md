## FM27 Tactical Architect 5.8.1

**Tactical Bible Bridge updated to 0.4.6 — reinstall the plugin in Settings › Integrations (with FM27 closed) to pick up the Live refresh fix.**

- **FM27 Bridge (0.4.6)**:
  - Fixed **Live refresh (FM)** throwing `Default constructor not found for type FM.UI.SearchReference` before FM27's top search bar has been opened in the current session (`BuildRef` now allows private parameterless constructors).
  - Clear EN/PT fallback message when connected to an older `≤ 0.4.5` plugin.
- **Scouting**:
  - **Interested in joining us (estimate)**, **Release clause ≤ value**, and **Exclude my club** now resolve your managed club reliably from save `club_uid` and squad UIDs even on a clean launch or when FM uses a short club name (scouting cache bumped to v4).
  - Recognised `fmsave` snake_case fringe squad statuses, calibrated free-agent and step-up reputation scoring against the `70%` join threshold, and added a highest-CA tie-breaker when sorting by `Join %`.

### Installation
Download `FM27-Tactical-Architect-5.8.1-setup.exe` (installer) or `FM27-Tactical-Architect-5.8.1-portable.exe` (runs without installing).
