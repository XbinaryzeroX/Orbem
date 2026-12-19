# ADR-0001: Develop natively on Windows 11 now; Linux for the cluster

**Status:** accepted, 2026-12-06

## Context
The dev machine runs Windows 11 Home without WSL. Its RTX 3060 runs driver 621.14 (CUDA 13.5 UMD).
Python 3.12.10 is installed. Long-path support is disabled (needs admin to change).

## Decision
- Train and evaluate **natively on Windows** inside a project-local venv (`.venv`).
- Get CUDA from the PyTorch wheel (`torch 2.10.0+cu130`). **No system CUDA toolkit is installed** and none is needed.
- Keep all caches inside the project (`.cache/`). The `datasets` cache uses the short path `.cache/ds` to stay under
  Windows MAX_PATH (260) without changing system settings.
- The **future cluster nodes run Ubuntu LTS**. NCCL (fast multi-GPU communication) and DeepSpeed's full
  feature set are Linux-only. PyTorch on Windows offers only the `gloo` backend.

## Consequences
- No Flash-Attention-2 package (no official Windows wheels). We use PyTorch SDPA instead, which picks FlashAttention
  or memory-efficient kernels on Ampere automatically.
- RL stage (Stage 4) code execution and repository-level SWE tasks need Docker. They'll run on the Linux nodes,
  or on this PC after the owner decides to install WSL2 + Docker (an admin-level change; not done).
- Optional, needs admin: `LongPathsEnabled=1` and Windows Developer Mode (lets the HF cache use symlinks and saves
  disk space). Not required.
