# Tactical Bible Bridge (optional)

A minimal BepInEx 6 (IL2CPP) plugin that runs inside FM27 and lets FM27 Tactical Architect **apply** things in the game
(XI, tactics, set pieces, shortlist, recruitment focus; see below). Windows only. The app works fully without it.

Trimmed from FM27Bridge (fm27-assistant, MIT, © 2026 arress03). Listens on `127.0.0.1:27029`. Data folder:
`%APPDATA%\FM27TacticalBible` (`bridge.log`, `bridge_refs.txt`).

## Build (needs FM27 + BepInEx 6 IL2CPP, launched once so `BepInEx\interop` exists)
```
dotnet build bridge/TacticalBibleBridge -c Release -p:GamePath="C:\...\Football Manager 27"
```
The build copies the DLL to `BepInEx\plugins\TacticalBibleBridge`. CI can't build it (the interop DLLs come from the game).
Any .NET SDK ≥ 6 works (tested with 8.0.428). Restart FM after building: the plugin is loaded at launch.

**Shipping:** the app carries the plugin inside its executable (`include_bytes!` in `crates/backend/src/plugin.rs`) and installs it
from *Settings › Integrations* (`plugin_status` / `plugin_install`). CI can't build the plugin, so after changing `Plugin.cs`:
build, copy `bin/Release/TacticalBibleBridge.dll` to `bridge/dist/`, and bump `PLUGIN_VERSION` in `crates/backend/src/plugin.rs` (same as `Plugin.Version`).
The desktop app re-checks the bridge (`PING`/`VERSION`) every 15 s, so the "… in FM" buttons turn primary as soon as FM has loaded a game; while disconnected they open *Settings* instead.
BepInEx 6 (IL2CPP) itself is not installed by the app: install it from builds.bepinex.dev.

## Testing without the app: the `fmb` command-line tool
`fmb` (package `ta-bridge`, `crates/bridge-cli`) talks to the plugin on `127.0.0.1:27029` through the same Rust client the app
uses (`ta_core::live::FmbClient` / `FmbIds` over `ta_backend::BridgeClient`). It is the only bridge developer tooling
(there are no Node scripts any more), so bridge work only needs `cargo`:
```
cargo run -p ta-bridge -- --help
cargo run -q -p ta-bridge -- raw PING VERSION REFS
cargo run -q -p ta-bridge -- --yes tactic apply possession433
```
(Or `cargo build -p ta-bridge` once and run `target/debug/fmb`.) Global options, accepted before or after the subcommand:
`--port <u16>` (default 27029, env `FMB_PORT`), `--timeout-ms <ms>` (replaces every call's own timeout), `--yes`.
Manager, team and session ids come from `REFS` through the plugin, not from constants: nothing is tied to one save.

**`--yes` rule.** Every command that WRITES to the running game (`SENDJ`, `WRITE`, `WRITEUI`, `SETDATA`, applies, creates, deletes,
button presses) refuses to run without `--yes`, before sending anything, and says why. Read-only commands need no flag. Writes go to
the game you have open: use a save you won't keep. `fmb raw` applies the same rule to lines whose verb is `SENDJ`, `WRITE`, `WRITEUI`
or `SETDATA`; the diagnostic toggles (`SEQ`, `DATAHOOK`, `RECORD`, `EVENTS`, `TAP…`) change plugin state only and need no flag.

### Commands (read-only unless marked **writes**)
| Command | What it does |
|---|---|
| `fmb raw [CMD …]` | each arg is one protocol line, the reply is printed (record separators as new lines); without args, lines are read from stdin until EOF (REPL; the no-recompile decoding loop) |
| `fmb status` | `PING` + `VERSION` (plugin version, FM version, ready/waiting) |
| `fmb context` | manager and team ids (`REFS`) |
| `fmb tactics` | FM's tactic names |
| `fmb squad` | live squad summary |
| `fmb opponent` | next opponent and its players' unique ids |
| `fmb tactic dump [PROP …]` | the tactic's `TeamTacticReference` props as FM holds them |
| `fmb tactic snap save FILE [--at]` / `snap diff A B` | snapshot every prop the screen uses (taken from the `SEQ 1` log) and diff two snapshots |
| `fmb tactic apply [TEMPLATE] [--new] [--pi]` **writes** | apply a built-in template (default `possession433`) to the active tactic, or to a new one (`--new`); `--pi` adds a player-instruction set |
| `fmb tactic formation show` | slots, positions, mentality |
| `fmb tactic formation move SLOT TO [--oop]` / `formation mentality N LABEL` **writes** | move a slot (`TO` = position bits or code such as `DCL`), set the mentality |
| `fmb tactic role SLOT ROLE [--oop] [--name N]` **writes** | set a slot's role (`ROLE` = app role id or FM role bits) and read both role lists back |
| `fmb tactic ti KEY=VAL …` **writes** | team instructions by app key = app option index |
| `fmb enumerate ti [IDS …]` **writes** | team-instruction options: per id rewind the tile, step it, read the label FM's screen shows; merges into `%TEMP%/ti_options.json` (`--out`) |
| `fmb enumerate pi [MAX_CAT] [--slot N]` **writes** | player-instruction categories of the player selected in FM; merges into `%TEMP%/pi_cats.json` (`--out`) |
| `fmb enumerate pi-raw SLOT CAT [PRESSES]` **writes** | raw strings FM's screen sets after each press of one category |
| `fmb setpiece show [--options]` / `state` / `view 1` | routine of the open Set Pieces screen, one-line state |
| `fmb setpiece view 2` **writes** | defending view (switches the engine view with `SETDATA 7600:4`, then restores view 1) |
| `fmb setpiece tab N LABEL` / `tabs` **writes** | switch the Set Pieces tab (`WRITEUI`) / walk Shooting Range, Attacking Third, Corners |
| `fmb setpiece slot GROUP SLOT OPTION LABEL [--kind 5]` **writes** | set one routine slot's instruction, print the read-back |
| `fmb setpiece move SRC_GROUP SRC_SLOT group DST_GROUP` / `… slot DST_GROUP DST_SLOT` **writes** | move a routine slot |
| `fmb setpiece routine [--keep]` **writes** | end-to-end corner routine: apply a fake plan, read back, restore every slot |
| `fmb search NAME [UNIQUE_ID]` **writes** | FM's person search (writes the search text into FM's search box), lists person ids with their `unique_id`, marks the match |
| `fmb probe-search` | read-only probe of FM's open Player Search screen (`REFS` + `TAP Search` via `probe_player_search_screen`), printing captured refs/records and candidate `person_id`s |
| `fmb refresh-players … [--lookup]` (**writes** with `--lookup`) | targeted live refresh by `unique_id` via `refresh_players_by_uniq` using the session `unique_id → person_id` cache and batched `read_persons` (0 writes); `--lookup` falls back to FM's person search (`find_person`) for uncached targets and requires `--yes` |
| `fmb focus list` / `read [--id N] [--at …]` | recruitment focuses: ids and names / one item's properties (default item `-1`, the one being created) |
| `fmb focus write` / `create [--confirm]` / `diff EVENT VALUE` / `delete ID` **writes** | set age and CA/PA ranges / create a focus step by step / send one event and show the properties that changed / delete a focus |
| `fmb recruit [--name N] [--unique-id U] [--keep]` **writes** | find a person, shortlist, create a focus, read it back, delete it (`--keep` leaves it) |
| `fmb fixture` | which `TeamReference` property holds the next fixture |
| `fmb training coaches` / `rest` / `mentoring` / `calendar` | inspect live coaching staff, rest/condition rules, active mentoring group IDs, or weekly calendar (`READAT auto` with overview fallback) |
| `fmb training friendlies [--count N] [--gap D]` | suggest N friendly days (1–8, at least D days apart, 2–10) to book by hand, from the scanned fixtures (read-only). Booking itself isn't automated: FM's Arrange Friendly dialog keeps the date in its own picker, and writing `ArrangeFriendlyReference|1131498817` (WRITE, WRITEUI or as an event) doesn't move it (tested on FM27 27.2.1 on a throwaway save) |
| `fmb training effectiveness` | print FM27's Tactical Effectiveness report for the active tactic: overall, the four areas, Tactical Complexity, the eight Tactical Understanding areas and staff feedback (read-only) |
| `fmb training schedules` / `season-scan` | list FM27 built-in & custom training schedules, or scan season months, fixtures, and week modes |
| `fmb training rest-set T0 T1 T2 T3 T4` **writes** | set the 5 rest / condition intensity tiers (`0..=3` for tiers `0..=4`) |
| `fmb training coach-assign INTERNAL_ID CAT_ID` / `coach-unassign …` **writes** | assign or unassign one coach (by internal ID) on coaching category `0..=8` |
| `fmb training coaches-optimize` **writes** | read live coaches, run `optimize_coach_assignments`, and apply the diff |
| `fmb training focuses` | each squad player's current Additional Focus and training complaints (read-only) |
| `fmb training focus` / `oop` / `intensity PERSON_ID ID LABEL` **writes** | set a player's Additional Focus, OOP role training, or training intensity (`-1` Auto, `0` Half, `1` Normal, `2` Double, `9` No pitch/gym) |
| `fmb training mentoring-create NAME PERSON_IDS…` / `mentoring-delete ID` **writes** | create a mentoring group (3+ FM `person_id`s) or delete an existing group by ID |
| `fmb training calendar-set DATE SLOT CUR_ID NEW_ID` **writes** | replace one calendar slot session for `YYYY-MM-DD` (begin → select/confirm → commit + read-back retry) |
| `fmb training weeks DATE [--count N] [--youth]` | read N training weeks from the week of `DATE` through the bindings tree (editable/locked, schedule id and name, manager/staff control; plugin `0.4.4+`); `--youth` reads the club's youth team |
| `fmb training week-schedule MONDAY UID [--youth]` **writes** | apply a built-in or custom FM27 schedule (by UID) to the week starting `YYYY-MM-DD`, skipping it if locked or already set, and read it back; `--youth` targets the youth team, including weeks delegated to youth staff (FM applies the schedule and keeps the staff in charge). If a custom and a built-in schedule share the UID, the first one listed wins |
| `fmb training season-apply [--preseason UID] [--no-match UID] [--one-match UID] [--two-matches UID] [--youth]` **writes** | plan and apply FM27 weekly schedules across all scanned season weeks by fixture density (Freedom78 schedules win when loaded), with the same skip and read-back rules; `--youth` targets the youth team, including weeks delegated to youth staff |
| `fmb training import-fmf [--dir DIR] [NAME …]` **writes** | batch-import `.fmf` custom training schedules from FM27's open *Training › Schedules › Custom › Load* popup or automatically via disk scan of FM27's `schedules/` folder (`--dir` overrides; skips directories and already-loaded custom schedules; optional case-insensitive substring filters; requires plugin `0.4.3+`) |

**`enumerate` prerequisites.** These commands read FM's own screen text from the plugin's channel log, `%APPDATA%\FM27TacticalBible\bridge_seq.txt`
(override with env `FMB_SEQ_LOG`), so first send `fmb raw "SEQ 1" "DATAHOOK 1"` (and `SEQ 0` afterwards: the log grows ~100 MB/min), and open the
matching FM panel (Team Instructions; for `pi`/`pi-raw` the player's instructions panel with the player selected). `tactic snap save` also reads the
`SEQ 1` log (to learn which props the screen uses). Slot numbers and option ids in the set-piece commands belong to one session: use `show`/`state` first.

Environment: `FMB_PORT`, `FMB_SEQ_LOG`, and `FMB_NO_SETTLE=1` (skips the pauses between events; the integration tests set it, never use it against a real game).

### Tests of the tool
`cargo test -p ta-bridge`: unit tests for argument parsing and the pure decoding logic, plus integration tests that start a fake plugin
(`std::net::TcpListener` on port 0 answering the line protocol, `crates/bridge-cli/tests/common`) and run the real `fmb` binary against it
(`raw` with args and stdin, `status`, read commands, the `--yes` refusal and the exact lines each write command sends). No FM needed.

## Verified on FM27 (27.1.0.2505117, Windows, plugin 0.1.0)
- Loads next to FM27Bridge (27027) and other BepInEx plugins; no Harmony conflicts.
- `PING` says `waiting` until FM's UI opens its first channel (main menu is enough), then `ready`.
- References are learned only once FM's UI has used them: after loading a save, `CalendarReference` (enough for
  `FmbClient::context()`), `TeamTacticReference` and `TeamTrainingReference` are known. `FmbClient::context()` filters `REFS` by
  the live `session=<n>` id (ignoring stale `bridge_refs.txt` entries left over from earlier saves) and checks
  `TeamTrainingReference`, `CalendarReference`, then `ScoutingInfoReference`. **`SetPieceReference` is only known after
  opening Tactics › Set Pieces once**; before that every set-piece `READ` returns `null`.
- **XI placement** ✅: tactic name, 11 slots + persons, selection order and person↔uid map read correctly; placing a bench
  player in a slot and putting the original back restores the exact original state (`FmbClient::apply_xi`, part of *Apply in FM*).
- **Set pieces › Apply in FM** ✅ (checked on FM's screen): corner + direct free-kick takers per foot replaced (old
  entries removed, no duplicates), corner technique (inswinging) and aim for (far post) applied.
- **Corner routines** ✅ (`FmbClient::apply_routine`, plugin ≥ 0.3): with Tactics › Set Pieces › Corners open in FM, each slot gets
  the instruction the app planned for the player FM put there (attacking and defending; the app asks the user to click
  Attacking/Defending). Verified on both, with read-back and restore (`fmb setpiece routine`).
- Read-back limits: `1786266473` (takers) returns just one 2-entry list `{sel, person}` with no kind/foot, unchanged by
  the apply. A plain `READ` of `1867869768` (routine) returns FM's empty default: use `READAT auto` (see below).

## Protocol (one line = one command)
`PING` · `VERSION` · `REFS` · `READ type|pairs|prop ;; …` · `SENDJ <ev> <type> <pairs|-> <json>` · `WRITE type|pairs|prop <json>` · `EVENTS` · `RECORD 0|1`

Diagnostics (0.3+): `READAT <parentHex|auto> …` (read under FM's own screen node) · `TAP [filter]` · `TAPON <types>` ·
`UIKEYS [filter]` · `WRITEUI type|-|prop <json>` · `SEQ 0|1` (full channel log to `bridge_seq.txt`) · experimental (0.4.1):
`DATAHOOK 1`, `DATA [filter]`, `SETDATA <index:version> <json>` · (0.4.3+): `ECHO`, plus `SI.Core.DateTime` and
`SI.Core.SmallMessage` (`"b64:"`) serialization for `.fmf` file entries · (0.4.4+): `TREE <json>` (reads the bindings tree
through own context nodes, no FM screen needed) · (0.4.5+): split into `Plugin.cs`, `Protocol.cs`, `Server.cs`,
`TreeReader.cs`, `Patches.cs`; fixed `RunOnMain` `ManualResetEventSlim` timeout-disposal race and replaced per-write
`Thread.Sleep` cleanup threads with `DeferredCloses` drained in `Update()` (verified live on FM27 `27.2.1.2536568`:
read-only `status`/`training effectiveness`/`schedules`/`weeks`, plus `training week-schedule` write and restore on a test save) ·
(0.4.6+): `BuildRef` passes `nonPublic: true` to `Il2CppSystem.Activator.CreateInstance` (with `FormatterServices.GetUninitializedObject`
fallback) so references with private parameterless constructors (such as `FM.UI.SearchReference` before the user opens FM27's top search bar)
work immediately.
Full list at the top of `Plugin.cs`.

## After an FM27 patch
1. Launch FM; check `BepInEx\LogOutput.log` and `bridge.log` — the plugin must load.
2. Settings › Integrations › *Check connection* → "connected", FM version shown.
3. On a **test save**: run *Apply in FM* (or `fmb` read/write checks) and compare with the game's tactic screen.
4. If it fails: run `fmb raw "RECORD 1"`, do the action by hand in FM, run `fmb raw "EVENTS"` (then `fmb raw "RECORD 0"`), compare the ids FM sent with `FmbIds` in
   `crates/core/src/live/fmbridge/ids.rs` (every event/property/key id lives there) and update them.

## Capturing a new action
Settings › Integrations › Tactical Bible Bridge › **Record an action in FM** → change *one* option by hand in FM →
**Stop recording** → **Copy**. The JSON has every order FM sent (event id, reference, payload). Record each option on
its own, ideally twice with two different values, so the id and the value field are easy to tell apart.

### Set pieces: what is decoded (FM27 EN, recorded through FM27Bridge)
| Setting | Event | Payload |
|---|---|---|
| Corner / FK takers per foot | add L `1213227378`, add R `1416066355`, remove `910380099` | entry {kind, list, sel, person} |
| Corner technique | `927877996` | DynamicNumber 0 in / 1 out |
| Corner aim for | `1249537108` | {label, number}: Mixed 0, Short 1, Near Post 2, Far Post 3, Edge of Area 4, Centre 5 |
| Penalty order | `1649488964` | {inner {sel: current index, person}, `1782997593`: new index} |
| Move in a taker list | `1144009829` | {inner {kind, list, sel: current index, person}, `1782997593`: new index}; kind 9 = long throws |
| Corner slot instruction | `1633039705` | {`1903577654` label, `1886680684` {group `1114920816`, slot `1883858041`, option `1750627616`, kind `1398883404`, `1279880290` 0}} |
| Move an instruction to another category / position | `1449477207` | SI.Core.Record {`929121399` (source): {`929121399`: slot {slot, group}, `1769491558` 0, `857762170` 1, `877999731` 0}, `944851554` (target): {`944851554`: group {group} (drop into the group) or slot {slot, group} (drop on that slot), same 3 flags}} |
| Captains | — | — |

**Routine kinds** (`1398883404`): attacking corners 5, defending corners 0, attacking free kicks 6, defending free kicks 1,
throw-ins 9. Routine field `1919054668`: 1 attacking, 2 defending. Tab channel `1668375608` {number, label}: Corners 0,
Shooting Range 1, Attacking Third 2 (the full tab list, with Wide 3, Deep 4, Middle Third 5, Defensive Third 6, is in `1466193512`).

### Reading the routine (task 3, solved on FM27 27.1.0.2505117)
- The routine (`1867869768`) depends on the **view context of FM's Set Pieces screen**, not only on the reference. A channel
  opened under the root gets FM's empty default (kind -1). Opened under the parent node of the channel FM's own screen has
  open, it gets the real routine: `READAT auto FM.UI.SetPieceReference|<pairs>|1867869768` (plugin ≥ 0.3). So **the Set
  Pieces screen must be open in FM**. `TAP` returns the last data FM's screen itself received (same content).
- The routine read = the view selected on FM's screen (tab + attacking/defending). Each slot has: person `1886157170`,
  name `1851878757` (a1, b2…), current instruction `1750627616` {label, {group, slot, option, kind}}, and **its own option
  list** `1833723970` (items {`1383036740`: {label, {…, option}}}): pick options by label from it.
  Groups: in the box `1750096198`, out of the box `945304884`; each {group `1114920816`, slots `1752528242`}.
- Options seen (FM27 EN). Attacking corners: Go Forward 4, Attack Near Post 5, Attack Far Post 6, Attack Ball from Edge of
  Area 7, Lurk at Near Post 8, Lurk at Far Post 9, Mark Keeper 11, Lurk Outside Area (Centre) 10 / (Near Side) 14 /
  (Far Side) 15, Come Short 12, Stay Back 2, Stay Back If Needed 3. Defending corners: Go Back 1, Stay Forward (Centre) 2,
  Mark Near Post 3, Mark Far Post 4, Player Mark 6, Zonally Mark Six Yard Box Near Post 7 / Near Centre 8 / Centre 9 /
  Far Centre 10 / Far Post 11, Edge of Area 12, Stay Forward (Near Side) 13 / (Far Side) 14.
- Instruction writes carry the kind, so they **don't depend on the selected view** (verified: a defending-corner slot changed
  while FM showed attacking).
- Attacking/defending on FM's screen is a UI context value (SetData on a session-specific data slot, e.g. `7600:4` = 1/2).
  `DATAHOOK 1` + `SETDATA` flip the engine's view, but FM's screen does not follow, so the app should ask the user to click
  Attacking/Defending instead. **Never patch SetData/AddData/SetTarget at plugin load: that crashed FM27 before the main
  menu (0.4.0).** `DATAHOOK 1` applied mid-game worked.
- Writing the tab through FM's own channel (`WRITEUI`) changes the stored value but neither FM's screen nor the routine.

### Shortlist and recruitment focus (scout assignments): decoded and verified from the bridge (FM27 EN, plugin 0.4.1)
- **Find a player** (any player in the save): `WRITE FM.UI.SearchReference|825307168=98;<session>;1719300978=1;1954115685=0|1851878757 ["System.String","<name>"]`,
  then `READ` the same reference, property `1886547059` → list of `SearchResultReference` whose `1685218662` is the FM
  **person id**. Confirm with `PersonReference|…|1970170212` = fmsave **`unique_id`** (not `uid`). fmsave doesn't export
  the person id, so this lookup is required. Verified (`fmb search`).
- **Shortlist add / remove**: event `44` on `ActionReference|825307168=1;<session>;1633904996=<action>`; add = action
  `1097488485` ("PersonAddPlayersToShortlist"), remove = `1500280650`. Payload {`1853189474` 1, `1214805357` {manager},
  `1685218662` {person}, `1685218636` [{person}], `2004054900` [""], `1936223853` "", `1954115685` 0, `1818719336` 0};
  remove also {`1415930182` {team}, `2003977071` True}. `1313882977` (chief scout) is not needed. Verified on FM's screen.
- **Recruitment focus** (`RecruitmentFocusItemReference|825307168=85;<session>;1348620377=<manager>;1769566810=<team>;1919314276=<id>`,
  id -1 = the one being created; its state lives in the game, so FM's own "create" screen shows what the bridge wrote):
  name `1851878757` (string) · min/max age `1394625906` / `929909872` ({number, label}) · min current/potential ability
  `1346584898` / `1347436866` (value = 10 + 2 × stars; step with events `1517250124` / `1431517038`, 1 up / 0 down) ·
  area `1817143629` {label, {`1685218662` id}} then event `0` adds it to the list `1986161206` (continents `83886080`+n,
  regions `318767104`…`131`, nations `167772160` + fmsave `nation_id`) · tactic `1750627946` · confirm event `55` (null).
  List: `ScoutingInfoReference|825307168=97;…|1953983593` (focus refs); delete: event `53` on `ScoutingInfoReference` with
  the id (`FmbClient::delete_focus`). Create/list/delete verified (`fmb focus …`, `fmb recruit`).
- **Focus positions** (verified live, FM27 27.1.1, plugin 0.4.2; `FmbClient::set_focus_positions`, used by `create_focus`,
  `fmb focus create --position CODE[:oop] … | --any-position`):
  - **"Any position" `1366773845`** (`System.Boolean`): `WRITE … True` = any position and **clears every ticked cell**; `WRITE … False`
    = specific positions (also clears). A toggle does **not** change it, and a focus confirmed with it still `True` is created
    with *no* positions (confirmed: 2 ticked positions were dropped). So the order that sticks is: write the flag `False`
    → toggle each cell → name/areas → confirm event `55`. The derived read-only flags `1245930093` (True = no cell ticked)
    and `1113732427` (True = some cell ticked) follow the ticks.
  - **Pitch toggle** event `879773492` on the focus item, payload `{type: DynamicReference, entries: [[1265792339 Boolean in-possession (False = out of possession)], [1349481321 Number bits], [1330991441 Number slot]]}`.
    The same event ticks and unticks the cell (a duplicate toggle undoes the first). **The slot alone identifies the cell**:
    sending bits `999` with slot `-11` unticked the DC cell; bits only mirror the cell's own bits. Out of possession uses the
    same slot numbers: only the counter label confirms it (`1430999649` "Out of Possession (n)", in possession `1164531812`
    "In Possession (n)"; toggling the same slot again returned it to 0) since the cell read `1934782831` only lists the in-possession ticks.
  - **Pitch cells** (read `1934782831`, 25 cells of {`926037610` Boolean, `1265792339`, `1349481321` bits, `1330991441` slot, `1953063787` 1 = ticked in possession}) —
    the slot is the cell's index, row by row from the keeper (`FmbIds::FOCUS_PITCH`, `FmbIds::focus_position`):
    GK 1/−15 · DR 4/−13 · DC 16/−11 · DL 8/−9 · WBR 32/−8 · DM 128/−6 · WBL 64/−4 · MR 256/−3 · MC 1024/−1 · ML 512/1 ·
    AMR 2048/2 · AMC 8192/4 · AML 4096/6 · ST 16384/9 (bits/slot). The side variants carry the extra bit `2097152` (left)
    / `1048576` (right) with their own slots (e.g. DCL `2097168`/−12, DCR `1048592`/−10); the app only needs the centre cells above.
    Each of the 14 slot/bits pairs was ticked in turn and the cell that lit up had exactly those bits.
  - Persisted on confirm: a focus created with `DC` in possession + `ML` out of possession, areas `Europe`, `read id` = DC
    cell ticked (`1953063787` = 1), labels "In Possession (1)" / "Out of Possession (1)", area `ContinentReference 83886082`.
    The in-progress item -1 resets to the default afterwards.
- **Area names** (continents / regions; read-only, `FmbClient::area_catalog`, `fmb focus areas`): same read as the nation
  names, `READ FM.UI.NationReference|825307168=28;1198877028=1;1685218662=<area id>|1851878757` (the reference type isn't
  checked: Continent/Region/Nation all work, only the id picks the area). Continents (`83886080`+n) return the formatted
  string `"\u0001…\u0002Europe\u0001"` (→ `FmbClient::text`), regions (`318767104`+n) a plain string, unknown ids `null`.
  FM27 27.1.1 EN: continents `83886080`…`86` = Africa, Asia, Europe, North America, Oceania, South America, World;
  regions `318767104`…`131` = Africa, Asia, Caribbean, Central America, Central Europe, Eastern Europe, Middle East, North
  Africa, North America, Oceania, South America, South Europe, UK & Ireland, Central Asia, East Asia, South Asia, Southeast
  Asia, Western Africa, Central Africa, East Africa, Southern Africa, South America (South), South America (North),
  North America (Central), Northern Europe, Western Europe, South Eastern Europe, North Eastern Europe (nothing up to `+47`
  beyond that). `World` was accepted as a focus area (created, read back as `ContinentReference 83886086`, deleted).
- **Nation names** (the save stores none; fmsave `Nation` has only `nation_id`/`database_id`): `READ FM.UI.NationReference|825307168=28;1198877028=1;1685218662=<167772160 + fmsave nation_id>|1851878757` returns the display string `"\u0001…\u0002<name>\u0001"` (e.g. nation_id 170 → Spain); unknown ids return `null`. Read-only; used by Scouting › Scout in FM (Focus) and the Scouting Nationality / Club country filters to name the nation chips (`FmbClient::nation_names`). Verified FM27 27.1.1, plugin 0.4.2.

### Next opponent (verified FM27, used by My team › Opponent › Next opponent from FM)
`TeamReference|825307168=28;<session>;1685218662=<my team>` property `1852130921` = next fixture (`1668247142` = the previous
one) → `FixtureReference` whose `1717663572` / `1718119764` are the two teams (`1717859429` the date). Opponent's players:
`TeamReference|…=<their team>` property `926359584` (list of `PersonReference`; `1400137537` is the staff). Each player's
`PersonReference` `1970170212` = fmsave `unique_id` → the save database gives the attributes (52/52 matched for RB Salzburg).

### Live squad from FM (verified FM27, used by Generate tactic / Squad › Refresh squad from FM)
`TeamReference|…=<my team>` property `1851878757` = club name, `926359584` = player list (`PersonReference`). On FM27 `27.2.1`, `926359584` also includes players loaned out to other clubs, so `read_squad` intersects it with `TeamTrainingReference|1432578628` (`PROP_TRAINING_PLAYERS`, which lists only players currently at the club's team) whenever `manager > 0` and the training list is non-empty.
Per `PersonReference`: name `1851878757` · `unique_id` `1970170212` · age `825565216` · height cm `825761824` ·
preferred foot `1244885353` (left `842276896`, right `842211360`, 1–20) · positions `1785291618` (list of `{bit 1349481321, rating 1886680684}`) ·
visible attributes in 5 lists: physical `1095920457`, technical `1198541656`, set pieces `1667594052`, mental `2018531687`,
goalkeeping `1515086679` (each item: value `1112556614.829967672`, language-independent attribute id `1095398731.1768169504`, 0–46).
30 players (330 properties) read in ~450 ms; preserves `fmsave`-only extras (CA/PA, personality, hidden attributes, contract) by `unique_id`.

### Live targeted scouting refresh (`crates/core/src/live/fmbridge/scouting.rs`)
- **`FmbClient::read_persons(person_ids, default_club)`:** deduplicates non-zero FM `person_id`s in order, batch-reads the 11 core `PersonReference` properties above in one `READ` call, skips incomplete entries (empty name or fewer than 3 attributes), seeds the session `person_ids` cache (`unique_id -> person_id`), and returns `Vec<BridgeLivePerson>`.
- **`FmbClient::refresh_players_by_uniq(targets, allow_search_lookup, say)`:** resolves each target's `unique_id` through the session `person_ids` cache first (seeded by `read_squad`, `next_opponent`, `find_person`, `read_persons`, and `seed_person_ids`) so warm refreshes issue zero `WRITE` commands. When `allow_search_lookup` is `true`, uncached targets fall back to `find_person` (`WRITE SearchReference` + `unique_id` confirmation); when `false`, uncached targets are returned in `missing` with `search_lookups = 0` and no writes. All resolved `person_id`s are then batch-fetched in one `read_persons` call and can be merged into `ScoutDb` via `merge_live_players_into_scout_db` (updating visible attributes, positions, age, height, foot, name, and club while keeping `fmsave`-only fields intact).

### Team Instructions › Set For (Next Match vs All Matches) (FM 27.2.1, plugin 0.4.5)
- Recorded from FM's own clicks (`RECORD 1` / `EVENTS`, one action per round: FM's clock fills the 500-entry buffer in minutes):
  *Set For* is event `1933068080` on `TeamTacticReference` (the usual team pairs) with `["System.Boolean","True"]` = Next Match (temporary),
  `"False"` = All Matches (permanent). A Tempo press under Next Match sent the ordinary `862931569` event with the same pairs: the order carries
  no scope, the *Set For* toggle does.
- Sent through the bridge: `1933068080 True` switched FM's screen from All Matches to Next Match, and Tempo presses sent after it
  landed under Next Match (seen on FM's screen). FM shows *Set For* only on match day (Team Selection › Team Instructions) and puts
  the previous instructions back after the match (FM's own behaviour, not something the app does).
- Native: `FmbClient::apply_team_instructions(ti, next_match)` (`FmbIds::TACTIC_SET_FOR_NEXT_MATCH`, with `apply_next_match_tis` as a shorthand). `apply_tactic` always sends `1933068080 False` before writing full base TIs so a prior next-match toggle never redirects a full tactic apply.
- Opposition instructions (seen once, not decoded): changing one OI wrote property `1865705799` on `TeamTacticReference` with
  `1651271022=0` (not `1`), value `{1886680684: option, 1903577654: label}` ("Always", then "-" when reverted). The opponent player
  and the instruction were not in that write.

### Tactic › Apply in FM (verified on FM's screen, plugin 0.4.2)
- Active tactic = `TeamTacticReference|825307168=126;<session>;1651271022=1;1685218662=<team>`.
- Mentality: `WRITE …|1162170689 {1886680684: n, 1903577654: label}` (options in `1280014444`: Very Defensive 1 … Balanced 4, Positive 5 …). Name `1851878757`, style `1836216183` (presets `1214728517`).
- Move a position: event `21` {`929121399` {`929121399` from-bits, `1769491558` in-possession, `857762170` slot}, `944851554` {`944851554` to-bits, `1769491558`}}. Left/right of a central pair: **left = 2^20, right = 2^21** (DCL = 16 + 1048576). Slots list: `1919628150` (11 records: `1414752632` slot, `1835167823` IP position, `1668237639` OOP position, `1886157170` player).
- Role event `1467503190` works in and out of possession (`1265792339` True/False); role bits are 64-bit (plugin ≥ 0.4.2).
  Read back: IP role = `930166885`[slot].`1698852728`; OOP role = `1798391651`.`1417167458`[slot].`1349481322` minus the flags 2^21..2^23
  (since FM27 27.2.0 `1798391651` is a record and the slot list sits in its entry `1417167458`; before that it was the list itself).
  The app's role → FM bits table is `FmbIds::TACTIC_ROLES` (69 of 77 roles; the other 8 weren't on the positions clicked).
- Team instructions: event `862931569` = › next option, `1249276755` = ‹ previous; value = instruction id (1–30). The arrows
  stop at the ends, and FM drops presses that arrive too fast (150 ms between presses). Table: `FmbIds::TACTIC_TIS`
  (instruction id, number of FM options, app option → FM option). Ids 2, 13 and 14 never appeared.
- Reading the instructions (`TREE`, plugin `0.4.4+`, read-only; verified live on FM27 27.2.1 with two tactics): bind `tactic` to
  `TeamTacticReference` and read `tactic.<property>`. Team: `FmbIds::TACTIC_TI_READS` (property, FM option code → app option).
  Player: set `TeamSelectionIndex` (slot), `PlayerInstructionGroupID` (0–16) and `InPossession` (False for 11–14), then read
  `SelectedPlayerInstruction` (`FmbIds::TACTIC_PI_NAMES`) and `PlayerInstructionGroupIsTweaked`, which is True only for the ones the
  user set (the ones a role brings read False). Only the active tactic can be read.
  Used by `FmbClient::read_active_tactic`.
- Out-of-possession formation: same move event with `1769491558` False (slot id in `857762170`); the slot's OOP position is `927294289`.
- **Moves and roles are confirmed one by one.** With FM's Tactics screen closed (e.g. on the Portal), FM drops most moves sent
  150 ms apart and role changes sent 80 ms apart: a new tactic stayed at its 4-4-2 default after 6 moves, while the same moves
  sent alone landed. Each move (in and out of possession) and each role change is now read back and re-sent while the slot
  still shows the old value (`MOVE_ATTEMPTS` × `MOVE_POLL_MS`); the report shows how many FM confirmed.
- **Create a new tactic** (`FmbClient::create_tactic`, verified on FM's screen; sequence from FM27 Assistant's TacticFm.cs): event `1412787285` (new), write the
  style `1381059181` (10 = Clean Slate), wait ~3.5 s, event `1515149153` twice (Next), event `879515246` (confirm); the app then
  applies the tactic on it. **Do not send event `90` first**: replaying the recorded wizard with it replaced the active tactic.
  FM keeps at most 3 tactics (with 3 the app refuses). The list of tactics = the tactic menu `1949648203`, item id 0 ("Copy
  Tactic") submenu `876950356` (the recruitment screen's list stays stale after a delete).

### Player instructions (applied by Apply in FM, verified on FM's panel)
- Panel = tiles ("categories") per role; ids (same for Winger / Wing-Back; other roles show a subset, some tiles are LOCKED by the role and FM ignores
  presses on them): in possession 0 Attacking Width, 1 Dribbling Direction, 2 Dribbling Frequency, 3 Forward Runs, 4 Freedom of Movement,
  5 Hold Up Ball, 6 Shooting, 7 Passing Strategy, 8 Passing Risk, 9 Crossing Strategy, 10 Cross From; out of possession 11 Trigger Press,
  12 Marking, 13 Tackling, 14 Marking Target. The table app instruction -> (category, ‹ presses) is `FMB_IDS.tactic.pi`.
- Events: `1668445233` (›) / `1668445234` (‹) {`1414752632` slot, `1449616730` category, `1265792339` in-possession}. The options CYCLE (wrap).
  **Only ‹ works on any tile; › only works on the tile the user last clicked by hand** (which is why ‹ is all the app uses).
- Revert to role defaults: `1984657952` {slot, `1265792339`, `1936487524` {0, label}}: every tile back to Standard, the starting point for the presses.
- Scope: the panel has "Apply to: Position / Player"; the events change the Position scope. Presses not verified for Hold Up Ball
  (category 5), Marking Target (14) and Attack Box Side/Depth (15/16), so the app reads them but does not send them.

### Youth team schedules (verified on FM27 27.2.1, plugin 0.4.4, 18 Dec 2026, on a throwaway save)
Binding `team` to `@game.GameCurrentManagerClubTeam.Club.YouthTeam` (`FmbIds::TREE_YOUTH_TEAM`) in the week `TREE` makes
`~Human.TrainingCalendar` resolve the youth team's calendar: the returned `CalendarReference` carries that team
(`1415930221`) and the week shows the youth team's own schedule. Its control record names the youth coach
(`1986096245 = False`, staff person in `1313885274`). Sending `CAL_EV_CONFIRM_SCHEDULE` with the manager-control record to
that calendar set the U19s' week (read back with `fmb training weeks --youth`) and left the first team's weeks unchanged.
The read-back still shows the youth staff in control. `Club.ReserveTeam` and similar names resolve to null; a B team is
only reachable through `Club.Teams` (not used).

### Tactical Effectiveness (read-only, verified on FM27 27.2.1, plugin 0.4.4, 18 Dec 2026)
`READ FM.UI.TeamTacticReference|<tactic_pairs>|1311855725` returns the report behind Tactics › Tactical Effectiveness
(`FmbClient::read_tactical_effectiveness`, `fmb training effectiveness`). Every value sits at `<node>/1769485108/1298233430`
(0–100): the root is the overall value; areas `1365450872` Next Match Info, `1865496643` Player Ability, `1949593395`
Player Buy-In, `1467490370` Tactical Understanding. Inside Tactical Understanding: Tactical Complexity `829771887` and the
eight areas Passing Style `1682337336`, Build Up `1346983500`, Chance Creation `1851221328`, In Possession Shape
`1766019907`, Line of Engagement `1465214799`, Pressing Intensity `893544560`, Pressing Trap `1482045284`, Out Of
Possession Shape `1127771733` (each carries code 13–20 in FM's session order under `944066665/825241632`). Feedback text
is at `<area>/540165714/1952807028` and, for Tactical Understanding, `1835545161` / `1953919297`. The mapping was checked
against the screen: each area's feedback text and factor count, the eight TU colours, and "dedicate more time to Build
Up" pointing at the lowest area (39). Per-player values sit in list `926359584` (not read yet).

### Training (verified on FM27 27.2.1, plugin 0.4.2)
All IDs live in `FmbIds` (`crates/core/src/live/fmbridge/ids.rs`) and are exercised by `ta-core` (`optimize_training`, `build_calendar_week_edits`, `optimize_coach_assignments`) and `fmb training …`:

- **Safety rule (`PlayerTrainingReference`):** **never send `PlayerTrainingReference` with `person_id <= 0` — it crashes FM27.** `FmbClient::validate_player_training_ctx` enforces `person_id > 0`, `team > 0`, and `manager > 0` before every read or `SENDJ`.
- **Individual Training (`FM.UI.PlayerTrainingReference`, pair type `77`):**
  Pairs `825307168=77;<session>;1348620377=<manager>;1348825715=<person_id>;1416196963=1`. Read-mutate-`SENDJ` in place:
  - Additional Focus: prop `1347709286`, key `1916366157`, event `1280659764` (`-1` None, `5..=8` set pieces, `9..=12` everyone, `13..=28` outfield, `29..=32` GK Shot Stopping / Handling / Sweeping / Distribution; `-2` is reported for players out on loan). `PT_PROP_FOCUS_OPTIONS` lists the options FM allows for that player, with the attributes each one trains.
  - IP Position / Role: prop `1347707238`, key `1484020313` (pos bit `1349481321` + role bit `1886680684`), event `2052018511`.
  - OOP Role Training: prop `1180201071`, key `1177831020`, event `1176516205` (`-28..=7` outfield OOP roles, `50` None; FM lists None for every outfield player too).
  - Training happiness (read-only, verified live on 27.2.1, plugin 0.4.6): `PersonReference` prop `1680959284`, label `1684370275` ("Satisfied" / "Concerned"), score `540231745`, current and past negatives as text in FM's language `911109461`, positives `911109460`. Open complaints start with "Feels …" or "Unhappy …", past ones with "Had …". Read by `FmbClient::read_player_training`.
  - Intensity: prop `1347709266`, event `1735948081` (`-1` Automatic, `0` Half, `1` Normal, `2` Double, `9` No pitch or gym work; context `1702257780` with `DynamicReference` team `1416914273` + staff `1313885274`).
- **Rest & Condition Intensity (`FM.UI.TeamTrainingReference`, pair type `128`):**
  Pairs `825307168=128;<session>;1348620377=<manager>;1416914273=<team>`.
  Read prop `1164198760` (`READAT auto` first, fallback `READ`; tier `1668179054` `0..=4`, value `1936545090` / `1247966831`).
  Write event `1681470056` with `{1886680684: intensity (0..=3), 1903577654: label, 1668179054: tier (0..=4)}`.
- **Coach Assignments (`FM.UI.TeamTrainingReference`, pair type `128`):**
  Read prop `1700935276` (coach list `1383421003`, workloads `1718444630`, best stars `1264022354`; per coach: person `1348548403`, internal ID `1768842360`, 9 categories `0..=8` with `can_assign` `1299866233`, `is_assigned` `2004116555`, `cat_id` `1667331175`, rating `1464367445`.`1298233430`). Coach names are batch-read via `PersonReference|1851878757`.
  Write assign event `1131895105` / unassign event `1817538425` (clear all `1885876307`) with `{1768842360: internal_id, 1667331175: cat_id}`.
- **Mentoring Groups (`TeamTrainingReference` + `FM.UI.MentoringGroupReference`, pair type `65`):**
  Group pairs `825307168=65;<session>;1769566810=<team>;1835493732=<group_id>`.
  Read active IDs via `TeamTrainingReference|2035896393` (list `1178874724`), falling back to `UIKEYS MentoringGroupReference` (team `1769566810`) + batched `READ` probing of `MentoringGroupReference|...|1851878757` (`MG_PROP_NAME`) when `2035896393` returns `PersonReference`s / `[]` (FM27 `27.2.1` — finds live groups even when Training › Mentoring is closed and filters out `null`/deleted IDs); name `1851878757` (plain JSON string), members `1919492167`, count `1668771444`. `TR_PROP_MENTORING_PLAYERS` (`1734763623`, key `1800099193`) lists only *unassigned* eligible players, so `mentoring_persons_of` unions it with members of currently active mentoring groups.
  Events: `TeamTrainingReference` delete `62` (`DynamicNumber` group ID, deleted in descending order), add `63` (`NullReference`, which allocates a monotonically increasing group ID — never reusing deleted IDs — discovered via `create_mentoring_group_auto` polling before writing contents); `MentoringGroupReference` edit members requires `WRITE` to `1919492167` (`MG_PROP_MEMBERS`) **before** `SENDJ 64` (array of `PersonReference` refs, 3+ valid `person_id > 0`; verified live on FM27 `27.2.1.2536568`), rename `74` (`System.String`). `apply_mentoring_groups_with_map` keeps exact matches untouched, deletes extra and member-conflicting groups first in descending order, updates non-conflicting slots in place, and creates additional targets at FM27's newly discovered IDs; `delete_all_mentoring_groups` deletes all active groups in descending order.
- **Weekly Calendar (`FM.UI.CalendarReference`, pair type `9`, mode `825241632=1`):**
  Pairs `825241632=1;825307168=9;<session>;1214805357=<manager>;1415930221=<team>`.
  Read via `READAT auto FM.UI.CalendarReference|<pairs>|1129607749` (when Training › Calendar is open; day date `1131498817`, day name `2019977333`, slots `1764833643`, match flag `1232295529`; per slot: editable `1299866233`, slot idx `1382758229`, session id `1330735726`, session name `1781943364`, category `1111705668`, match team `1415930221`, slot kind `1332900694` `1001` = match, opponent `1668566864`), falling back to plain `READ` on the always-available 2-week overview `1769563753` (start date `1415080048`, 7 day keys `CAL_WEEK_DAY_KEYS`) when Training › Calendar is closed. Match-day detection avoids matching `"Match"` inside session names (such as *Match Prep* / *Match Review*) and instead uses `1232295529`, `slot_kind == 1001`, non-null opponent `1668566864`, match team `1415930221`, or uneditable non-session slots.
  Write grouped by week: begin week edit `1222759635` → per slot select `1483633258` + confirm `3824478846` (session `1330735726`) → commit `4108082463` (cancel on error `4108082471`), followed by read-back verification (`read_training_calendar`) with one single-slot retry per unconfirmed slot (`apply_calendar_edits`).
- **Schedule Library & Whole-Week Apply (`FM.UI.CustomTrainingScheduleReference`, pair type `26`, + `CalendarReference` mode `1`):**
  Pairs `825307168=26;<session>;1214805357=<manager>;1415930221=<team>`. Read prop `2004448103` (`SCHED_PROP_ALL_LIST`) for all built-in and custom schedules (category header `1383036740`, children `876950356`, custom flag `1886745411`, built-in category `1953723504`, match variant `1953713495`, sub-variant `1953715785`, uid `1970170212`, description `1953719397`, name `1851878757`; skips action rows `"Delete Schedule"` / `"New Schedule"`).
  Apply a whole native FM schedule to any Monday `YYYY-MM-DD` with a single event `1632595570` (`CAL_EV_CONFIRM_SCHEDULE`) on `CalendarReference` mode `1` (`calendar_week_schedule_record`, using `CAL_KEY_DATE` `1131498817`, control `1832409396` → `1986096245` / `1313885274` / `-8388609`, null slot `1698255955`, descriptor `1702257780`).
- **Training weeks for any date (`TREE`, plugin `0.4.4+`; paths from FM27AutoTraining by kase93, MIT; verified live on FM27 27.2.1 on 18 Dec 2026: `fmb training weeks` read Jul 2026–Mar 2027 including a locked week, and a season apply read back on the planned schedules):**
  `FmbClient::read_training_weeks` builds one context node per Monday: `Human` = `@game.GameCurrentManager`, `team` = `@game.GameCurrentManagerClubTeam.Club.MainTeam`, `Date` = the Monday, `calendar` = `~Human.TrainingCalendar`, plus the `FmbIds::TREE_WEEK_BINDS` context FM needs before it exposes the control record. It reads `calendar.TrainingScheduleWeek` (null past the plannable horizon; the record also holds the week's days and sessions, past weeks of the season included, under the same keys as the calendar: date `1131498817`, session id `1330735726`) and its `WeekStartDate`, `CanEditTrainingSchedule`, `TrainingScheduleID`, `TrainingScheduleName`, plus `Human.TrainingCalendar.GeneralTrainingHumanControlled` and the `calendar` reference (8 weeks per call, 4 s materialisation wait).
  `apply_native_weeks` (season apply, single-week apply, `fmb training week-schedule`) uses it: weeks past the horizon are skipped, locked weeks (`CanEditTrainingSchedule = false`) and weeks already on the schedule (same UID or name) are left alone, weeks with training delegated to staff (`1986096245 = false`) are reported. The rest get `CAL_EV_CONFIRM_SCHEDULE` sent to the calendar reference the tree returned, with FM's own control record (the recorded default if the plugin cannot rebuild it). Every week is then read back; unconfirmed weeks are resent once and reported as `expected "X", found "Y"`.
- **Batch `.fmf` Custom Schedule Import (`FM.UI.ApplicationReference`, pair type `5`, plugin `0.4.3+`):**
  With *Training › Schedules › Custom › Load* open in FM27, `READAT auto FM.UI.ApplicationReference|825307168=5|1383756653` (`APP_PROP_FILE_LIST`) returns the visible `SI.Bindable.DynamicReference` file entries (`542196834` `System.Boolean` directory flag — directories skipped, `1131498817` `SI.Core.DateTime`, `840966176` `SI.Core.SmallMessage` `"b64:"`, `1851878758` stem name with `1684370275` / `1818715758` fallbacks, `1718052462` folder path). When the Load popup isn't open, `FmbClient::batch_import_fmf_schedules_with_fallback` automatically falls back to scanning FM27's `schedules/` folder on disk (`ta_backend::os::fm_schedules_dir` + `list_fmf_schedule_files`), synthesizing `SI.Bindable.DynamicReference` entries via `synthesize_fmf_file_entry`, priming the custom schedule loader (`SCHED_EV_BEGIN_CUSTOM` `1132029239` + `CAL_EV_CONFIRM_SCHEDULE` `1632595570` on `CustomTrainingScheduleReference`), and verifying via `read_fm_schedules` after the first import that the custom schedule count increased (aborting cleanly with an actionable prompt if FM27's loader isn't active yet). Each non-existing custom schedule is imported consecutively (`150 ms` spacing) via `SENDJ 1330932841 FM.UI.ApplicationReference 825307168=5 <json>` (`EventLoadAddOn` / `APP_EV_LOAD_ADDON`, payload `load_addon_schedule_record` with addon type `0`, `TeamReference`, and selected entry `1936487524`) without closing the Load popup (`FmbClient::batch_import_fmf_schedules` / `batch_import_fmf_schedules_with_fallback`, CLI `fmb training import-fmf [--dir DIR] [NAME …]`, and the UI's 1-click **Import All .fmf to FM** button in Training › Season Schedule Planner).
- **Season Scan & Full-Season Fixtures (`CalendarReference` mode `0` + `TeamReference|1413904460`):**
  Season months list via `CalendarReference|825241632=0;825307168=9;<session>;1214805357=<manager>;1415930221=<team>` prop `1769027937` (`CAL_PROP_MONTHS`) alongside the 2-week overview `1769563753` for `current_date`.
  Fixtures via `READAT auto TeamReference|…=<my team>|1413904460` (`TEAM_FIXTURE_LIST` / `TFxL`, which yields all season matches when Schedule/Fixtures is open in FM27 and the next 10 otherwise), falling back to `CalendarReference` mode `0` prop `1129607749` (`CAL_GENERAL_KIND_FIRST_TEAM_MATCH = 0`). Each `FixtureReference` yields date `1717859429` (`FIXTURE_PROP_DATE`) and competition `1668246896` (`FIXTURE_PROP_COMP`, resolved via `CompReference|1851878757`).

- **Client timing (`live/fmbridge/`, `bridge.rs`):** the TCP socket sets `TCP_NODELAY`. Fixed sleeps that waited for FM to apply an event are replaced by `FmbClient::poll_until` read-backs where the client already reads the result (move and role confirm, `apply_xi`, `create_tactic`, `find_person`, `create_focus`, calendar commit). Individual Training reads its three props in one batched `READ` and writes only the props that differ; rest intensity skips rules already live; mentoring skips the delete and recreate when the live groups already match by name and members.

## Rules (read before touching the bridge)
- **Never replay the recorded "Create New Tactic" wizard with event 90**: it replaced the active tactic. Use `FmbClient::create_tactic` (wizard: new, style, Next, Next, confirm); FM holds at most 3 tactics.
- Never patch SetData/AddData/SetTarget at plugin load (crashed FM before the main menu); `DATAHOOK 1` mid-game is fine.
- `SEQ 1` logs to `bridge_seq.txt` at ~100 MB/min: turn it off (`SEQ 0`) when done; FM can stall past ~0.5–1.5 GB.
- Don't touch the user's saves; ask before changing a real game; keep port 27029 and the Harmony ids unique.
- BepInEx 6 (IL2CPP) is a prerequisite the app does not install. FM-facing actions are verified with the `fmb` tool (`cargo run -p ta-bridge`, see above); the native client is `crates/core/src/live/fmbridge/` (`FmbIds` in `ids.rs`).

## Open gaps
1. **Roles without an FM id (8 of 77):** ocb, cwcb, swcb, hwb, prwb, fr, ss, soam. Click a player in a position where the role exists in FM and read the role list (`fmb enumerate ti` / `fmb enumerate pi` show the technique).
2. **App instructions with no FM tile:** player instructions Hold position, Move into channels, Arrive Late, Attack the Defensive Line, Target Near Post, Target Centre, Target Far Post (these three are Attack Box Side in FM; until v5.8.1 they were wrongly sent to 9 Crossing Strategy, which now carries only Cross to far post); team instruction "Play for Set Pieces → Balanced". Hold Up Ball (5), Attack Box Side/Depth, Marking Target options and the second option of Marking (12) were never mapped.
3. **Not decoded:** penalty order (`1649488964`), long throws / taker list moves (`1144009829`), opposition instructions (one write seen, see *Set For › Next Match*), captains, Position vs Player scope of player instructions (only Position is written), team-instruction ids 2, 13, 14.
4. **Opposition report and live match data:** not started. Leads: FM's opposition analysis screen and `MatchTacticReference` (same event ids as the tactic).
5. **Player Search screen channel/reference property:** the exact table/channel property id for FM27's Player Search results is not yet confirmed from a live session. `probe_player_search_screen` (exposed via `fmb probe-search`) and `read_player_search_screen` (`FmbIds::SEARCH_SCREEN_TAP_FILTER = "Search"`) read-only probe `REFS` + `TAP Search` and extract candidate `KEY_PERSON_ID` (`1685218662`) values from `PersonReference` / `SearchResultReference` payloads to batch-read visible players with `read_persons` and discover the exact live screen reference.
