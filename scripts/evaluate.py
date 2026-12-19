"""Evaluate the base model or a trained adapter on HumanEval+ / MBPP+.

    python scripts/evaluate.py configs/eval/baseline.yaml                      # base model
    python scripts/evaluate.py configs/eval/baseline.yaml --adapter experiments/runs/<run>/adapter
    python scripts/evaluate.py configs/eval/baseline.yaml --limit 20           # quick check (not a benchmark score)
"""

import argparse

import aicoder  # noqa: F401
from aicoder.config import load_config
from aicoder.eval.runner import run_eval

if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    ap.add_argument("config")
    ap.add_argument("--adapter", default=None)
    ap.add_argument("--limit", type=int, default=None, help="first N tasks per benchmark (partial run, labelled as such)")
    ap.add_argument("--benchmarks", nargs="*", default=None)
    a = ap.parse_args()
    cfg = load_config(a.config)
    if a.benchmarks:
        cfg["benchmarks"] = a.benchmarks
    run_eval(cfg, adapter=a.adapter, limit=a.limit)
