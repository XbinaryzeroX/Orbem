# Orbem on Ubuntu

Built and tested on Ubuntu 24.04 (x64) with an NVIDIA GPU. The same source builds the Windows version.

## Run the download

1. Install the libraries it needs:

   ```bash
   sudo apt install libwebkit2gtk-4.1-0 libgtk-3-0t64 librsvg2-common xdg-utils \
     xdotool at-spi2-core python3-gi gir1.2-atspi-2.0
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

## PC control

It works on X11 desktops (not Wayland), with the same safety rules as on Windows. Orbem reads buttons and fields through
AT-SPI, the Linux accessibility service. Apps that were open before PC control was first used may need to be reopened.
If an app doesn't say what is in its window, Orbem asks before every click and before typing there, also in Bypass mode.

To test it, use a spare X server, because it moves the real mouse: see `live_pc` in `src-tauri/src/pc_linux.rs`.

## Not available on Linux

Dictation, read aloud, live voice and the PC assistant ("Hey …") depend on Windows. `update.cmd` only updates the
Windows app; use Settings → About instead.
