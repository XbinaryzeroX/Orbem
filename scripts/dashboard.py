"""Start the local dashboard:  python scripts/dashboard.py   ->  http://127.0.0.1:8765"""

import argparse

import uvicorn

import aicoder  # noqa: F401

if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    ap.add_argument("--port", type=int, default=8765)
    a = ap.parse_args()
    # 127.0.0.1 only: the dashboard can start GPU jobs, so it must not be reachable from the network.
    uvicorn.run("aicoder.dashboard.app:app", host="127.0.0.1", port=a.port, log_level="warning")
