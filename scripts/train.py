"""Run (or resume) a QLoRA SFT experiment.

    python scripts/train.py configs/train/smoke.yaml
    python scripts/train.py configs/train/pilot.yaml --run-name pilot-001       # same name again => resume from last checkpoint
    python scripts/train.py configs/train/smoke.yaml --set train_args.max_steps=10 --set lora.r=8
"""

import argparse

import yaml

import aicoder  # noqa: F401
from aicoder.config import load_config
from aicoder.train.sft import train


def parse_overrides(items: list[str]) -> dict:
    out: dict = {}
    for item in items:
        key, _, raw = item.partition("=")
        node = out
        *parents, leaf = key.split(".")
        for p in parents:
            node = node.setdefault(p, {})
        val = yaml.safe_load(raw)  # "10" -> 10, "true" -> True
        if isinstance(val, str):
            try:
                val = float(val)  # YAML 1.1 reads "2e-4" as a string
            except ValueError:
                pass
        node[leaf] = val
    return out


if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    ap.add_argument("config")
    ap.add_argument("--run-name", default=None)
    ap.add_argument("--no-resume", action="store_true")
    ap.add_argument("--set", action="append", default=[], metavar="KEY=VALUE", help="override a config value (dotted key)")
    a = ap.parse_args()
    train(load_config(a.config, overrides=parse_overrides(a.set)), run_name=a.run_name, resume=not a.no_resume)
