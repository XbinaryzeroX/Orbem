"""Run untrusted, model-generated code in a resource-limited child process.

Limits applied:
  * wall-clock timeout (always)
  * memory cap and a max-process count (Windows: Job Object; Linux: rlimits)
  * isolated interpreter (-I: no user site-packages, no PYTHON* env vars, script dir not on path)
  * empty temporary working directory and a minimal environment

IMPORTANT: this is resource limiting, NOT a security boundary. It does not block
network or filesystem access. It is adequate for benchmark problems whose code we
also read in logs; for RL at scale (Stage 4) run it inside a container/VM instead
(see docs/adr/0005-sandboxing.md).
"""

from __future__ import annotations

import os
import subprocess
import sys
import tempfile
import time
from dataclasses import dataclass
from pathlib import Path

IS_WINDOWS = os.name == "nt"


@dataclass
class ExecResult:
    status: str  # "pass" | "fail" | "timeout" | "error"
    returncode: int | None
    stdout: str
    stderr: str
    seconds: float

    @property
    def passed(self) -> bool:
        return self.status == "pass"


if IS_WINDOWS:
    import ctypes
    from ctypes import wintypes

    class _BASIC(ctypes.Structure):
        _fields_ = [
            ("PerProcessUserTimeLimit", ctypes.c_int64),
            ("PerJobUserTimeLimit", ctypes.c_int64),
            ("LimitFlags", wintypes.DWORD),
            ("MinimumWorkingSetSize", ctypes.c_size_t),
            ("MaximumWorkingSetSize", ctypes.c_size_t),
            ("ActiveProcessLimit", wintypes.DWORD),
            ("Affinity", ctypes.c_size_t),
            ("PriorityClass", wintypes.DWORD),
            ("SchedulingClass", wintypes.DWORD),
        ]

    class _IO(ctypes.Structure):
        _fields_ = [(n, ctypes.c_uint64) for n in (
            "ReadOperationCount", "WriteOperationCount", "OtherOperationCount",
            "ReadTransferCount", "WriteTransferCount", "OtherTransferCount")]

    class _EXTENDED(ctypes.Structure):
        _fields_ = [
            ("BasicLimitInformation", _BASIC),
            ("IoInfo", _IO),
            ("ProcessMemoryLimit", ctypes.c_size_t),
            ("JobMemoryLimit", ctypes.c_size_t),
            ("PeakProcessMemoryUsed", ctypes.c_size_t),
            ("PeakJobMemoryUsed", ctypes.c_size_t),
        ]

    _k32 = ctypes.WinDLL("kernel32", use_last_error=True)
    _k32.CreateJobObjectW.restype = wintypes.HANDLE
    _k32.CreateJobObjectW.argtypes = [ctypes.c_void_p, wintypes.LPCWSTR]
    _k32.SetInformationJobObject.argtypes = [wintypes.HANDLE, ctypes.c_int, ctypes.c_void_p, wintypes.DWORD]
    _k32.AssignProcessToJobObject.argtypes = [wintypes.HANDLE, wintypes.HANDLE]
    _k32.CloseHandle.argtypes = [wintypes.HANDLE]
    _ntdll = ctypes.WinDLL("ntdll")
    _ntdll.NtResumeProcess.argtypes = [wintypes.HANDLE]
    _CREATE_SUSPENDED = 0x4

    _LIMIT_ACTIVE_PROCESS = 0x8
    _LIMIT_JOB_MEMORY = 0x200
    _LIMIT_DIE_ON_UNHANDLED_EXCEPTION = 0x400
    _LIMIT_KILL_ON_JOB_CLOSE = 0x2000
    _JobObjectExtendedLimitInformation = 9

    def _make_job(mem_bytes: int, max_procs: int):
        job = _k32.CreateJobObjectW(None, None)
        if not job:
            raise ctypes.WinError(ctypes.get_last_error())
        info = _EXTENDED()
        info.BasicLimitInformation.LimitFlags = (
            _LIMIT_ACTIVE_PROCESS | _LIMIT_JOB_MEMORY | _LIMIT_KILL_ON_JOB_CLOSE | _LIMIT_DIE_ON_UNHANDLED_EXCEPTION
        )
        info.BasicLimitInformation.ActiveProcessLimit = max_procs
        info.JobMemoryLimit = mem_bytes
        if not _k32.SetInformationJobObject(job, _JobObjectExtendedLimitInformation, ctypes.byref(info), ctypes.sizeof(info)):
            err = ctypes.get_last_error()
            _k32.CloseHandle(job)
            raise ctypes.WinError(err)
        return job


def _minimal_env() -> dict:
    keep = ("SYSTEMROOT", "SYSTEMDRIVE", "WINDIR", "TEMP", "TMP", "PATH", "COMSPEC", "PATHEXT", "LANG")
    env = {k: os.environ[k] for k in keep if k in os.environ}
    env["PYTHONIOENCODING"] = "utf-8"
    env["PYTHONDONTWRITEBYTECODE"] = "1"
    return env


def run_python(
    code: str,
    timeout_s: float = 10.0,
    mem_mb: int = 1024,
    max_procs: int = 1,
    stdin: str | None = None,
    python: str | None = None,
) -> ExecResult:
    """Execute ``code`` as a standalone script. Exit code 0 => "pass"."""
    python = python or sys.executable
    with tempfile.TemporaryDirectory(prefix="aicoder_sbx_") as tmp:
        script = Path(tmp) / "prog.py"
        script.write_text(code, encoding="utf-8", errors="replace")  # lone surrogates in data must not crash
        kwargs: dict = dict(
            cwd=tmp, env=_minimal_env(), stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE
        )
        job = None
        if IS_WINDOWS:
            # Start suspended so the Job Object is attached before any code (or child) runs.
            kwargs["creationflags"] = subprocess.CREATE_NO_WINDOW | _CREATE_SUSPENDED
        else:
            def _limits():  # pragma: no cover - exercised on Linux servers
                import resource

                resource.setrlimit(resource.RLIMIT_AS, (mem_mb * 2**20, mem_mb * 2**20))
                resource.setrlimit(resource.RLIMIT_NPROC, (max_procs + 64, max_procs + 64))
                resource.setrlimit(resource.RLIMIT_CPU, (int(timeout_s) + 1, int(timeout_s) + 1))
                os.setsid()

            kwargs["preexec_fn"] = _limits
        t0 = time.perf_counter()
        proc = subprocess.Popen([python, "-I", str(script)], **kwargs)
        try:
            if IS_WINDOWS:
                # A venv python.exe is a redirector that spawns the real interpreter as a child,
                # so it needs one extra slot. Model code itself still gets exactly `max_procs`.
                launcher = int(Path(python).resolve() != Path(getattr(sys, "_base_executable", python)).resolve())
                job = _make_job(mem_mb * 2**20, max_procs + launcher)
                if not _k32.AssignProcessToJobObject(job, int(proc._handle)):
                    raise ctypes.WinError(ctypes.get_last_error())
                _ntdll.NtResumeProcess(int(proc._handle))
            try:
                out, err = proc.communicate(input=(stdin or "").encode(), timeout=timeout_s)
                status = "pass" if proc.returncode == 0 else "fail"
            except subprocess.TimeoutExpired:
                proc.kill()
                out, err = proc.communicate()
                status = "timeout"
        except Exception as e:  # sandbox setup failure
            proc.kill()
            out, err = proc.communicate()
            return ExecResult("error", proc.returncode, "", f"sandbox error: {e!r}", time.perf_counter() - t0)
        finally:
            if job is not None:
                _k32.CloseHandle(job)  # KILL_ON_JOB_CLOSE reaps any stragglers
        return ExecResult(
            status,
            proc.returncode,
            out.decode("utf-8", "replace")[-4000:],
            err.decode("utf-8", "replace")[-4000:],
            time.perf_counter() - t0,
        )
