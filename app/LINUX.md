# Orbem on Ubuntu

Built and tested on Ubuntu 24.04 (x64) with an NVIDIA GPU. The same source builds the Windows version.

## Run the download

1. Install the libraries it needs:

   ```bash
   sudo apt install libwebkit2gtk-4.1-0 libgtk-3-0t64 librsvg2-common xdg-utils
   ```

2. Install [PowerShell 7](https://learn.microsoft.com/powershell/scripting/install/installing-powershell-on-linux)
   (`pwsh`). The Code agent and the terminal run their commands in it.
3. Unpack the archive and put llama.cpp's server at `tools/llama.cpp/bin/llama-server` next to `orbem`.
   For an NVIDIA GPU, build [llama.cpp](https://github.com/ggml-org/llama.cpp) with `-DGGML_CUDA=ON`.
4. Put GGUF models in `.cache/gguf` next to `orbem`, or in `~/AI-Models`.
5. Run `./orbem`. Chats and settings are kept in `~/.local/share/com.aicoder.chat`.

On a remote desktop (VNC), start it with `WEBKIT_DISABLE_DMABUF_RENDERER=1 ./orbem`.

## Build it

```bash
sudo apt install build-essential pkg-config libssl-dev libwebkit2gtk-4.1-dev libgtk-3-dev librsvg2-dev
cd app/src-tauri && cargo build --release
```

## Not available on Linux

PC control, dictation, read aloud and live voice depend on Windows. `update.cmd` only updates the Windows app.
