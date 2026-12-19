# Dataset report: pilot-v1 (built 2026-12-06)

Config: `configs/data/pilot.yaml`. Full manifest: `data/processed/pilot-v1/manifest.json`. Build time: ~1 min (CPU).

## Sources (pinned upstream revisions)
| Source | Revision | License | Seen | Kept |
|---|---|---|---|---|
| bigcode/self-oss-instruct-sc2-exec-filter-50k | `356bb069ee` | ODC-By-1.0 | 20,000 | 19,968 |
| bigcode/commitpackft (11 languages × 600) | `fc56fe33c0` | MIT | 6,600 | 6,424 |

## Output
- **train 25,300 · val 533 · test 559** (deterministic hash split)
- Languages: Python 19,693 (instruction→solution), plus ~550–575 code-edit tasks each for JavaScript,
  TypeScript, C++, Rust, Java, SQL, Shell, PowerShell, HTML and CSS.
- Length (prompt+answer, characters): p50 1,207 · p90 2,276 · p99 3,260 · max 5,954. That's roughly
  ≤1.5K tokens, so `max_length: 2048` truncates nothing.
- Difficulty (heuristic): easy 21,609 · medium 4,521 · hard 262. **The mix is skewed easy.** The next data
  iteration should add harder sources (OpenCodeReasoning, OpenCodeInstruct after provenance review).

## Dropped (per reason)
| Reason | Count |
|---|---|
| Python syntax error | 47 |
| Unbalanced brackets (JS 32, TS 20, Java 14, Rust 10, C++ 3) | 79 |
| Duplicates (29 exact, 22 near) | 51 |
| Benchmark contamination | 17 |
| Secrets (8 hard-coded passwords, 3 Google API keys) | 11 |
| Quality (unclosed fence, repetitive, too short) | 3 |

PII redactions: 1,078 values (emails, public IPs, phone numbers) replaced with documentation placeholders.

## Contamination filter calibration
The first version used 13-*token* n-grams with punctuation as tokens and indexed the benchmark test harnesses.
It dropped **2,854** records (14%). Spot checks showed false positives: number runs (`1 2 3 4 …`), harness
boilerplate, and generic idioms. After switching to 13-*word* n-grams over prompts and reference solutions only,
and requiring ≥6 distinct non-numeric words per n-gram, it drops **17**. Spot-checked survivors of the
flag are idioms like the `sqrt`-bounded prime loop plus genuine topic overlaps (e.g. "largest prime factor" =
HumanEval/59). We deliberately keep these drops: over-dropping 0.07% costs nothing, while under-dropping would
inflate our benchmark scores.
