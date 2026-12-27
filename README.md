# Orbem

Orbem is a local chat and coding app for Windows x64 and Ubuntu 24.04. [Download the latest release](https://github.com/XbinaryzeroX/orbem/releases/latest) or see the [desktop app guide](app/README.md). It also builds and runs on Ubuntu: see [Orbem on Ubuntu](app/LINUX.md).

## Update Orbem from PowerShell

Close Orbem. From this project folder, run

```powershell
.\update.cmd
```

Use `.\update.cmd -Check` to check without installing. You need [GitHub CLI](https://cli.github.com/) signed in to any GitHub account (`gh auth login`). If your checkout predates the command, run `git pull --ff-only` first.

The command updates `app\src-tauri\target\release\orbem.exe` from the latest stable release. It verifies the SHA-256 digest and app version, then keeps the previous executable as `orbem.exe.bak`. It leaves your chats, settings, local models, inference tools and source files in place. See [portable updates](app/README.md#update-a-portable-copy) for other install locations.

## aicoder research

A from-the-ground-up research stack for building a specialized **coding model**. It runs on one consumer GPU
today, with a documented path to a small multi-node cluster.

**Current base model:** [IBM Granite-4.2-8B](https://huggingface.co/ibm-granite/granite-4.2-8b) (Apache-2.0),
fine-tuned with QLoRA. The choice is explained in [docs/reports/model-selection.md](docs/reports/model-selection.md).

> **Honest scope.** One RTX 3060 can't train a frontier model from scratch, and nothing here claims to.
> What it *can* do is measurably improve a strong open 8B model on coding through curated data, preference
> optimization and verifiable-reward RL, and build the infrastructure that scales with more GPUs.
> Every number in `docs/reports/` comes from a run whose files are in `experiments/`.

## What's ours vs third-party

| Ours (original work) | Third-party (credited, not ours) |
|---|---|
| All code in `src/aicoder`, `scripts/`, `tests/` | Granite-4.2-8B weights & tokenizer (IBM, Apache-2.0) |
| Training/eval/data configs in `configs/` | Training datasets listed in `data/registry/datasets.yaml` |
| LoRA adapters we train (`experiments/runs/*/adapter`) | Benchmarks: HumanEval+, MBPP+ (EvalPlus, Apache-2.0) |
| Curated data mixes + manifests, eval results, docs | PyTorch, Transformers, PEFT, TRL, bitsandbytes … (see `requirements.txt`) |

## Setup (Windows 11, NVIDIA GPU)

Requirements: Python 3.11 or 3.12 (3.13 is not supported by parts of the stack) and a recent NVIDIA driver.
**No CUDA toolkit install is needed.** The PyTorch wheel bundles the CUDA runtime.

```powershell
python -m venv .venv
.\.venv\Scripts\python.exe -m pip install --upgrade pip
.\.venv\Scripts\python.exe -m pip install torch==2.10.0 --index-url https://download.pytorch.org/whl/cu130
.\.venv\Scripts\python.exe -m pip install -r requirements.txt
.\.venv\Scripts\python.exe -m pip install -e . --no-deps
```

Verify:

```powershell
.\.venv\Scripts\python.exe -c "import torch; print(torch.__version__, torch.cuda.is_available(), torch.cuda.get_device_name(0))"
```

```powershell
.\.venv\Scripts\python.exe -m bitsandbytes
```

```powershell
.\.venv\Scripts\python.exe -m pytest
```

Models and datasets are downloaded into `.cache/` inside the project the first time they're used
(about 17.6 GB for Granite-4.2-8B).

## Run it

All commands are run from the project folder. Every step writes its results under `experiments/`.

| Step | Command | Time on RTX 3060 |
|---|---|---|
| 1. Build the training data | `.\.venv\Scripts\python.exe scripts\prepare_data.py configs\data\pilot.yaml` | ~1 min |
| 2. Baseline eval of the base model | `.\.venv\Scripts\python.exe scripts\evaluate.py configs\eval\baseline.yaml` | 61 min (542 tasks) |
| 3. Smoke-test training (30 steps) | `.\.venv\Scripts\python.exe scripts\train.py configs\train\smoke.yaml` | 15 min |
| 4a. Pilot-short SFT (500 steps) | `.\.venv\Scripts\python.exe scripts\train.py configs\train\pilot_short.yaml --run-name pilot-short-001` | ≈4.3 h |
| 4b. Full pilot SFT (1 epoch) | `.\.venv\Scripts\python.exe scripts\train.py configs\train\pilot.yaml --run-name pilot-001` | ≈13.8 h |
| 5. Evaluate a trained adapter | `.\.venv\Scripts\python.exe scripts\evaluate.py configs\eval\baseline.yaml --adapter experiments\runs\<run>\adapter` | 61 min |
| 6. Use the model | `.\.venv\Scripts\python.exe scripts\chat.py --adapter experiments\runs\<run>\adapter` | interactive |
| Dashboard | `.\.venv\Scripts\python.exe scripts\dashboard.py` → http://127.0.0.1:8765 | — |
| Desktop chat app (Rust/Tauri) | `app\src-tauri\target\release\orbem.exe`. Build, design and verification: [app/README.md](app/README.md) | — |

- **Resume** an interrupted run: run the same command again with `--run-name <the run's folder name>`. Training
  continues from the last checkpoint.
- **Pause / resume / stop** a running job from the dashboard. Stop saves a checkpoint first.
- **Quick checks:** `scripts\evaluate.py ... --limit 20` runs only the first 20 tasks per benchmark. Partial runs
  are labelled `partial` in the dashboard and are **not** benchmark scores.
- `scripts\chat.py --prompt "..."` answers one prompt. Add `--think` for Granite's reasoning mode.

## Current results

| | HumanEval+ | MBPP+ | Notes |
|---|---|---|---|
| Granite-4.2-8B base, 4-bit (baseline) | **77.4%** (127/164) | **67.7%** (256/378) | greedy, non-thinking, 768-token budget. [details](docs/reports/baseline.md) |
| + pilot-short-001 (500-step QLoRA SFT) | 61.0% (100/164) **−16.5** | 59.0% (223/378) **−8.7** | regression. Weaker-teacher data; gate failed. [details](docs/reports/pilot-short.md) |

Compare all evaluated checkpoints: `.\.venv\Scripts\python.exe scripts\compare_evals.py --gate 1.0`

## Layout

```
configs/          YAML configs (inheritance via `extends:`)
  model/          base-model + quantization settings
  data/           dataset mixes
  train/          QLoRA experiments (smoke, pilot, ...)
  eval/           benchmark settings
  accelerate/     multi-GPU / multi-node examples (future cluster)
data/registry/    dataset provenance + license registry (the license gate)
data/processed/   built datasets + manifest.json             (git-ignored)
src/aicoder/
  data/           sources, filters (secrets/PII/syntax/quality/difficulty), dedup, contamination, pipeline
  train/          SFT trainer + callbacks (metrics, pause/stop control, thermal guard)
  eval/           benchmark loaders + runner (pass@1, latency, VRAM)
  dashboard/      FastAPI app + single-page UI
  sandbox.py      resource-limited execution of generated code
  monitor.py      GPU/CPU/RAM sampling + thermal guard
  modeling.py     model/tokenizer loading (4-bit, adapters, VRAM cap)
scripts/          CLI entry points
tests/            pytest suite
docs/adr/         architecture decision records
docs/reports/     hardware, model selection, baseline, smoke test, data reports
experiments/      runs/, evals/ (git-ignored artifacts; summaries are copied into docs/reports)
```

## Third-party tools

The speech tools in `tools/` (Piper, whisper.cpp and what they include) belong to their makers. See
[their licences](tools/THIRD-PARTY-NOTICES.md). Orbem's own code has no licence yet.

## Reproducibility

Every training run folder contains `config.resolved.yaml`, `environment.json` (library versions, GPU, git
commit), `metrics.jsonl`, `system.jsonl` and `status.json`. Every eval folder contains `summary.json` (config,
environment, scores, latency, peak VRAM) and `samples.jsonl` (each raw model output, the extracted solution and
its execution result). Every dataset has `manifest.json` (upstream commit SHAs, licenses, drop counts).

## Safety rails built in

- The data pipeline **refuses unapproved sources** and drops anything that overlaps the benchmarks.
- Generated code runs in a **Job-Object-limited child process** (memory, process count, timeout). This is not
  a security sandbox; RL needs containers ([ADR-0005](docs/adr/0005-sandboxing.md)).
- Transformers' automatic **download-and-execute of Hub kernels is disabled** ([ADR-0003](docs/adr/0003-training-stack.md)).
- **Thermal guard:** training and eval pause at 83 °C GPU and resume at 75 °C.
- **VRAM cap:** prevents Windows' silent spill of GPU memory into system RAM.
- The dashboard listens on **127.0.0.1 only** and can only start configs from `configs/train/`.

See [ROADMAP.md](ROADMAP.md) for the stage plan and gates.
