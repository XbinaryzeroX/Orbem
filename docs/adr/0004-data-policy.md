# ADR-0004: Training-data policy

**Status:** accepted, 2026-12-06. Registry: `data/registry/datasets.yaml`.

1. **License gate.** The pipeline refuses any source that isn't `status: approved`. A source is approved only after
   its license is verified on the dataset card **and** (for synthetic data) its generator's terms allow training
   competing models.
2. **No proprietary model outputs** unless their terms explicitly allow it. Example: Magicoder-OSS-Instruct is
   excluded because its card names `gpt-3.5-turbo-1106` as the generator.
3. **Benchmarks are eval-only.** HumanEval+, MBPP+, LiveCodeBench, BigCodeBench and SWE-bench never enter training.
   They feed a contamination index (13-word n-grams over prompts and reference solutions). Any training record that
   shares one *informative* n-gram (≥6 distinct non-numeric words) is dropped.
4. **Secrets → drop the record. PII → redact.** Emails, public IPs and phone numbers are replaced with reserved
   documentation values. Example and loopback values are kept.
5. **Every processed dataset has a manifest:** upstream commit SHAs, licenses, attribution flags, per-stage drop
   counts, and a config hash. That's what makes provenance auditable for a commercial release.
6. **Quality over quantity:** prefer execution-verified sources (self-oss-instruct, OpenCodeInstruct test scores)
   and real human edits (CommitPackFT) over large unverified synthetic dumps.

Attribution owed (ODC-By / CC-BY / MIT): BigCode (self-oss-instruct-sc2, CommitPackFT and the original repository
authors). Keep this list in sync with the manifests when releasing a model.
