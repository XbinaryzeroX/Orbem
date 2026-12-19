"""Compare every evaluated checkpoint against the base model.

    python scripts/compare_evals.py                 # table of all full (non-partial) eval runs
    python scripts/compare_evals.py --gate 1.0      # also apply the Stage-2 gate (no regression > 1 point)

Only full runs (no --limit) are compared: partial runs are smoke checks, not scores.
A delta is reported as "within noise" when the change is smaller than one task's worth of pass@1.
"""

import argparse
import json

from aicoder import PROJECT_ROOT

INDEX = PROJECT_ROOT / "experiments" / "evals" / "index.jsonl"


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--gate", type=float, default=None, help="max allowed regression in points")
    a = ap.parse_args()
    rows = [json.loads(l) for l in INDEX.read_text(encoding="utf-8").splitlines() if l.strip()] if INDEX.exists() else []
    rows = [r for r in rows if not r.get("limit")]
    if not rows:
        print("no full eval runs yet")
        return
    base = next((r for r in rows if not r.get("adapter")), None)
    benches = sorted({b for r in rows for b in r["benchmarks"]})
    print(f"{'run':24} {'model':48} " + " ".join(f"{b:>18}" for b in benches) + "   tok/s  VRAM")
    failed = False
    for r in rows:
        cells = []
        for b in benches:
            cur = r["benchmarks"].get(b)
            if not cur:
                cells.append(f"{'-':>18}")
                continue
            s = f"{cur['pass@1'] * 100:5.1f}%"
            if base and r is not base and b in base["benchmarks"]:
                bb = base["benchmarks"][b]
                d = (cur["pass@1"] - bb["pass@1"]) * 100
                one_task = 100 / cur["n_tasks"]
                s += f" ({d:+.1f}{'~' if abs(d) < one_task else ''})"
                if a.gate is not None and d < -a.gate:
                    failed = True
            cells.append(f"{s:>18}")
        print(f"{r['run'][:24]:24} {r['model'][:48]:48} " + " ".join(cells)
              + f"   {r['latency']['decode_tokens_per_s']:5.1f}  {r['peak'].get('torch_max_reserved_gb', 0):4.1f}")
    print("\n(+x.x) = points vs base model; '~' = smaller than one task (noise)")
    if a.gate is not None:
        print("GATE:", "FAIL (regression beyond threshold)" if failed else "pass")


if __name__ == "__main__":
    main()
