# Stage-1 baseline: Granite-4.2-8B (4-bit NF4), measured 2026-12-06

Run: `experiments/evals/20261206-003340_granite-4.2-8b-4bit/` (`summary.json` + `samples.jsonl` hold every
output and its execution result). Config: `configs/eval/baseline.yaml`.

## Results (pass@1, greedy, non-thinking mode, 768-token answer budget)

| Benchmark | Tasks | Passed | pass@1 | Syntactically valid | Timeouts |
|---|---|---|---|---|---|
| HumanEval+ (base + plus tests) | 164 | 127 | **77.4%** | 90.2% | 0 |
| MBPP+ (base + plus tests) | 378 | 256 | **67.7%** | 93.1% | 1 |

## Speed & memory (RTX 3060 12 GB, bitsandbytes NF4, HF `generate`)

| Metric | Value |
|---|---|
| Model load (from local cache) | 10 s |
| VRAM, weights only | 5.38 GiB |
| Peak VRAM during eval (torch reserved / NVML total incl. desktop) | 9.37 GiB / 10.3 GiB |
| Time to first token (37-token prompt) | 0.129 s |
| Single-stream decode | **23.2 tokens/s** |
| Batched generation (batch 8, useful tokens/s) | 43 (HumanEval+) · 24 (MBPP+) |
| Full eval wall time | 61 min |
| Max GPU temperature / power | 68 °C / 162 W; no thermal pauses |

## Observations
- **Most syntax failures are truncation.** Even in non-thinking mode the model often "reasons in comments" inside
  the code block and runs past the 768-token budget. 16 of the 37 HumanEval+ failures are unparseable, and 10 of
  those are long, truncated outputs. That's a concrete SFT target: concise, complete solutions. Raising the
  budget would raise the score but also slow every eval. The budget stays fixed so checkpoints stay comparable.
- The failures we inspected are genuine model errors, not harness bugs (e.g. Mbpp/7 keeps punctuation in words;
  Mbpp/9 returns `None` instead of the rotation count).
- **Speed is limited by bitsandbytes 4-bit decoding** in HF `generate`. That's fine for evaluation. For serving,
  merge the adapter and run an optimized engine (vLLM on Linux, or llama.cpp GGUF on Windows) instead.

## Not yet measured (planned, ROADMAP Stage 1)
LiveCodeBench (post-cutoff problems), BigCodeBench, multi-language execution, thinking-mode accuracy, and
run-to-run variance. Greedy decoding is deterministic up to GPU numerics, so we'll re-run once to measure it.

Vendor-reported scores (model card) use different harnesses and full precision. **Don't compare them directly**
with this table.
