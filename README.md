# FM27 Tactical Architect

Native Rust + GPUI tactical analyser, generator, scouting tool and animated pitch for Football Manager 27. Works offline and needs no account.

## How to use (3 steps)

1. **Squad.** The squad comes from your save, read by the free fmsave tool. The cards in **Squad** and **Settings › Integrations** say what it **requires** and show the status on your PC.
   Automatic save reading is **off** by default. Turn it on in the card, or use "Read the save now".

   **Squad, read from the save:**
   The app starts each launch with a clean session state (empty squad, active tactic, opponent and shortlist — keeping your preferences, paths and saved tactics library; backups still restore full state when imported). It reads your `.fm` save read-only directly (falling back to a temporary copy only if direct reading fails) and invokes the cached **`uvx fmsave`** runner (without hitting PyPI `@latest` on every call; falls back to `fmsave`, `py -m fmsave`, or `python -m fmsave`). On launch, a silent 24h background check refreshes `fmsave` via `uvx --refresh-package fmsave` when online, and you can also trigger it manually via **Update fmsave** in **Settings › Integrations** (or `python -m pip install --upgrade fmsave` if you installed with pip). Without internet, the cached version keeps working.
   - Save the game in FM27 and the app reads the save by itself (it checks every 10 seconds). The first time, you need to install the reader:
     ```
     winget install --id=astral-sh.uv -e
     ```
     Restart the app after installing. On the first read, `uv` downloads [fmsave](https://github.com/rhiever/fmsave) and needs internet only that once.
     You can also drop a squad CSV from [fmsave online](https://rhiever.github.io/fmsave/app/) directly onto the app.
2. **Tactic.** In **My team › Generate tactic** the app builds a complete tactic for your squad. You can also create your own in **Tactic › Analyse**. In **Tactic › Analyse**, click a player to change roles and instructions. **Animated pitch** shows the tactic in motion.
3. **Opponent.** With FM open and the optional plugin installed, the app finds your **next match** and reads the opponent's squad from the save (**Next opponent from FM**). Without it, drag a CSV/HTML of their squad in. The report is in **My team › Opponent**. The game plan is applied to the tactic with one click.

To take the tactic into the game, use **Tactic › FM27 sheet**. The sheet follows the order of the tactics screen and has checkboxes to tick as you go. **Print/PDF** (on the sheet and in **Tactic › Analyse**, which adds the diagnosis and synergy) opens a printable page in your browser, where you can print it or save it as PDF.

## What's inside

| Section | What it does |
|---|---|
| Home | Status of the 3 steps, what to fix first, the system that best suits the squad and the opponent summary |
| My team › Squad | Save reading (fmsave) or import (CSV/HTML/JSON from fmsave, FMPT Chief Analyst or FMLibreEditor) and each player's best roles |
| My team › **Generate tactic** | A complete tactic built around the squad. Tests every pair of in-possession and out-of-possession formations, picks the IP/OOP role for each position with a cohesion-first, squad-aware objective (36% suitability, 34% synergy, 30% full audit including coherence, complexity, zone coverage and squad limitations), and the exact XI (Hungarian algorithm). Judges the XI as a team, not slot by slot: it penalises missing box presence, poor creative balance, redundant holding midfield pairs, inverted target/runner striker pairs, audit warnings, synergy issues and poor-fit slots; a joint player×role local search then tests bench upgrades and XI swaps while adapting roles, followed by a post-TI role polish pass. Generates the 27 team instructions in a closed loop with the roles (calibrated to the squad's tier, reconciled against role contradictions and capped to the squad's tactical complexity), plus conservative, rule-validated player instructions that address team needs and player limitations. Includes set pieces, captains, depth per position, where to strengthen, 3 alternatives and training. Takes into account the league objective, mandatory starters, a star player, up to 3 youngsters to develop and the weak foot on the flanks. Buttons to use the tactic, view it on the pitch or copy it as text |
| Generate tactic › **Out-of-possession plan** | Automatic (the squad decides), **High block (camping)**: OOP shape 4-2-3-1 or 4-2-4, high press, higher line, counter-press, or **Hold the line (shifting block)**: OOP shape 4-4-2, 4-1-4-1 or 5-4-1, higher line, mid/low block, regroup. Line and trigger press move in opposite directions. The generator only recommends counter-press when the in- and out-of-possession shapes stay close; otherwise it says why it chose Balanced. The diagnosis flags counter-press with very different shapes and a high line with fewer than 3 players in rest-defence |
| **Role synergy — all phases** (Generator and Analyser) | Measures whether roles serve and cover each other, not just whether each player is in his best role, using real attributes. **Build-up:** who plays out → who receives, support between the lines, press resistance, long ball → target. **Attack:** creator → finisher, crosses → targets, front pairing, box presence, flanks, creative load. **Defence:** pressers have cover, centre-back pairing (one steps out, the other covers), protection in front of the centre-backs, flank defence (a winger who stays high forces the full-back to hold), line vs. profiles, aerial game. **Transitions:** rest-defence on losing the ball, who launches → who runs in the counter, number of outlets. Two maps (in and out of possession) and problems per phase, each with its fix. The Generator weights 36% suitability, 34% synergy and 30% full squad-aware audit (with final ranking at 34% / 36% / 30%), and in tests it improves every phase without sacrificing defence |
| **Scouting** | Every player in the save, exported by fmsave in a single pass via `fmsave.open` (players, nations, save info, and the managed squad together, with `fmsave` CLI fallback) from a direct read-only `.fm` read (temporary-copy fallback if needed), parsed in parallel, and stored in a versioned binary scouting cache (`db_cache.bin`, keyed by save path and modification time) until the save changes. Opening Scouting loads that cache automatically when it matches the current save, and **Read save now** also refreshes Scouting in the background after reading your squad (skipped when that save is already loaded). With FM27 and the optional bridge plugin open, live FM scouting refresh updates visible attributes, positions, age, height, foot, name, and club for targeted players (`refresh_players_by_uniq`) or FM's open Player Search screen (`read_player_search_screen`) while preserving `fmsave`-only fields. Includes attributes, CA/PA, personality, hidden attributes, contract, wage and value. **11 preset searches:** interested in joining (estimate), cheap wonderkids, wonderkids who will reach their potential, expiring contracts, free agents, bargains, signings for my tactic, free veterans, hidden gems, elite personality and my weakest position. **Filters:** name, age, CA/PA, position (competent or natural), foot, height, club, league country, nationality, value, wage, contract end, club reputation, free agents, loans, personality, hidden attributes, chance of reaching potential, chance of wanting to join your club (estimate), minimum attributes (several) and role with minimum suitability. Sortable, paginated table, player profile (attributes, best roles and where he would fit in your XI), shortlist and CSV export. The **chance of wanting to join** is an estimate (fmsave doesn't read the game's "interested" flag). It uses your club's reputation against his club's, his reputation, his contract (free, expiring, squad status), ambition and loyalty, and shows the reasons in the profile |
| My team › **Squad** | The player table has three views: **Roles** (best roles in and out of possession), **Ability and contract** (CA, PA, chance of reaching PA, value, wage, contract end, status) and **Personality and hidden** (professionalism, ambition, pressure, loyalty, temperament, adaptability, consistency, important matches, injury proneness, versatility). Every column is sortable and each player opens an FM-style profile (header with CA/PA, value/wage/contract/status/height/foot, full attribute sheet, personality and hidden attributes, position map, best IP/OOP roles, fit in the current XI); Scouting uses the same profile. This data comes from the save read by fmsave: **Read save now** exports your club from the save and, if the loaded squad is the same club (e.g. from the FM bridge), adds the save data to those players by unique id, otherwise loads the save's squad. Refreshing from FM keeps that save data. Other CSVs only bring what they contain |
| My team › Best XI | Suitability per position, better alternative role, **player instructions recommended by attributes**, backup and successor (≤ 21 years old), and 9 systems ranked for the squad |
| My team › Opponent | 9 units compared with your XI, the 3 most dangerous players with opposition instructions and an applicable adjustment plan |
| Tactic › Analyse | In- and out-of-possession formation, roles, instructions and diagnosis (rest-defence, width, box, pressing, transitions, FM27 complexity, suitability). **Zone coverage:** two 35-zone pitch maps (in and out of possession) show which zones each role occupies, from crowded to gap, and the diagnosis flags gaps and overlaps. **Role pairs:** the player editor shows how well each position's in- and out-of-possession roles combine (bonus and note); the Generator uses the same score as a tie-breaker. **Player instruction rules:** instructions the game doesn't allow for a position, or that cancel each other (e.g. *Press more* and *Press less*), are greyed out in the editor with the reason, reported in the diagnosis and never suggested |
| Tactic › Animated pitch | 6 phases of play with each role's movement, plus the effect of the instructions in real time |
| Tactic › **Match situations** | Plan B/C from the current tactic and squad, in five scenarios: **We need goals**, **Hold the result**, **Away against stronger sides**, **Away against an equal side** and **At home against weaker sides** (low block). Each plan says what changes and why, using the players' attributes: mentality, team instructions, roles, player instructions (added and removed), Tactical Tweaks, substitutions from the bench and opposition instructions for their three most dangerous players. Role changes are tested against synergy: in an attacking plan they're only made if they don't weaken the attack, and in a defensive plan only if they don't weaken the defence. The impact shows attacking commitment and defensive security (intensity) and synergy per phase (coherence). You can save the plan as a tactic, use it right away or copy it as text |
| Tactic › Set pieces | Takers (corners with the right foot, direct and crossed free kicks, penalties, long throws), captain and vice-captain, attacking and defending corners in a diagram (zones, marking the opponent's strongest in the air, who stays back and who stays up) and applicable tips. **Step by step in FM27:** a popup (it opens by itself the first time, then from the button) walks through FM's Set Pieces screen in 4 steps: open it, takers and captains, attacking corner, defending corner, each with the names of your players. **Apply in FM** (with the bridge plugin) opens a live popup: a big "Now:" line tells you what to click in FM (open Set Pieces › Corners, then Attacking / Defending), the app carries on by itself (up to 2 minutes) and, when done, lists what it set and what is still by hand in FM (penalties in order, long throws, crossed free kicks, captain and vice-captain) with your players' names and positions; you can hide the popup while it runs. **Recommended routines:** the 12 corner and free-kick routines ranked for your XI per category, with the player picked for each key job and the attribute minimums nobody meets |
| Tactic › FM27 sheet | Step-by-step guide to recreate the tactic in the game, including the *Set Pieces & Captains* section |
| Training | **Season Schedule Planner & Library** (scans FM27's live Built-in & Custom `.fmf` schedules plus season fixtures, 1-click **Import All .fmf to FM** batch import of visible `.fmf` files from FM27's *Training › Schedules › Custom › Load* popup on plugin `0.4.3+`, maps **Pre-Season / No Match / 1 Match / 2+ Matches** to FM native schedules, imported JSON schedules, or App Meta presets, imports/exports 7×3 JSON schedule libraries, and applies the whole season in FM27), Tactical Understanding priorities, **Weekly Schedule Optimizer** (with real FM27 sessions), **Rest & Condition Intensity** rules (`0..=4`), live **Coach Assignment** scanning & 9-category workload optimization, **Individual Squad Development** (XI or full squad: IP/OOP role, real FM27 Additional Focus, weak attributes, and intensity), and **Mentoring Groups** (scored by Professionalism and Determination, excluding unsafe veterans) — each with one-click **Apply in FM** (and **Apply All in FM**) via the bridge |
| Settings › **Role fit** | **Pure** (default) scores a player in a role from the role's key and preferred attributes only. **FM27 match engine** adds a bonus for the attributes the FM27 engine rewards most (Pace, Acceleration, Stamina, Jumping Reach…). The choice applies everywhere suitability is shown and is remembered |
| **Apply in FM** (optional, Windows) | With the optional bridge plugin (`TacticalBibleBridge.dll`, kept under that filename for FM27/BepInEx compatibility, installed from *Settings › Integrations*; needs BepInEx 6 IL2CPP installed first, from builds.bepinex.dev; it is the only plugin the app talks to): **Place XI in FM** (Tactic › Analyse), **Apply in FM** for the tactic (formations, XI, roles, mentality, team and player instructions; can also create a new tactic; a tactic that breaks the player-instruction rules is not sent, and the app lists what to fix), Set pieces (corner and free-kick takers per foot, corner delivery, and the attacking and defending corner routines slot by slot), and **Training** (Season Schedule Planner scanning live FM27 Built-in/Custom schedules & season fixtures, **Import All .fmf to FM** batch-importing `.fmf` schedules from FM27's open Load popup on plugin `0.4.3+`, whole-season apply by fixture density, Rest & Condition tiers, Individual role/focus/intensity for XI or full squad, Mentoring groups, live Coach assignment optimization, and Weekly Calendar schedule), plus **Shortlist → FM**, **Scout in FM** (Scouting › *Scout in FM (Focus)*: creates a Recruitment Focus from presets for your team's needs (weakest XI slots), wonderkids, hidden gems, ready-made starters or the current search, with editable age range, CA/PA stars, positions on a mini pitch (in or out of possession, or from your tactic), continents, regions and nations; shows each step while creating and lists your existing focuses with a confirm-to-delete button), **Next opponent from FM**, **Refresh squad from FM** (live squad), and **live FM scouting refresh** (targeted player refresh and reading FM's Player Search screen). Verified on FM27 27.1.1 / 27.2.1. See `bridge/README.md`. |

You can drag any file anywhere onto the window. Your club's squads go to Squad; another club's squads go to Opponent; `.fmf` files go to the inspector; `.json` backups are restored.

## Install & Build

**Native desktop app (Rust + GPUI — GitHub Actions, nothing to install on your PC):**
1. The workflow in `.github/workflows/build.yml` runs on pushes to `rc` (release candidate builds & `v<version>-rc` pre-releases) and `main` (official releases), or on demand via **Actions › Build & Release › Run workflow**. Every Pull Request runs `.github/workflows/ci.yml` (`Rust tests & checks`, Conventional PR title, and branch flow checks).
2. On `main`, it reads `[workspace.package] version` from `Cargo.toml` and, if release `v<version>` doesn't exist yet, runs all Rust tests, compiles the native GPUI desktop binary (`ta-app`), and publishes the release with `.github/RELEASE_NOTES.md`.
3. Open **Releases** and download from *Assets*:
   - `FM27-Tactical-Architect-<version>-setup.exe` (Windows NSIS installer)
   - `FM27-Tactical-Architect-portable.exe` (Windows portable binary, runs without installing)
   - Optional macOS `.dmg` and Linux `.tar.gz` when running with `all_platforms` enabled in *Run workflow*.

**Development & release workflow:** branch off `rc` (`feat/*`, `fix/*`, `chore/*`), open a Pull Request into `rc` using Conventional Commits, bump `[workspace.package] version` in `Cargo.toml` and `.github/RELEASE_NOTES.md` to test the `v<version>-rc` pre-release, then open a PR from `rc` → `main` to publish the official release. Direct pushes to `main` are blocked. See [CONTRIBUTING.md](CONTRIBUTING.md).

**Locally (native Rust + GPUI desktop app):**
The workspace uses the Rust toolchain pinned in `rust-toolchain.toml` (`1.100.1`).
```bash
cargo test --workspace       # run all Rust unit & parity tests (ta-core, ta-backend, ta-app)
cargo run -p ta-app          # launch the native GPUI desktop app
cargo build --release -p ta-app  # build release binary (target/release/fm27-tactical-architect)
```

## Language
The app opens in **English** by default. Portuguese is chosen with the **EN/PT** selector in the red top bar, and the choice is remembered.
- **Full translation:** covers the interface, role/instruction descriptions and tips, training, and the messages from the diagnosis, generator, opponent report, and set pieces.
- **Generator:** when switching language, the report's reasons are recalculated in the new language.
- **FM names in Portuguese:** with the app in Portuguese, roles, instructions and their options, mentalities, player and opposition instructions, Tactical Tweaks and training areas appear with Portuguese names, also inside sentences. For roles, 34 names are **confirmed in the Portuguese FM26**, from tactics published by Salão de Jogos, and are marked with ✓ in `crates/core/src/data/i18n.rs`. The rest follow the game's same naming pattern. FM27 may have occasional differences.
- **FM27 sheet in Portuguese:** by default it keeps the names as they appear in the English game, so the tactic can be recreated without mistakes. The **Português** button shows it with translated names.
- **Automated tests:** `cargo test --workspace` runs the Rust parity and i18n checks plus a headless GPUI render of all 14 desktop screens in both languages (with and without a squad).

## Interface
- **Collapsible panels:** click the ▾ (or the title) of any panel to close or open it. The app remembers the state on each screen.
- **Icon-only menu:** **Ctrl+B** / **Cmd+B** switches the top-bar menu to icons. In narrow windows the menu switches to icons automatically.
- **Game data always at hand:** the top bar has the **Read the save now** button, and shows how long ago the squad was read. Shortcut: **Ctrl+Shift+L** / **Cmd+Shift+L**.
- **Drag and drop** any file onto the window.
- **Activity always visible:** long-running tasks run off the UI thread and display a top progress bar and floating top-right activity card (never covering content) with elapsed time and percentage.

## Available roles per position
- **Exact slot:** in FM26/27 some roles only exist in the central slot of a line (DM, MC, AMC, ST) or only in the offset slots (DML/DMR, MCL/MCR…). The app respects this in the analyser, animated pitch, Generator and templates. A role the game doesn't allow in that slot doesn't appear in the list and is flagged as invalid.
- **Confirmed:**
  - The Box-To-Box Midfielder and the Box-To-Box Playmaker don't exist in central midfield, only in the DM line.
  - The Box-To-Box Midfielder only exists in the offset DM (DML/DMR).

## Limitations

- **Save reading.** Reading is done by [fmsave](https://github.com/rhiever/fmsave) (MIT, by Randal S. Olson), reading the `.fm` file read-only directly (falling back to a temporary copy only if direct reading fails). It never changes the save, doesn't read the game's memory and doesn't need FM open. fmsave marks some FM27 fields as "unconfirmed".
- **Reading the game's memory, like FMPT Chief Analyst.** Not needed: the save has the same data and doesn't break with every patch.
- **`.fmf`:** FM27 encrypts the tactic inside `.fmf`, so the app doesn't read or write it. The tactic goes back into the game via the Sheet (and the optional bridge plugin).
- **Attribute weights.** Each role is marked as **confirmed** (key and preferred attributes from Sports Interactive / Sortitoutsi) or **estimated**; the badge appears on the role card in Tactic › Analyse. The lists are in `crates/core/src/data/roles.rs`, the sources in `crates/core/src/data/sources.rs`. The FM27 match-engine weights, zone coverage, role-pair scores and set-piece routine ranking are model estimates, not values taken from the game.
- **Animated pitch.** It's a model of each role's and instruction's intent, not the FM match engine.

## Structure

```
crates/
  core/        ta-core: pure-Rust engine (data/, engine/, planning/, live/, types.rs) + parity tests
  backend/     ta-backend: fmsave runner/cache, embedded bridge DLL installer, TCP bridge client (127.0.0.1:27029), native dialogs & JSON state store
  bridge-cli/  ta-bridge: `fmb` developer CLI for the bridge plugin (raw protocol REPL, status, tactic/set-piece/recruitment commands; writes need `--yes`), built on ta-core + ta-backend
  app/         ta-app: native GPUI desktop app (state, custom canvas widgets, 14 bilingual screens)
assets/icons/  application icons (.ico, .icns, PNG, SVG)
packaging/     installer.nsi (Windows NSIS installer script)
tests/         fixtures/ (shared squad & save test fixtures)
bridge/        TacticalBibleBridge (C# BepInEx plugin source), dist/ (prebuilt DLL embedded in ta-backend), README.md (decoded FM ids, the `fmb` tool: `cargo run -p ta-bridge -- --help`)
.github/       CI & Build/Release workflows (`ci.yml`, `build.yml`), PR template, and release notes
.githooks/     Local git hooks (`commit-msg`, `pre-push`); enable via `git config core.hooksPath .githooks`
CONTRIBUTING.md  Branching flow (`feat/*` -> `rc` -> `main`), Conventional Commits, and release process
```

Not affiliated with Sports Interactive or SEGA.
