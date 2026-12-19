# ADR-0006: Scaling path to multiple GPUs and machines

**Status:** accepted (design), 2026-12-06. Nothing distributed is configured yet, on purpose.

## Design rules that keep scaling cheap
- **One training entry point** (`scripts/train.py` → `aicoder.train.sft.train`) runs unchanged under
  `accelerate launch`. Only the Accelerate config file changes.
- **Config-driven experiments** (YAML with inheritance) plus a frozen `config.resolved.yaml` and
  `environment.json` per run.
- **Paths are project-relative.** `experiments/` and `.cache/` can be pointed at shared storage (NFS/SMB) through
  env vars (`HF_HOME`, `HF_DATASETS_CACHE`) without code changes.
- **Dataset outputs are plain JSONL shards** that any node can read. Deterministic hash splits give the same split
  on every machine.

## Planned topology (4–5× Ryzen + RTX 3060 12 GB, 32 GB RAM each)
| Phase | Setup | Method | Notes |
|---|---|---|---|
| A | 1 GPU (now) | QLoRA | This repo. |
| B | N nodes, Ubuntu, 1 GPU each | **DDP over QLoRA** (Accelerate, NCCL over Ethernet) | Each GPU holds the full 4-bit model and only LoRA gradients are all-reduced (~40–80 MB/step), so 1 GbE works and 10 GbE is better. Near-linear data-parallel speedup. |
| C | Same | FSDP/ZeRO-3 + QLoRA | Only if we move to a larger base model. Shards the base model across nodes, which is network-heavy. Needs 10/25 GbE. |
| D | Same | Rollout workers (vLLM) + 1 learner | RL (GRPO): generation dominates cost, so most GPUs generate and one trains. |

32 GB RAM per node is enough for phases B and D. Phase C with CPU offload would be RAM-bound.

## Explicitly not doing
Training a frontier-scale model from scratch. Five RTX 3060s give roughly 0.06 PFLOP/s of bf16 compute in total,
which is several orders of magnitude short of that. A from-scratch *small* model (≤1 B) for research is possible later.
