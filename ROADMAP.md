# Roadmap

Each stage has a **gate**: a measurable condition that must be met (on our own benchmarks, compared with the
previous checkpoint) before we move to the next one. Nothing counts as an improvement unless it's measured.

## Stage 0: Foundation ✅ (2026-12-06)
- [x] Hardware and driver inspection (`docs/reports/hardware.md`)
- [x] Model selection research (`docs/reports/model-selection.md`, ADR-0002)
- [x] Isolated, pinned environment (`requirements.txt`, ADR-0003)
- [x] Data pipeline: license gate, secret/PII filtering, syntax checks, dedup, contamination, difficulty, splits, manifest
- [x] Sandboxed evaluation harness (HumanEval+, MBPP+)
- [x] QLoRA trainer: checkpoints, resume, early stopping, thermal guard, metrics, pause/stop control
- [x] Local dashboard
- [x] Unit tests (`pytest`)

## Stage 1: Baseline
- [x] Base model measured on HumanEval+ and MBPP+ (`docs/reports/baseline.md`)
- [ ] LiveCodeBench (problems released after Granite-4.2's data cutoff only) through a Windows-safe stdin/stdout runner
- [ ] BigCodeBench-Hard in a dedicated eval venv (many third-party libraries)
- [ ] Thinking-mode evaluation (separate config; 5–10× slower)
- [ ] Multi-language eval (MultiPL-E style: C++, Rust, JS/TS, Java) with local compilers
- **Gate:** baseline numbers recorded with the run IDs that produced them.

## Stage 2: Supervised fine-tuning
- [x] Smoke test (30 steps): VRAM and throughput measured (`docs/reports/smoke-test.md`)
- [x] Pause/stop/resume and loss-mask verified on real runs
- [x] Pilot-short: 500 steps, 4.3 h. **Gate failed:** HumanEval+ −16.5, MBPP+ −8.7 (`docs/reports/pilot-short.md`)
- [ ] ~~Full pilot on pilot-v1~~ cancelled. Data from a weaker teacher degrades Granite-4.2.
- [ ] Next: self-distillation data, i.e. Granite's own execution-verified solutions (rejection sampling), or go straight to Stage 3 DPO
- [ ] Evaluate the pilot adapter against the baseline. Check for regressions on MBPP+ and on non-Python edits.
- [ ] Approve more sources after checking provenance: OpenCodeInstruct (test-verified), OpenCodeReasoning, OpenCoder
- [ ] Multi-language syntax validation with real compilers (gcc/clang, rustc, javac, node --check, tsc)
- [ ] Benchmark Unsloth against HF on the same config (ADR-0003)
- **Gate:** pass@1 improves on at least one benchmark, by more than the run-to-run noise we measure, with no
  regression worse than −1 point anywhere else.

## Stage 3: Preference optimization (DPO / KTO / ORPO)
- [ ] Build preference pairs **from execution**: sample k solutions, then pair passing (chosen) against failing (rejected)
- [ ] DPO with TRL on the SFT adapter
- **Gate:** improvement over Stage 2 on held-out tasks, and the hallucination rate (non-existent APIs) doesn't increase.

## Stage 4: RL with verifiable rewards (GRPO)
- [ ] **Prerequisite:** container sandbox on Linux/WSL2 (ADR-0005)
- [ ] Reward = compile ✓ + unit tests passed (graded) + runtime/efficiency bonus + format compliance
- [ ] Anti-reward-hacking checks: hidden tests, test-file tamper detection, timeouts
- [ ] Rollouts with vLLM on cluster nodes (ADR-0006, phase D)

## Stage 5: Agentic coding (separate package `agent/`, model-agnostic)
- [ ] Tool API: read/list files (allow-listed roots), edit with diffs, run approved commands, run tests, search docs
- [ ] Plan → act → test → reflect loop with budget limits
- [ ] SWE-bench Lite / SWE-Gym evaluation (Linux + Docker)

## Infrastructure track
- [ ] Ubuntu image for cluster nodes; NCCL DDP test across 2 nodes (`configs/accelerate/multi_node_ddp.example.yaml`)
- [ ] Shared storage for `experiments/` and `.cache/`
- [ ] OpenAI-compatible serving (vLLM) for the agent and for internal users
- [ ] Model registry: adapter versions + eval summaries + data manifests → model cards
