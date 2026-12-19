"""Local training dashboard (http://127.0.0.1:8765).

Reads the files trainers/evaluators already write (status.json, metrics.jsonl,
system.jsonl, evals/index.jsonl), so it never touches a running process directly.
Control actions are limited to: start a run from a config in configs/train/,
resume a run, and pause / resume / stop / checkpoint via the run's control file.
"""

from __future__ import annotations

import json
import subprocess
import sys
import time
from pathlib import Path

import psutil
from fastapi import FastAPI, HTTPException
from fastapi.responses import FileResponse
from pydantic import BaseModel

from aicoder import PROJECT_ROOT
from aicoder.monitor import sample
from aicoder.train.callbacks import COMMANDS, send_command

RUNS = PROJECT_ROOT / "experiments" / "runs"
EVALS = PROJECT_ROOT / "experiments" / "evals"
TRAIN_CONFIGS = PROJECT_ROOT / "configs" / "train"
STATIC = Path(__file__).parent / "static"

app = FastAPI(title="aicoder dashboard")


def _read_jsonl(p: Path, tail: int | None = None) -> list[dict]:
    if not p.exists():
        return []
    lines = p.read_text(encoding="utf-8").splitlines()
    if tail:
        lines = lines[-tail:]
    out = []
    for ln in lines:
        try:
            out.append(json.loads(ln))
        except json.JSONDecodeError:
            pass
    return out


def _status(run_dir: Path) -> dict:
    p = run_dir / "status.json"
    s = json.loads(p.read_text(encoding="utf-8")) if p.exists() else {}
    # a run whose process died without writing a final state is reported as "dead"
    if s.get("state") in ("starting", "running", "paused", "stopping") and not psutil.pid_exists(s.get("pid", -1)):
        s["state"] = "dead"
    s["name"] = run_dir.name
    ck = run_dir / "checkpoints"
    s["checkpoints"] = sorted((c.name for c in ck.glob("checkpoint-*")), key=lambda n: int(n.split("-")[-1])) if ck.exists() else []
    s["has_adapter"] = (run_dir / "adapter").exists()
    return s


def _active_run() -> dict | None:
    if not RUNS.exists():
        return None
    for d in RUNS.iterdir():
        s = _status(d)
        if s.get("state") in ("starting", "running", "paused", "stopping"):
            return s
    return None


@app.get("/")
def index():
    return FileResponse(STATIC / "index.html")


@app.get("/api/system")
def system():
    return sample()


@app.get("/api/runs")
def runs():
    if not RUNS.exists():
        return []
    return sorted((_status(d) for d in RUNS.iterdir() if d.is_dir()), key=lambda s: s["name"], reverse=True)


@app.get("/api/runs/{name}/metrics")
def run_metrics(name: str):
    d = _run_dir(name)
    return {"metrics": _read_jsonl(d / "metrics.jsonl"), "system": _read_jsonl(d / "system.jsonl", tail=720)}


@app.get("/api/evals")
def evals():
    return _read_jsonl(EVALS / "index.jsonl")


@app.get("/api/configs")
def configs():
    return sorted(p.name for p in TRAIN_CONFIGS.glob("*.yaml") if p.name != "qlora_base.yaml")


class StartReq(BaseModel):
    config: str
    run_name: str | None = None


@app.post("/api/runs/start")
def start(req: StartReq):
    if req.config not in configs():
        raise HTTPException(400, "unknown config")
    active = _active_run()
    if active:
        raise HTTPException(409, f"run {active['name']} is {active['state']}; one GPU job at a time")
    if req.run_name and not req.run_name.replace("-", "").replace("_", "").isalnum():
        raise HTTPException(400, "run_name may contain letters, digits, - and _ only")
    cmd = [sys.executable, str(PROJECT_ROOT / "scripts" / "train.py"), str(TRAIN_CONFIGS / req.config)]
    if req.run_name:
        cmd += ["--run-name", req.run_name]
    log = PROJECT_ROOT / "experiments" / "launcher.log"
    log.parent.mkdir(parents=True, exist_ok=True)
    with open(log, "a", encoding="utf-8") as f:
        f.write(f"\n=== {time.ctime()} {' '.join(cmd)}\n")
        proc = subprocess.Popen(cmd, cwd=PROJECT_ROOT, stdout=f, stderr=subprocess.STDOUT,
                                creationflags=getattr(subprocess, "CREATE_NEW_PROCESS_GROUP", 0))
    return {"pid": proc.pid, "cmd": cmd}


@app.post("/api/runs/{name}/{command}")
def control(name: str, command: str):
    d = _run_dir(name)
    if command == "restart":  # resume a stopped/dead run from its last checkpoint
        cfg_name = json.loads((d / "status.json").read_text(encoding="utf-8")).get("config_name")
        cfg = next((c for c in configs() if c.removesuffix(".yaml") == cfg_name), None)
        if not cfg:
            raise HTTPException(400, "cannot find the run's config in configs/train")
        return start(StartReq(config=cfg, run_name=name))
    if command not in COMMANDS:
        raise HTTPException(400, f"command must be one of {sorted(COMMANDS | {'restart'})}")
    s = _status(d)
    if s.get("state") not in ("running", "paused"):
        raise HTTPException(409, f"run is {s.get('state')}")
    send_command(d, command)
    return {"ok": True}


def _run_dir(name: str) -> Path:
    d = (RUNS / name).resolve()
    if d.parent != RUNS.resolve() or not d.is_dir():
        raise HTTPException(404, "no such run")
    return d
