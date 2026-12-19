# ADR-0002: Base model is IBM Granite-4.2-8B with QLoRA

**Status:** accepted, 2026-12-06. Full comparison: `docs/reports/model-selection.md`.

## Decision
Fine-tune `ibm-granite/granite-4.2-8b` (Apache-2.0) with QLoRA: 4-bit NF4 base, double quantization,
bf16 compute, and LoRA adapters on all linear layers.

## Ownership boundary
- **Third-party:** the Granite weights, tokenizer and chat template. Credit IBM and keep the Apache-2.0 notice.
- **Ours:** the LoRA adapters we train, all code in `src/`, `scripts/` and `configs/`, the curated data mixes and
  manifests, evaluation results, and documentation.
- A merged model (base + our adapter) is a derivative of Granite and must carry Apache-2.0 attribution.

## Consequences
- The baseline is measured on the **same 4-bit quantized model** we train on, so improvements come from our
  training, not from a precision change.
- Changing the base model later means retraining adapters (adapters don't transfer between models).
