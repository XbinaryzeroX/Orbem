"""Build a processed SFT dataset from a data config.

    python scripts/prepare_data.py configs/data/pilot.yaml
"""

import argparse

import aicoder  # noqa: F401  (sets HF cache location)
from aicoder.config import load_config
from aicoder.data.pipeline import run

if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    ap.add_argument("config")
    a = ap.parse_args()
    run(load_config(a.config))
