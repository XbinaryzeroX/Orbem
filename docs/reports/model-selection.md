# Base-model selection (2026-12-06)

**Decision: `ibm-granite/granite-4.2-8b` (Apache-2.0), QLoRA in 4-bit NF4.** Runner-up: `Qwen/Qwen3.5-9B`.

Hardware constraint: one RTX 3060 12 GB, Windows 11 native (no WSL), so no Linux-only CUDA extensions.

## Candidates

All figures are **vendor-reported** (from each model card on Hugging Face, fetched 2026-12-06), not measured by us.
Different vendors use different harnesses, so small gaps across vendors don't mean much. Our own measured
numbers are in `baseline.md`.

| Model | Params | License | Architecture | LiveCodeBench v6 | Other coding / agentic | Context | Fits QLoRA on 12 GB? | Windows-native training risk |
|---|---|---|---|---|---|---|---|---|
| **IBM Granite-4.2-8B** (2026-08) | 8.79 B dense | Apache-2.0 | Standard decoder (`GraniteForCausalLM`), GQA 32/8, 40 layers | **73.2** | SWE-bench Verified 47.7, Terminal-Bench 2.1 20.6, BFCL v4 52.4 | 128K (512K ext.) | Yes (~5.4 GiB weights in NF4) | **Low**: plain transformer, no custom kernels |
| Qwen3.5-9B (2026-02) | 9.65 B | Apache-2.0 | Hybrid Gated-DeltaNet + gated attention, multimodal (`Qwen3_5ForConditionalGeneration`) | 65.6 | BFCL v4 66.1, TAU2 79.1, OJBench 29.2 | 262K | Yes | **High**: the linear-attention layers want Triton / flash-linear-attention kernels; slow fallback on Windows |
| Gemma-4-12B "Unified" (2026-05) | 11.96 B | Apache-2.0 | Encoder-free multimodal, sliding + global attention | 72.0 | Codeforces ELO 1659 | 256K | Tight (shorter max_length) | Medium: new architecture, multimodal |
| Qwen3-8B (2025-04) | 8.19 B dense | Apache-2.0 | Standard decoder | lower (older generation) | — | 128K | Yes | Low |
| Ministral-3-8B (2025-10) | 8.92 B | Apache-2.0 | Multimodal `Mistral3ForConditionalGeneration` | not on card | — | — | Yes | Medium |
| Llama-3.1-8B (2024-07) | 8.03 B | Llama 3.1 Community License (gated) | Standard decoder | far behind 2026 models | — | 128K | Yes | Low, but the license adds attribution and naming obligations |
| DeepSeek V4 family | very large MoE | MIT | MoE | — | — | — | **No** (needs data-center GPUs) | n/a |
| Qwen4-35B-A3B (2026-12-03) | 56.8 B total, MoE | Apache-2.0 | MoE | not checked | — | — | **No**: even at 4 bits, ~57 B params won't fit in 12 GB for training | n/a |

## Why Granite-4.2-8B

1. **Strongest coding score among models we can train reliably on this GPU.** It has the highest LiveCodeBench v6
   in the ≤12 B group, plus published SWE-bench and Terminal-Bench numbers (repository-level, agentic).
2. **A plain dense transformer.** QLoRA through bitsandbytes and PEFT is mature for this architecture, and every
   stack (TRL, Unsloth, vLLM, DeepSpeed, FSDP) supports it. Nothing in training depends on Linux-only kernels.
3. **Clean commercial terms.** It's Apache-2.0, ungated, and IBM publishes the training-data listing. That
   simplifies our provenance story for a future commercial release.
4. **It already does tool calling and has a thinking mode**, which Stage 5 (agent) needs.

## Why not "bigger"

Training the 27 B to 35 B Qwen models even with QLoRA needs at least 20 GB of VRAM at useful sequence lengths.
A model that only trains with batch 1 at 512 tokens and CPU offload would give worse results than a well-trained 8 B.
Once the cluster exists (4× RTX 3060 over Ethernet), the plan is to keep the 8 B and scale data and RL, **not**
parameters. See ROADMAP.

## Re-evaluate when

- Any vendor ships a ≤10 B coder that beats Granite-4.2-8B on **our** measured baseline (not only the vendor card).
- Unsloth or another library gains solid Windows support for Qwen3.5's Gated-DeltaNet layers (then retest Qwen3.5-9B).
