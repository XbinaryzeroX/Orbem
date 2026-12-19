# Pilot-short SFT: result (2026-12-06), **negative**

Run `experiments/runs/pilot-short-001` (config `configs/train/pilot_short.yaml`), eval
`experiments/evals/20261206-141912_granite-4.2-8b-4bit_pilot-short-001_adapter`.

## Training
- 500 steps, effective batch 16, 8,000 examples from pilot-v1, 3.10 M tokens, 4 h 19 min (199 tok/s).
- Peak: 10.76 GiB torch reserved, 71 °C, 170 W, 0 thermal cooldowns.
- Train loss 0.64 → 0.31. Eval loss (256 held-out) 0.343 @100 → 0.330 @500, monotonic; no overfitting signal.

## Benchmarks (same config as baseline: 4-bit, greedy, non-thinking, 768 tokens)

| | HumanEval+ | MBPP+ | syntax-valid (HE+/MBPP+) | decode tok/s |
|---|---|---|---|---|
| Base | **77.4%** (127/164) | **67.7%** (256/378) | 90.2% / 93.1% | 23.2 |
| + pilot-short-001 | 61.0% (100/164) | 59.0% (223/378) | 99.4% / 99.5% | 11.6 |
| Δ | **−16.5** | **−8.7** | | |

**Gate: FAIL.** The full pilot (`pilot.yaml`, ~13.8 h) should **not** be run on this data mix.

## Diagnosis (from `samples.jsonl`)
- Per task: lost 41 / gained 14 on HumanEval+, lost 59 / gained 26 on MBPP+.
- Of the lost tasks, almost all are wrong answers (`AssertionError`), not format problems. Unterminated code
  blocks fell from 43 to 2 and syntax validity rose to 99%.
- The adapter learned the *style* of self-oss-instruct-sc2: a short explanation plus a direct one-shot solution.
  The base model's longer answers, which work through edge cases, were more often correct. Example: HumanEval/18
  (overlapping substring count) was answered with `str.count`, which counts non-overlapping matches.
- The most likely root cause is that the data is **distillation from a weaker teacher** (StarCoder2-15B-generated
  responses) applied to a stronger, already post-trained instruct model at LR 1e-4. Low eval loss here measures
  imitation of that teacher, not correctness.
- The decode speed halving comes from running an unmerged LoRA on a 4-bit model. It can be fixed by merging for
  inference; it is unrelated to quality.

## What this changes
1. Do not SFT Granite-4.2 on weaker-model synthetic data. Eval loss is not a proxy for pass@1, so every
   SFT candidate must be scored on benchmarks before it's scaled up.
2. Next data should be **at least as strong as the model**, preferably **execution-verified**:
   - **Self-distillation / rejection sampling:** sample k solutions from Granite itself on training problems
     that have tests (e.g. OpenCodeInstruct, which needs license review). Keep only passing ones, then SFT on them.
   - Or skip SFT and go straight to **DPO on execution-verified pairs** (Stage 3), which keeps the model's
     own style.
3. If SFT is retried, use a lower LR (≤2e-5), fewer steps, and a cheap early check: `evaluate.py --limit 40`
   on intermediate checkpoints.
