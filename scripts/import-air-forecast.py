"""Export only the mount roles needed by the live forecast. Usage: python scripts/import-air-forecast.py <BA-Units/output>"""
import json
import sys
from collections import defaultdict
from pathlib import Path
from forecast_store import store_label

root = Path(sys.argv[1])
read = lambda name: json.loads((root / name).read_bytes())
table = lambda name: read("tables/" + name + ".json")
assert read("manifest.json")["game_version"] == "1.5.0.1"
dest = Path(__file__).resolve().parents[1] / "src-tauri/src/air/forecast-catalog.json"
units = table("Units")
# Country evidence includes ground-only player-games in the probability denominator.
country_ids = {u["Id"]: u["CountryId"] for u in units if u["CountryId"] in (1, 2)}
dest.with_name("unit-countries.json").write_text(json.dumps(country_ids, sort_keys=True, separators=(",", ":")) + "\n", encoding="utf8")
planes = {p["Id"]: p for p in units if p["CategoryType"] in (5, 6)}
ammo = {r["Id"]: r for r in table("Ammunitions")}
weapon_rows = {r["Id"]: r for r in table("Weapons")}
turrets = {r["Id"]: r for r in table("Turrets")}
mods = {r["Id"]: r["UnitId"] for r in table("Modifications")}
slots, weapons, rounds, defaults = (defaultdict(list) for _ in range(4))
for o in table("Options"):
    if mods[o["ModificationId"]] in planes:
        slots[mods[o["ModificationId"]], o["ModificationId"]].append(o)
for a in table("WeaponAmmunitions"):
    if a["Quantity"] > 0:
        rounds[a["UnitId"], a["WeaponId"]].append((a["AmmunitionId"], a["Quantity"]))
for w in table("TurretWeapons"):
    weapons[w["TurretId"]].append(w["WeaponId"])
for u in table("TurretUnits"):
    t = turrets[u["TurretId"]]
    if t["IsDefault"] and not t["ParentTurretId"]:
        defaults[u["UnitId"]].append(t["Id"])

result = {}
for uid, p in sorted(planes.items()):
    selected, groups = set(), []
    replacements = {}
    for (owner, _), options in sorted(slots.items()):
        if owner != uid:
            continue
        choices = {o["Id"]: [o[f"Turret{i}Id"] for i in range(21) if o[f"Turret{i}Id"]] for o in options}
        replacements.update({o["Id"]: o["ReplaceUnitId"] for o in options if o["ReplaceUnitId"] and o["ReplaceUnitId"] != uid})
        selected.update(t for ts in choices.values() for t in ts)
        groups.append({"default": next((o["Id"] for o in options if o["IsDefault"]), None), "choices": choices})
    fixed = sorted(t for t in defaults[uid] if t not in selected)
    mounts = {}
    for tid in sorted(set(fixed) | selected):
        flags, nuke, labels = 0, 0, defaultdict(int)
        for wid in set(weapons[tid]):
            gun = False
            for aid, qty in rounds[uid, wid]:
                a = ammo[aid]
                n = a["Name"]
                if "Nuke" in n:
                    nuke += qty
                elif n.startswith("Missile ARM "):
                    flags |= 1
                    labels[1, a["HUDName"] or n] += qty
                elif aid in (312, 921, 533):
                    flags |= 4 if aid == 533 else 2
                    labels[4 if aid == 533 else 2, a["HUDName"] or n] += qty
                elif n.startswith(("Bomb ", "Rocket ", "Missile AGM ", "Missile AT ", "Missile Cruise ")):
                    flags |= 8
                    labels[8, store_label(a, weapon_rows[wid])] += qty
                elif n.startswith("Missile A2A ") or (p["CategoryType"] == 5 and n.startswith("Missile AA ")):
                    flags |= 16
                    labels[16, a["HUDName"] or n] += qty
                elif n.startswith(("Round ", "Shell ", "Bullet ")):
                    gun = True
            if gun:
                w = weapon_rows[wid]
                labels[32, (w["HUDName"] or w["Name"]).strip()] += 1
        if labels or flags or nuke:
            mounts[tid] = [flags, nuke, [[f, name, amount] for (f, name), amount in sorted(labels.items())]]
    result[uid] = {"name": p["HUDName"] or p["Name"], "image": p["ThumbnailFileName"], "fixed": fixed, "slots": groups, "mounts": mounts}
    if p["CategoryType"] == 5:
        result[uid]["helicopter"] = {"osprey": uid in (80, 259), "attack": p["Role"] == 73, "seats": p["InfantrySlots"]}
        if replacements:
            result[uid]["replaces"] = replacements
dest.write_text(json.dumps(result, ensure_ascii=False, separators=(",", ":")) + "\n", encoding="utf8")
