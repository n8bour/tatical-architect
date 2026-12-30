import csv, datetime, itertools, json, sys, fmsave
from fmsave import Nation, Player, export

save_path, db_out, nat_out, info_out, squad_out, cols_arg, clauses_out, budget_out, offers_out = sys.argv[1:10]
league_out = sys.argv[10] if len(sys.argv) > 10 else None
tactics_out = sys.argv[11] if len(sys.argv) > 11 else None
req_cols = [c.strip() for c in cols_arg.split(",") if c.strip()]

# Column and side flags FM adds to the role bits (`FmbIds::TACTIC_OOP_ROLE_SIDE_MASK`).
ROLE_FLAGS = 0xE00000

def _read_tactics_without_routines():
    """fmsave 0.26 gives up on a team's tactics when it cannot read that team's set-piece routines,
    which happens with the first team on FM 27.2.1. The tactics come before the routines and fmsave
    still checks each one whole, so the routines are reported as read."""
    from fmsave.readers import tactics as reader
    read_groups = getattr(reader, "_read_routine_groups", None)
    if read_groups:
        reader._read_routine_groups = lambda *args: (read_groups(*args)[0], True)

def _role_bits(slot, phase):
    """The slot's current role. `role_bits` alone is an older one: the role is split between the last
    setting unit and `trail_bits`. Checked against the running game on all 22 roles of a tactic."""
    units = getattr(slot, phase + "_settings")
    low = units[-1].second_bits_high if units else slot.unknown[phase + "_role_bits"] >> 32
    return (slot.unknown[phase + "_trail_bits"] << 32 | low) & ~ROLE_FLAGS

def _watch_selected_tactics():
    """Fills the returned dict with each team's selected tactic index as fmsave walks the save. It is
    the 32-bit word before the 16-bit tactic count (-1 without tactics), which fmsave does not ship.
    Checked against the running game and on saves with different selected tactics."""
    from fmsave.readers import tactics as reader
    selected = {}
    read_part = getattr(reader, "_read_selection_part", None)
    if read_part:
        def watch(section, start, *args):
            part = read_part(section, start, *args)
            team_id = int.from_bytes(section[start:start + 4], "little")
            selected[team_id] = int.from_bytes(section[part.end - 6:part.end - 2], "little")
            return part
        reader._read_selection_part = watch
    return selected

def _first_team_tactics(save, club_uids, players):
    _read_tactics_without_routines()
    selected = _watch_selected_tactics()
    uid_to_uniq = {p.uid: p.unique_id for p in players if p.uid is not None and p.unique_id is not None}
    mine = lambda row: row.club_uid in club_uids and row.team_slot == 0
    xi = {x.slot: x.player_uid for x in save.selections() if mine(x) and not x.substitute}
    rows = []
    for t in filter(mine, save.tactics()):
        is_selected = selected.get(t.team_id) == t.index
        # A player defends in the slot his out-of-possession index names.
        defends = [x.out_of_possession_position_index for x in t.slots]
        if sorted(defends, key=str) != sorted(range(len(t.slots)), key=str):
            defends = range(len(t.slots))
        rows.append({
            "name": t.name,
            "mentality": t.mentality.raw,
            "selected": is_selected,
            "slots": [{
                "ip": x.in_possession_mask,
                "ip_role": _role_bits(x, "in_possession"),
                "oop": t.slots[d].out_of_possession_mask,
                "oop_role": _role_bits(t.slots[d], "out_of_possession"),
                # The save has one XI, for the selected tactic.
                "player": xi.get(x.number) if is_selected else None,
                "player_unique_id": uid_to_uniq.get(xi.get(x.number)) if is_selected and xi.get(x.number) is not None else None,
            } for x, d in zip(t.slots, defends)],
        })
    return rows

with fmsave.open(save_path) as s:
    players = list(s.players())
    try:
        nations = list(s.nations())
    except Exception:
        nations = []
    try:
        managed_uids = frozenset(m.club_uid for m in s.managed_clubs())
    except Exception:
        managed_uids = frozenset()
    # The managed club's latest finance month (only some clubs keep a series; none is fine).
    try:
        months = [m for m in s.finances() if m.club_uid in managed_uids and m.month is not None]
        budget_month = max(months, key=lambda m: m.month, default=None)
    except Exception:
        budget_month = None
    try:
        tactics = _first_team_tactics(s, managed_uids, players) if tactics_out else []
    except Exception:
        tactics = []
    # Open bids for the managed club's players (fmsave marks these fields as unconfirmed).
    try:
        offers = [o for o in s.transfer_offers() if o.seller_club_uid in managed_uids]
    except Exception:
        offers = []
    # Exact domestic league membership & standings (table after matchday 1, fixtures pre-season).
    league_meta = None
    league_rows = []
    try:
        club_nat = {}
        for p in players:
            cu = getattr(p, "club_uid", None)
            cn = getattr(p, "club_nation_id", None)
            if cu is not None and cn is not None and cu not in club_nat:
                club_nat[cu] = cn
        managed_nats = {club_nat[u] for u in managed_uids if u in club_nat}

        if managed_uids and league_out:
            # Tier 1: live league_tables()
            table_cands = []
            try:
                for tbl in s.league_tables():
                    rows = getattr(tbl, "rows", ()) or ()
                    if len(rows) < 6:
                        continue
                    has_managed = any(
                        r.club_uid in managed_uids and (r.team_slot is None or r.team_slot == 0)
                        for r in rows
                    )
                    if not has_managed:
                        continue
                    known_nat = 0
                    same_nat = 0
                    for r in rows:
                        cn = club_nat.get(r.club_uid)
                        if cn is not None:
                            known_nat += 1
                            if cn in managed_nats:
                                same_nat += 1
                    is_dom = (same_nat * 4 >= known_nat * 3) if known_nat > 0 else False
                    max_played = max((r.played or 0 for r in rows), default=0)
                    table_cands.append((
                        1 if is_dom else 0,
                        1 if len(rows) >= 8 else 0,
                        len(rows),
                        max_played,
                        tbl,
                    ))
            except Exception:
                table_cands = []

            if table_cands:
                table_cands.sort(key=lambda x: x[:4], reverse=True)
                best_tbl = table_cands[0][4]
                league_meta = (
                    getattr(best_tbl, "competition_id", None),
                    getattr(best_tbl, "competition_name", None) or "",
                    "table",
                )
                for r in best_tbl.rows:
                    league_rows.append((
                        "" if r.club_uid is None else r.club_uid,
                        r.club_name or r.club_short_name or "",
                        r.position if r.position is not None else "",
                        r.played or 0,
                        r.points or 0,
                        r.goals_for or 0,
                        r.goals_against or 0,
                    ))
            else:
                # Tier 2: fixtures() fallback for pre-season before matchday 1
                try:
                    by_comp = {}
                    for fx in s.fixtures():
                        cid = getattr(fx, "competition_id", None)
                        if cid is None:
                            continue
                        h_uid = getattr(fx, "home_club_uid", None)
                        a_uid = getattr(fx, "away_club_uid", None)
                        h_slot = getattr(fx, "home_team_slot", None)
                        a_slot = getattr(fx, "away_team_slot", None)
                        if h_slot not in (None, 0) or a_slot not in (None, 0):
                            continue
                        entry = by_comp.setdefault(cid, [getattr(fx, "competition_name", None) or "", 0, {}])
                        if not entry[0] and getattr(fx, "competition_name", None):
                            entry[0] = fx.competition_name
                        if h_uid is not None and h_uid not in entry[2]:
                            entry[2][h_uid] = getattr(fx, "home_club_name", None) or getattr(fx, "home_club_short_name", None) or ""
                        if a_uid is not None and a_uid not in entry[2]:
                            entry[2][a_uid] = getattr(fx, "away_club_name", None) or getattr(fx, "away_club_short_name", None) or ""
                        if h_uid in managed_uids or a_uid in managed_uids:
                            entry[1] += 1
                    fx_cands = []
                    for cid, (cname, m_count, clubs) in by_comp.items():
                        if m_count < 10 or len(clubs) < 6:
                            continue
                        known_nat = 0
                        same_nat = 0
                        for cu in clubs:
                            cn = club_nat.get(cu)
                            if cn is not None:
                                known_nat += 1
                                if cn in managed_nats:
                                    same_nat += 1
                        is_dom = (same_nat * 4 >= known_nat * 3) if known_nat > 0 else False
                        if not is_dom:
                            continue
                        fx_cands.append((m_count, len(clubs), cid, cname, clubs))
                    if fx_cands:
                        fx_cands.sort(key=lambda x: (x[0], x[1]), reverse=True)
                        _, _, cid, cname, clubs = fx_cands[0]
                        league_meta = (cid, cname, "fixtures")
                        for cu, cn_name in clubs.items():
                            league_rows.append((cu, cn_name, "", 0, 0, 0, 0))
                except Exception:
                    league_meta = None
                    league_rows = []

            # Optional board objective for the chosen competition
            league_obj = ""
            if league_meta is not None and league_meta[0] is not None:
                try:
                    chosen_cid = league_meta[0]
                    matches = [
                        o for o in s.competition_objectives()
                        if o.club_uid in managed_uids and o.competition_id == chosen_cid
                    ]
                    if matches:
                        league_obj = _fmt_cell(matches[-1].kind)
                except Exception:
                    league_obj = ""
        else:
            league_obj = ""
    except Exception:
        league_meta = None
        league_rows = []
        league_obj = ""
    info = s.info

all_p_cols = list(export.column_names(Player))
known_p_cols = frozenset(all_p_cols)

def _fmt_cell(v):
    if v is None:
        return ""
    lbl = getattr(v, "label", None)
    if lbl is not None:
        name = getattr(lbl, "name", None)
        return name.lower() if isinstance(name, str) else str(lbl)
    if isinstance(v, (datetime.date, datetime.datetime)):
        return v.isoformat()
    return v

def _try_fast_write_csv(objs, cols, path):
    if not objs:
        with open(path, "w", newline="", encoding="utf-8") as f:
            csv.writer(f).writerow(cols)
        return True
    p0 = objs[0]
    nested = {}
    for attr in dir(p0):
        if attr.startswith("_") or attr == "COMPUTED_FIELDS":
            continue
        val = getattr(p0, attr)
        if hasattr(val, "__dataclass_fields__") or hasattr(val, "__dict__"):
            nested[attr] = val
    getters = []
    for col in cols:
        if hasattr(p0, col):
            getters.append(lambda p, c=col: getattr(p, c))
            continue
        found = None
        for nname, nobj in nested.items():
            prefix = nname + "_"
            if col.startswith(prefix):
                sub = col[len(prefix):]
                if hasattr(nobj, sub):
                    found = lambda p, a=nname, s=sub: getattr(getattr(p, a), s) if getattr(p, a) is not None else None
                    break
        if found is None:
            return False
        getters.append(found)
    with open(path, "w", newline="", encoding="utf-8") as f:
        w = csv.writer(f)
        w.writerow(cols)
        for p in objs:
            w.writerow([_fmt_cell(g(p)) for g in getters])
    return True

if req_cols and all(c in known_p_cols for c in req_cols):
    try:
        if not _try_fast_write_csv(players, req_cols, db_out):
            rows = export.flat_rows(players, Player)
            if players:
                first = export.select_columns(next(rows), req_cols)
                rows = itertools.chain((first,), rows)
            export.write_csv(rows, req_cols, db_out)
    except Exception:
        export.write_csv(export.flat_rows(players, Player), all_p_cols, db_out)
else:
    export.write_csv(export.flat_rows(players, Player), all_p_cols, db_out)

nat_cols = list(export.column_names(Nation))
export.write_csv(export.flat_rows(nations, Nation), nat_cols, nat_out)

# Minimum-fee release clauses per player (uid -> fee per clause kind). Relegation and
# non-promotion releases are conditional, so they are left out. The domestic clauses
# carry days to expiry from the contract start; expired ones no longer apply.
RELEASE_FIELDS = {0x00: "general", 0x12: "domestic", 0x11: "domestic_higher", 0x10: "foreign"}
EXPIRING_KINDS = (0x11, 0x12)

def _release_fees(p, today):
    c = getattr(p, "contract", None)
    fees = {}
    for cl in ((c.clauses or ()) if c else ()):
        try:
            kind_raw = getattr(getattr(cl, "kind", None), "raw", None)
            field = RELEASE_FIELDS.get(kind_raw)
            val = getattr(cl, "value", None)
            if field is None or val is None or val <= 0:
                continue
            val = int(val)
            if val <= 0:
                continue
            if kind_raw in EXPIRING_KINDS and cl.parameter is not None and c.start and today:
                start_d = c.start.date() if isinstance(c.start, datetime.datetime) else c.start
                today_d = today.date() if isinstance(today, datetime.datetime) else today
                if start_d + datetime.timedelta(days=int(cl.parameter)) < today_d:
                    continue
            fees[field] = min(val, fees.get(field, val))
        except Exception:
            continue
    return fees

release_rows = []
for p in players:
    try:
        fees = _release_fees(p, info.game_date)
        if fees:
            release_rows.append([p.uid] + [fees.get(f, "") for f in RELEASE_FIELDS.values()])
    except Exception:
        continue
with open(clauses_out, "w", encoding="utf-8", newline="") as f:
    w = csv.writer(f)
    w.writerow(["uid"] + list(RELEASE_FIELDS.values()))
    w.writerows(release_rows)

# Stored amounts, not converted: the game can display them in another currency.
with open(budget_out, "w", encoding="utf-8", newline="") as f:
    w = csv.writer(f)
    w.writerow(["club_uid", "month", "transfer_budget_remaining", "wage_budget_weekly", "wage_payroll_weekly"])
    if budget_month and budget_month.month is not None:
        m = budget_month
        w.writerow([m.club_uid, _fmt_cell(m.month), m.transfer_budget_remaining, m.wage_budget_weekly, m.wage_payroll_weekly])

with open(offers_out, "w", encoding="utf-8", newline="") as f:
    w = csv.writer(f)
    w.writerow(["player_uid", "buyer_uid", "buyer", "fee", "instalments", "conditional", "sell_on", "status"])
    for o in offers:
        conditional = [*(o.appearance_fees or ()), *(o.international_appearance_fees or ())]
        w.writerow([
            o.player_uid, _fmt_cell(o.buyer_club_uid), _fmt_cell(o.buyer_club_name), o.fee,
            sum(i.fee or 0 for i in o.installment_fees or ()),
            sum(c.fee or 0 for c in conditional),
            o.next_sale_profit_percent or 0, _fmt_cell(o.status),
        ])

if league_out:
    with open(league_out, "w", encoding="utf-8", newline="") as f:
        w = csv.writer(f)
        w.writerow([
            "competition_id", "competition_name", "source", "objective",
            "club_uid", "club_name", "position", "played", "points", "goals_for", "goals_against",
        ])
        if league_meta is not None and league_rows:
            cid, cname, src = league_meta
            cid_s = "" if cid is None else cid
            for cu, cn_name, pos, played, pts, gf, ga in league_rows:
                w.writerow([cid_s, cname, src, league_obj, cu, cn_name, pos, played, pts, gf, ga])

if tactics_out:
    with open(tactics_out, "w", encoding="utf-8") as f:
        json.dump(tactics, f)

info_obj = {
    "fmsave_version": getattr(fmsave, "__version__", ""),
    "game": info.game,
    "build": info.build,
    "known_build": info.known_build,
    "db_version": info.db_version,
    "game_date": info.game_date.isoformat() if info.game_date else None,
    "time_slot": info.time_slot,
    "section_count": len(info.section_schemas),
    "section_schemas": dict(sorted(info.section_schemas.items())),
}
with open(info_out, "w", encoding="utf-8") as f:
    json.dump(info_obj, f, indent=2, ensure_ascii=True)
    f.write("\n")

if managed_uids:
    squad_players = [p for p in players if p.club_uid in managed_uids]
    export.write_csv(export.flat_rows(squad_players, Player), all_p_cols, squad_out)
