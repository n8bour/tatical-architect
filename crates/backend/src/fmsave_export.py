import csv, datetime, itertools, json, sys, fmsave
from fmsave import Nation, Player, export

save_path, db_out, nat_out, info_out, squad_out, cols_arg, clauses_out, budget_out, offers_out = sys.argv[1:10]
req_cols = [c.strip() for c in cols_arg.split(",") if c.strip()]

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
    # Open bids for the managed club's players (fmsave marks these fields as unconfirmed).
    try:
        offers = [o for o in s.transfer_offers() if o.seller_club_uid in managed_uids]
    except Exception:
        offers = []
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
