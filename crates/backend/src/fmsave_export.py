import csv, datetime, itertools, json, sys, fmsave
from fmsave import Nation, Player, export

save_path, db_out, nat_out, info_out, squad_out, cols_arg = sys.argv[1:7]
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
