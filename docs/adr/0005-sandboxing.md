# ADR-0005: Executing model-generated code

**Status:** accepted for Stages 1–3. **Must be upgraded before Stage 4 (RL).** 2026-12-06

## Now (`src/aicoder/sandbox.py`)
- Child Python process, isolated mode (`-I`), empty temp working directory, minimal environment.
- **Windows Job Object:** job memory cap and a max active-process count, kill-on-close. The process is created
  **suspended**, put in the job, then resumed, so nothing runs outside the limits.
- Wall-clock timeout. On Linux: `RLIMIT_AS`, `RLIMIT_NPROC`, `RLIMIT_CPU` and a new session.
- Tests (`tests/test_sandbox_and_eval.py`) verify timeout, the memory cap, the process-spawn block and cwd isolation.

## Limits (honest)
This is **resource limiting, not a security boundary.** The code can still read files the user can read and open
network connections. That's acceptable for HumanEval/MBPP-style tasks during evaluation. It is **not** acceptable
for RL, where the policy is optimized against the reward and will exploit any loophole.

## Stage 4 requirement
Run executions in rootless Docker or gVisor containers on Linux: no network, read-only root filesystem, tmpfs
work dir, cgroup CPU/memory/pids limits, seccomp. Interface stays `run_python(code, ...) -> ExecResult`, so callers
don't change.
