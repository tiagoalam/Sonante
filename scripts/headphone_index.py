#!/usr/bin/env python3
"""Builds src-tauri/src/headphones/index.txt: names and paths only, never a curve.

usage: headphone_index.py TREE_PATHS.json CREATE_WEBAPP_DATA.py INDEX.md > index.txt
TREE_PATHS.json: [[path, size], ...] under measurements/ at the pinned commit.
CREATE_WEBAPP_DATA.py: dbtools/create_webapp_data.py. It is read, never run. The published
webapp/data/targets.json comes from it but is older: it lacks the Rtings rigs.
INDEX.md: results/INDEX.md (source order).
"""
import ast
import collections
import json
import re
import sys

COMMIT = "7ae0f56d53074872b028649617a22bbb4232feb7"


def source_order(index_text):
    """Order in which AutoEq lists the sources of one headphone, by majority."""
    names = collections.defaultdict(list)
    for name, source in re.findall(r"^- \[(.+?)\]\(.+\) by (.+?)(?: on .+)?$", index_text, re.M):
        names[name].append(source.lower())
    before = collections.Counter()
    for sources in names.values():
        for i, a in enumerate(sources):
            for b in sources[i + 1:]:
                before[a, b] += a != b
    left = sorted({s for v in names.values() for s in v} - {"crinacle"})
    ahead = {(a, b) for a in left for b in left if before[a, b] > before[b, a]}
    score = {s: sum((s, o) in ahead for o in left) - sum((o, s) in ahead for o in left) for s in left}
    order = []
    while left:
        order.append(min(left, key=lambda s: (sum((o, s) in ahead for o in left), -score[s], s)))
        left.remove(order[-1])
    return order


def generator_targets(source):
    """The table of write_targets(): label, compatible and recommended, without the curves."""
    write = next(n for n in ast.parse(source).body if isinstance(n, ast.FunctionDef) and n.name == "write_targets")
    table = next(n for n in write.body if isinstance(n, ast.Assign) and n.targets[0].id == "targets").value
    targets = []
    for row in table.elts:
        fields = {k.value: v for k, v in zip(row.keys, row.values)}
        target = {k: ast.literal_eval(fields[k]) if k in fields else [] for k in ("compatible", "recommended")}
        file = fields["file"].args[0].value
        target["label"] = ast.literal_eval(fields["label"]) if "label" in fields else file.replace(".csv", "")
        targets.append(target)
    return targets


def targets_for(targets, source, form, rig):
    """Compatible targets, recommended first. A rig that AutoEq's table does not name is
    accepted only when the target was made for it: HMS targets need the HMS rig."""
    def fits(entry, label):
        if entry["source"].lower() != source.lower() or entry["form"] != form:
            return False
        if "rig" in entry:
            return entry["rig"] == rig
        return not label.startswith("HMS II.3") or rig in (None, "HMS II.3")
    chosen = []
    for kind in ("recommended", "compatible"):
        for target in targets:
            label = target["label"]
            if label not in chosen and any(fits(e, label) for e in target[kind]):
                chosen.append(label)
    return chosen


def main():
    paths = [p for p, _ in json.load(open(sys.argv[1], encoding="utf-8"))]
    targets = generator_targets(open(sys.argv[2], encoding="utf-8").read())
    order = source_order(open(sys.argv[3], encoding="utf-8").read())
    groups, left_out = collections.defaultdict(list), collections.Counter()
    for path in paths:
        parts = path.split("/")
        if len(parts) not in (4, 5) or parts[1] != "data" or not path.endswith(".csv"):
            continue
        source, form, rig = parts[0], parts[2], parts[3] if len(parts) == 5 else None
        name = parts[-1][:-4]
        labels = targets_for(targets, source, form, rig)
        if not labels or any(c in name for c in "|\n\r"):
            left_out[source, form, rig] += 1
            continue
        groups[source, form, rig or "", tuple(labels)].append(name)
    print(f"#{COMMIT}")
    for key in sorted(groups, key=lambda k: (order.index(k[0].lower()), k[0], k[1], k[2])):
        source, form, rig, labels = key
        print(">" + "|".join([source, form, rig, *labels]))
        print("\n".join(sorted(groups[key])))
    print(sum(map(len, groups.values())), "listed; left out:", dict(left_out), order, file=sys.stderr)


if __name__ == "__main__":
    main()
