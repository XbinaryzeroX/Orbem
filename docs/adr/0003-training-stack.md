# ADR-0003: Training stack

**Status:** accepted, 2026-12-06

| Component | Choice | Version | Why |
|---|---|---|---|
| Framework | PyTorch | 2.10.0+cu130 | Unsloth's Windows docs show this exact build verified on an RTX 3060. Bundles the CUDA 13.0 runtime. |
| Models | HF Transformers | 5.26.0 | Granite is supported natively. |
| Adapters | PEFT (LoRA/QLoRA) | 0.22.0 | Standard choice, and works under DDP and FSDP later. |
| Trainer | TRL `SFTTrainer` | 1.19.0 | Same library later gives DPO and GRPO (Stages 3–4). |
| 4-bit | bitsandbytes | 0.50.2 | Native Windows wheels. `python -m bitsandbytes` → SUCCESS on this GPU. |
| Multi-GPU | Accelerate (+ DeepSpeed ZeRO / FSDP on Linux) | 1.16.0 | One entry point, no code changes (ADR-0006). |
| Attention | PyTorch SDPA | built in | Flash-Attention-2 has no Windows wheels. SDPA dispatches to FlashAttention or mem-efficient kernels on sm_86. |

## Not adopted yet

- **Unsloth** (2026.12.3) claims faster training and lower VRAM, and supports Windows through `triton-windows`.
  It pulls in Triton plus custom kernels and patches Transformers at import. We'll benchmark it against the HF
  stack on the same config **after** the HF baseline is measured, and adopt it only if it's faster at equal loss.
  (Roadmap item; keep the HF path as the reference.)
- **DeepSpeed** on Windows: partial support. It belongs on the Linux cluster.
- **Flash-Attention 2/3 package**: no Windows wheels; SDPA covers it.

## Security decision: hub kernels disabled
Transformers ≥5 by default downloads and **executes kernel code from Hugging Face repositories** at model load
(`kernels-community/*`). We saw it fetch `liger-kernels`, `rotary` and `activation` on the first load.
That's unpinned third-party code, so it's disabled through `USE_HUB_KERNELS=NO` (set in `aicoder/__init__.py`) and
`use_kernels=False` in `modeling.py`, and the downloaded copies were deleted. Re-enable only for a pinned,
reviewed kernel revision.

## Memory techniques in use
4-bit NF4 + double quant, LoRA (≈0.5% params trainable), gradient checkpointing (non-reentrant), gradient
accumulation, bf16 autocast, TF32 matmuls, paged 8-bit AdamW, completion-only loss, no packing (pilot).
