"""Trainer callbacks: metrics/ETA logging, dashboard control (pause/resume/stop), thermal guard."""

from __future__ import annotations

import json
import time
from pathlib import Path

from transformers import TrainerCallback

from aicoder.monitor import ThermalGuard, sample

COMMANDS = {"pause", "resume", "stop", "checkpoint"}


def write_status(run_dir: Path, **fields) -> None:
    p = run_dir / "status.json"
    cur = json.loads(p.read_text(encoding="utf-8")) if p.exists() else {}
    cur.update(fields, updated=time.time())
    tmp = p.with_suffix(".tmp")
    tmp.write_text(json.dumps(cur, indent=2), encoding="utf-8")
    tmp.replace(p)


def send_command(run_dir: Path, command: str) -> None:
    if command not in COMMANDS:
        raise ValueError(f"unknown command {command!r}")
    (run_dir / "control.json").write_text(json.dumps({"command": command, "ts": time.time()}), encoding="utf-8")


def _read_command(run_dir: Path) -> str | None:
    p = run_dir / "control.json"
    if not p.exists():
        return None
    try:
        cmd = json.loads(p.read_text(encoding="utf-8")).get("command")
    except (json.JSONDecodeError, OSError):
        return None
    p.unlink(missing_ok=True)
    return cmd


class MetricsCallback(TrainerCallback):
    """Appends every log event (+ system sample, throughput, ETA) to metrics.jsonl."""

    def __init__(self, run_dir: Path):
        self.run_dir = run_dir
        self.t_start = None
        self.tokens_at_start = 0
        self.step_at_start = 0

    def on_train_begin(self, args, state, control, **kw):
        self.t_start = time.time()
        self.tokens_at_start = state.num_input_tokens_seen or 0
        self.step_at_start = state.global_step
        write_status(self.run_dir, state="running", max_steps=state.max_steps, step=state.global_step)

    def on_log(self, args, state, control, logs=None, **kw):
        if not logs:
            return
        elapsed = time.time() - (self.t_start or time.time())
        steps_done = state.global_step - self.step_at_start
        tokens = (state.num_input_tokens_seen or 0) - self.tokens_at_start
        rec = {
            "step": state.global_step,
            "max_steps": state.max_steps,
            "epoch": round(state.epoch or 0, 4),
            **{k: v for k, v in logs.items() if isinstance(v, (int, float))},
            "elapsed_s": round(elapsed, 1),
            "tokens_seen": state.num_input_tokens_seen,
            "tokens_per_s": round(tokens / elapsed, 1) if elapsed > 0 else None,
            "s_per_step": round(elapsed / steps_done, 2) if steps_done else None,
            "eta_s": round((state.max_steps - state.global_step) * elapsed / steps_done) if steps_done else None,
            **sample(),
        }
        with open(self.run_dir / "metrics.jsonl", "a", encoding="utf-8") as f:
            f.write(json.dumps(rec) + "\n")
        write_status(self.run_dir, step=state.global_step, eta_s=rec["eta_s"], last_loss=logs.get("loss"))

    def on_save(self, args, state, control, **kw):
        write_status(self.run_dir, last_checkpoint_step=state.global_step)


class ControlCallback(TrainerCallback):
    """Lets the dashboard pause / resume / stop / force-checkpoint a running job.

    Pause keeps the process and VRAM allocated (instant resume). Stop saves a checkpoint
    first, so `train` can resume from it later.
    """

    def __init__(self, run_dir: Path, poll_s: float = 2.0):
        self.run_dir, self.poll_s = run_dir, poll_s

    def on_step_end(self, args, state, control, **kw):
        cmd = _read_command(self.run_dir)
        if cmd == "checkpoint":
            control.should_save = True
        elif cmd == "stop":
            control.should_save = True
            control.should_training_stop = True
            write_status(self.run_dir, state="stopping")
        elif cmd == "pause":
            write_status(self.run_dir, state="paused", step=state.global_step)
            while True:
                time.sleep(self.poll_s)
                nxt = _read_command(self.run_dir)
                if nxt == "resume":
                    write_status(self.run_dir, state="running")
                    break
                if nxt == "stop":
                    control.should_save = True
                    control.should_training_stop = True
                    write_status(self.run_dir, state="stopping")
                    break
        return control


class ThermalCallback(TrainerCallback):
    def __init__(self, guard: ThermalGuard, run_dir: Path, every_n_steps: int = 1):
        self.guard, self.run_dir, self.every = guard, run_dir, every_n_steps

    def on_step_end(self, args, state, control, **kw):
        if state.global_step % self.every == 0:
            before = self.guard.cooldowns
            self.guard.check()
            if self.guard.cooldowns != before:
                write_status(self.run_dir, thermal_cooldowns=self.guard.cooldowns)
