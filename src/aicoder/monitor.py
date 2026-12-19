"""System monitoring: GPU (NVML), CPU and RAM sampling plus a thermal guard.

Used by the trainer callback, the evaluator and the dashboard. Every sample is a
flat dict so it can be appended to a JSONL file and charted directly.
"""

from __future__ import annotations

import json
import threading
import time
from pathlib import Path

import psutil

try:
    import pynvml  # provided by nvidia-ml-py

    pynvml.nvmlInit()
    _NVML = True
except Exception:  # no NVIDIA driver, or package missing
    _NVML = False


def sample(gpu_index: int = 0) -> dict:
    vm = psutil.virtual_memory()
    s = {
        "ts": time.time(),
        "cpu_percent": psutil.cpu_percent(interval=None),
        "ram_used_gb": round((vm.total - vm.available) / 2**30, 2),
        "ram_total_gb": round(vm.total / 2**30, 2),
    }
    if _NVML:
        h = pynvml.nvmlDeviceGetHandleByIndex(gpu_index)
        mem = pynvml.nvmlDeviceGetMemoryInfo(h)
        util = pynvml.nvmlDeviceGetUtilizationRates(h)
        s.update(
            gpu_util=util.gpu,
            gpu_temp_c=pynvml.nvmlDeviceGetTemperature(h, pynvml.NVML_TEMPERATURE_GPU),
            gpu_power_w=round(pynvml.nvmlDeviceGetPowerUsage(h) / 1000, 1),
            vram_used_gb=round(mem.used / 2**30, 2),
            vram_total_gb=round(mem.total / 2**30, 2),
        )
    return s


class ThermalGuard:
    """Pause work while the GPU is above ``max_temp_c`` until it cools to ``resume_temp_c``.

    An RTX 3060 throttles itself near 83 C; we back off earlier to keep the
    machine stable during multi-hour runs.
    """

    def __init__(self, max_temp_c: int = 83, resume_temp_c: int = 75, poll_s: float = 5.0):
        self.max_temp_c, self.resume_temp_c, self.poll_s = max_temp_c, resume_temp_c, poll_s
        self.cooldowns = 0

    def check(self, log=print) -> None:
        if not _NVML:
            return
        t = sample().get("gpu_temp_c", 0)
        if t < self.max_temp_c:
            return
        self.cooldowns += 1
        log(f"[thermal] GPU at {t} C >= {self.max_temp_c} C; pausing until <= {self.resume_temp_c} C")
        while sample().get("gpu_temp_c", 0) > self.resume_temp_c:
            time.sleep(self.poll_s)
        log("[thermal] resumed")


class BackgroundSampler:
    """Append a system sample to ``path`` every ``interval_s`` seconds in a daemon thread."""

    def __init__(self, path: Path, interval_s: float = 5.0):
        self.path, self.interval_s = Path(path), interval_s
        self._stop = threading.Event()
        self._thread = threading.Thread(target=self._run, daemon=True)
        self.peak: dict[str, float] = {}

    def _run(self) -> None:
        self.path.parent.mkdir(parents=True, exist_ok=True)
        psutil.cpu_percent(interval=None)  # prime the counter
        with open(self.path, "a", encoding="utf-8") as f:
            while not self._stop.is_set():
                s = sample()
                for k in ("vram_used_gb", "gpu_temp_c", "ram_used_gb", "gpu_power_w"):
                    if k in s:
                        self.peak[k] = max(self.peak.get(k, 0), s[k])
                f.write(json.dumps(s) + "\n")
                f.flush()
                self._stop.wait(self.interval_s)

    def __enter__(self):
        self._thread.start()
        return self

    def __exit__(self, *exc):
        self._stop.set()
        self._thread.join(timeout=self.interval_s + 1)
