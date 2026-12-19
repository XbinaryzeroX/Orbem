"""aicoder: an independent coding-model research stack.

Original code in this package is ours. Pretrained weights (e.g. IBM Granite) and
third-party datasets are NOT part of this package; see docs/ and data/registry/.
"""

import os
from pathlib import Path

__version__ = "0.1.0"

PROJECT_ROOT = Path(__file__).resolve().parents[2]

# Keep every model/dataset download inside the project (not the user profile), so the
# whole research environment is self-contained and easy to move to a storage server.
os.environ.setdefault("HF_HOME", str(PROJECT_ROOT / ".cache" / "huggingface"))
# `datasets` lock-file names embed the full cache path, which overflows Windows' 260-char
# MAX_PATH unless LongPathsEnabled=1 (needs admin). A short cache dir avoids that.
os.environ.setdefault("HF_DATASETS_CACHE", str(PROJECT_ROOT / ".cache" / "ds"))
os.environ.setdefault("HF_HUB_DISABLE_SYMLINKS_WARNING", "1")
# transformers>=5 downloads and executes "hub kernels" (code from HF repos) at model load by
# default. We only run pinned, reviewed dependencies, so this is off (ADR-0003).
os.environ["USE_HUB_KERNELS"] = "NO"
os.environ.setdefault("HF_HUB_DISABLE_TELEMETRY", "1")
os.environ.setdefault("TOKENIZERS_PARALLELISM", "false")
