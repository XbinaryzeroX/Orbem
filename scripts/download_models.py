"""Download the extra chat models (2026-12-09): two GGUFs for llama.cpp and two diffusion models
(safetensors + the authors' modeling code, run by aicoder.diffusion_serve). Resumable."""
import time

import aicoder  # noqa: F401  (sets HF_HOME to the project's .cache: must come before huggingface_hub)
from aicoder import PROJECT_ROOT
from huggingface_hub import hf_hub_download, snapshot_download

GGUF_DIR = PROJECT_ROOT / ".cache" / "gguf"
jobs = [
    ("gguf", "google/gemma-4-12B-it-qat-q4_0-gguf", "gemma-4-12b-it-qat-q4_0.gguf"),
    ("snap", "Dream-org/Dream-v0-Instruct-7B", None),
    ("snap", "apple/DiffuCoder-7B-cpGRPO", None),
    ("gguf", "ggml-org/Qwen3.6-35B-A3B-GGUF", "Qwen3.6-35B-A3B-Q4_K_M.gguf"),
]
for kind, repo, fname in jobs:
    t = time.time()
    print(f"[{time.strftime('%H:%M:%S')}] start {repo} {fname or ''}", flush=True)
    for attempt in range(5):
        try:
            if kind == "gguf":
                p = hf_hub_download(repo, fname, local_dir=GGUF_DIR)
            else:
                p = snapshot_download(repo, allow_patterns=["*.json", "*.py", "*.safetensors", "*.txt", "*.md"])
            break
        except Exception as e:  # network hiccup: retry (downloads resume)
            print(f"  retry {attempt + 1}: {type(e).__name__}: {e}", flush=True)
            time.sleep(20)
    print(f"[{time.strftime('%H:%M:%S')}] done {repo} -> {p} ({(time.time() - t) / 60:.1f} min)", flush=True)
print("ALL DONE", flush=True)
