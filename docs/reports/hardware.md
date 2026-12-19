# Hardware & software inventory (measured 2026-12-06)

| Item | Value |
|---|---|
| OS | Windows 11 Home, build 26300, 64-bit |
| CPU | AMD Ryzen 7 7700X: 8 cores / 16 threads, 4.5 GHz |
| RAM | 64 GB (2 × 32 GB DDR5, configured 5200 MT/s) |
| GPU | NVIDIA GeForce RTX 3060, 12 GB GDDR6, compute capability 8.6 (Ampere), 170 W power limit, PCIe Gen4 x16 |
| Driver | 621.14 (CUDA 13.5 user-mode driver) |
| iGPU | AMD Radeon (Ryzen 7000 integrated). The display can run on it to free VRAM. |
| Storage | Samsung 990 EVO Plus 4 TB NVMe (C:, 2.7 TB free); MSI M390 1 TB NVMe (no drive letter) |
| Python | 3.12.10 (system), project venv `.venv` |
| PyTorch | 2.10.0+cu130. `torch.cuda.is_available()` = True, bf16 supported |
| bitsandbytes | 0.50.2, `python -m bitsandbytes` → SUCCESS |
| CUDA toolkit (nvcc) | not installed, not needed (wheels bundle the runtime) |
| WSL / Docker | not installed |
| Git / git-lfs | 2.55 / installed |
| Long paths | disabled (worked around; see ADR-0001) |

## Implications
- **12 GB VRAM** is enough for QLoRA on an 8 B model at 2K tokens. The ~1 GB taken by the desktop and other apps
  (measured 1.0 GB idle) reduces headroom. Closing GPU-using apps (browser, Steam, overlays) before long runs helps.
- **64 GB RAM** comfortably covers dataset processing and paged optimizer states.
- **The NVMe has plenty of capacity.** Model + caches for this stage take about 25 GB.
- **Thermals:** idle 41–45 °C. The trainer pauses itself at 83 °C and resumes at 75 °C (configurable).
