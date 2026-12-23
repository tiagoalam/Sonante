#!/usr/bin/env python3
"""Development only: runs the original AutoEq to check src-tauri/src/headphones/calc.rs.

Needs numpy, scipy, matplotlib and tabulate in a virtual environment outside the
repository, the AutoEq sources at the pinned commit, and curves downloaded for the
check. Curves and results stay outside the repository.

usage: autoeq_reference.py AUTOEQ_DIR WORK_DIR
WORK_DIR has targets.json, picked.json (list of measurement paths) and 0.csv, 1.csv...
Then: SONANTE_AUTOEQ_REFERENCE=WORK_DIR cargo test --lib development_comparison -- --ignored --nocapture
"""
import copy
import json
import pathlib
import sys

sys.path.insert(0, sys.argv[1])
from autoeq.constants import PEQ_CONFIGS  # noqa: E402
from autoeq.csv import parse_csv  # noqa: E402
from autoeq.frequency_response import FrequencyResponse  # noqa: E402

work = pathlib.Path(sys.argv[2])
targets = json.loads((work / "targets.json").read_text())
rows = []
for i, path in enumerate(json.loads((work / "picked.json").read_text())):
    parts = path.split("/")
    source, form, rig = parts[0].lower(), parts[2], parts[3] if len(parts) == 5 else None
    target = next(t for t in targets if any(
        c["source"].lower() == source and c["form"] == form and c.get("rig", rig) == rig for c in t["recommended"]))
    data, boost = parse_csv((work / f"{i}.csv").read_text()), target["bassBoost"]
    for bass, treble, tilt in ((0, 0, 0), (4, -2, -0.3)):
        curve = FrequencyResponse(name="measurement", frequency=data["frequency"], raw=data["raw"])
        curve.process(
            target=FrequencyResponse(name="target", frequency=target["fr"]["frequency"], raw=target["fr"]["raw"]),
            min_mean_error=True, bass_boost_gain=boost["gain"] + bass, bass_boost_fc=boost["fc"],
            bass_boost_q=boost["q"], treble_boost_gain=treble, tilt=tilt, fs=48000)
        curve.optimize_parametric_eq(copy.deepcopy(PEQ_CONFIGS["8_PEAKING_WITH_SHELVES"]), 48000, max_time=5)
        rows.append({"i": i, "path": path, "target": target["label"], "taste": [bass, treble, tilt],
                     "equalization": list(map(float, curve.equalization)), "peq": list(map(float, curve.parametric_eq))})
(work / "ref.json").write_text(json.dumps({"rows": rows}))
print(len(rows))
