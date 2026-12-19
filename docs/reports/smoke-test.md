# QLoRA smoke test and full-training recommendation (measured 2026-12-06)

Run: `experiments/runs/smoke-001/` · Config: `configs/train/smoke.yaml` (inherits `qlora_base.yaml`)

Setup: Granite-4.2-8B in NF4 + double quant · LoRA r=16, α=32, all linear layers (49.5 M trainable = 0.56%) ·
max_length 2048 · batch 1 × grad-accum 16 · paged AdamW 8-bit · lr 1e-4 cosine · bf16 · gradient checkpointing ·
SDPA attention · completion-only loss, non-thinking chat template.

## Measured

| Metric | Value |
|---|---|
| Optimizer steps | 30 (480 examples, 184k tokens) |
| Time per optimizer step (16 examples) | **29.6–30.3 s** (steady state) |
| Training throughput | **~200 tokens/s** · 0.52 examples/s |
| Peak VRAM: torch allocated / reserved / NVML incl. desktop | 9.38 / 9.93 / 10.75 GiB |
| Peak system RAM | 19.9 GiB |
| GPU temperature / power | max 70 °C / 169 W (power limit 170 W); no thermal pauses |
| Train loss (first logged → last) | 0.613 → 0.222 (noisy at this scale) |
| Eval loss (32 val examples) at step 15 → 30 | 0.3706 → **0.3585** |
| Eval token accuracy at step 30 | 87.3% |
| Model load + data tokenization | ~1 min |

## Verified behaviours
- **Loss masking:** 111 prompt tokens masked and 549 trained on the first example. Training starts exactly at
  the assistant answer, so the chat-template prefix check works.
- **Checkpoint + resume:** stopped a 16-step run from the control file at step 5. It saved `checkpoint-5` and
  ended as `stopped`. Re-running with the same `--run-name` resumed and logged steps 6–16 (no gaps or repeats).
- **Pause / resume:** the run held at step 5 for 20 s while paused, then continued.
- **Finished runs are not retrained** when the same command is repeated.
- **Adapter inference:** `scripts/chat.py --adapter experiments/runs/smoke-001/adapter` loads and answers.
  After 30 steps the answer copies the dataset's explain-then-code style, and the Rust it wrote **does not
  compile** (`Some(element)` is `Option<&i32>`). That's expected. The smoke adapter proves the pipeline works;
  it is not a better model, and it was not benchmarked.

## Variant probe: batch 2 × accumulation 8 (`experiments/runs/bs2-probe/`)
29.0 s/step (no real gain; its higher token/s figure includes padding tokens), and peak VRAM rose to
**11.67 GiB of 12**. Rejected: no speedup, and too little headroom for a 14-hour run.

## Recommendation for the first real run

The 30 s/step rate measured above sets the cost. With `pilot-v1` = 25,300 training examples:

| Option | Examples | Optimizer steps | Training time | + periodic evals | Total |
|---|---|---|---|---|---|
| **A. Pilot-short (recommended first)** | 8,000 (random subset) | 500 | ~4.2 h | ~6 min | **≈ 4.3 h** + 1 h benchmark |
| B. Pilot, 1 full epoch (`configs/train/pilot.yaml`) | 25,300 | 1,581 | ~13.2 h | ~35 min | **≈ 13.8 h** + 1 h benchmark |

Why A first: it answers the key question (does our data improve HumanEval+/MBPP+ without regressions?) at
a third of the cost. If it passes the Stage-2 gate (`scripts/compare_evals.py --gate 1.0`), run B. If it doesn't,
fix the data mix before spending 14 hours. Known risk: the mix is 86% "easy" Python, and the dataset's verbose
explain-then-code style could *lengthen* answers and hurt the 768-token eval budget. Watch HumanEval+ truncations.

Keep unchanged from the smoke test: batch 1 × accum 16, r=16/α=32 on all linear layers, lr 1e-4 cosine with 3%
warmup, max_length 2048 (p99 of the data is ~1K tokens, so nothing is truncated), eval and checkpoint every
100 steps, early stopping with patience 3 on eval loss, thermal guard 83/75 °C.

Speed-ups worth measuring later, without lowering quality: Unsloth kernels (ADR-0003), sequence packing with
correct cross-attention masking, and running the display on the Ryzen iGPU to free ~1 GB of VRAM.
