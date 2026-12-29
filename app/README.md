# Orbem desktop app

Orbem runs local models on Windows using Rust and Tauri 2. GGUF inference uses your own model and
`tools\llama.cpp\bin\llama-server.exe` under the configured project folder. The optional Python backend
uses the project's Granite model and adapter. The Windows release contains the app and its UI. Keep your
model files and inference runtime installed separately.

## Update a portable copy

Newer versions update themselves in Settings → About. The steps below are for older copies.

Use PowerShell in the folder containing `orbem.exe`. If your old download has a versioned name, rename it
to `orbem.exe` once so your shortcut can always launch the same file. Close Orbem before updating.

With [GitHub CLI](https://cli.github.com/) signed in to any GitHub account,
download the two updater files once and run the command.

```powershell
gh release download --repo XbinaryzeroX/orbem --pattern "update.*"
.\update.cmd
```

For future releases, run just `.\update.cmd`. Use `.\update.cmd -Check` to check for updates.
From a source checkout the default destination is `app\src-tauri\target\release\orbem.exe`.
To select another copy, use `.\update.cmd -Path "D:\Apps\Orbem\orbem.exe"`.
Each successful upgrade replaces the previous backup. To roll back, close Orbem and copy
`orbem.exe.bak` over `orbem.exe`. The updater only replaces the desktop executable.

## Launch

Release build (no console window):

```powershell
.\app\src-tauri\target\release\orbem.exe
```

Build it (from the project folder; Rust is installed per-user in `%USERPROFILE%\.cargo`):

```powershell
cd app\src-tauri; cargo build --release
```

Development build + console logs: `cargo run` in `app\src-tauri`. Tests: `cargo test` (Rust) and
`.\.venv\Scripts\python.exe -m pytest` (Python, includes `tests/test_serve.py`).

## How it runs your model

```
┌────────────────── orbem.exe (Rust) ───────────────┐        ┌──── python -m aicoder.serve ────┐
│ UI (WebView2: app/ui)                               │ stdin  │ the project's .venv             │
│ commands: chats, send, stop, regenerate, settings   │ JSON → │ aicoder.modeling.load_model     │
│ engine.rs: process, streaming, cancel, status       │ ← JSON │ Granite-4.2-8B, 4-bit NF4, CUDA │
│ db.rs: SQLite chats.db · settings.rs: settings.json │ stdout │ + PEFT adapter, chat template   │
│ markdown.rs: pulldown-cmark + syntect               │        └─────────────────────────────────┘
└─────────────────────────────────────────────────────┘
```

**Disclosed dependency:** inference runs in the project's existing Python runtime (PyTorch 2.10 + CUDA 13,
Transformers 5.26, bitsandbytes 0.50, PEFT 0.22), started and owned by the Rust app as a local child process.
Nothing listens on the network; the two processes talk over stdin/stdout only.

Why not native Rust inference (llama.cpp / Candle)? Your model is stored as bf16 safetensors (17.6 GB), which
doesn't fit in 12 GB of VRAM. Today it runs by quantizing to 4-bit NF4 **in memory at load time**. Native Rust
engines would need a **format conversion** (GGUF for llama.cpp) plus a **lossy re-quantization** to fit
(e.g. Q8_0 ≈ 9 GB, Q4_K_M ≈ 5 GB), and a CUDA build would also need the CUDA toolkit installed. That would be a
different set of weights from the ones you evaluated, so it wasn't done. It can be done later with your approval;
the original files would stay untouched.

What's preserved exactly:
- **Tokenizer and chat template:** the model's own `tokenizer.json` and `chat_template.jinja`, applied by
  `tokenizer.apply_chat_template` with `enable_thinking=False`, the same mode used for training and evaluation.
- **Special tokens and stop conditions:** `eos_token_id` comes from the model's `generation_config` (`<|im_end|>`).
  Special tokens are stripped from the displayed text.
- **Sampling:** temperature 0 means greedy decoding (deterministic, like the benchmarks). Above 0, it samples with
  top-p 0.95 (the model's default).
- **Offline:** `HF_HUB_OFFLINE=1`, so only files already on disk are used.

GPU: everything is placed on `cuda:0` (≈5.6 GB with the adapter). The status panel shows the device PyTorch
actually reports. If the model ever didn't fit, Transformers would report a CPU/disk placement, and the status
would say "mixed: …" instead of `cuda:0`. bitsandbytes 4-bit itself requires a CUDA GPU; without one, loading
fails with a clear message.

## Features

- **Orbem Code, working like a coding agent:**
  - **Task list:** for longer work the model keeps a visible list and is reminded of items it left open.
  - **Questions:** it can ask you to choose, with buttons or your own answer. "Let Orbem decide" skips the question.
  - **Always allow:** approvals can be remembered per folder, for file changes, well-known build and test commands, or one
    exact command. Commands that Auto mode blocks can never be added. Review them in Settings → Permissions & checks.
  - **Checks:** `/check npm test` runs that command after the model changes files in the folder. A failure goes back to the
    model, up to three times. `/check off` removes it.
  - **Finished work:** Orbem Code remembers what it did in each folder. New chats there start with that list, and an edit
    that would put back code an earlier fix replaced is held back once, with the reason for the fix. See, forget or switch
    it off in Settings → Finished work.
  - **Background commands:** servers and watchers keep running while the model works. Stop them on their card; they also end
    when Orbem closes.
  - **Files:** find by pattern, search with regular expressions, rename in one edit. An edit whose only difference is spacing
    still applies, if it matches exactly one place.
  - `/init` writes an `AGENTS.md` for the project.
- **Talk to it while it works** (llama.cpp models): Enter sends a message into the running reply. It stops thinking or writing,
  answers or changes course, then carries on; a running command finishes first. Alt+Enter waits until the reply is done.
  The status line says what it is doing in at most 10 words.
- **Second brain** (off until you turn it on in Settings → Second brain): one folder of Markdown notes, an ordinary
  [Obsidian](https://obsidian.md) vault, that you and your assistants share.
  - Chats, Orbem Code and the PC assistant search it before they answer questions about you, your projects and earlier decisions. They
    add new facts, decisions, ideas ("note this down") and finished coding work, and never change or delete what is there.
  - **Brain map** in the sidebar shows every note as a dot and every link as a line. New notes are linked to the projects and topics they mention.
  - Chats stay out unless you choose **Save to brain** in a chat's menu.
  - It can back itself up to the folder's GitHub repository with [GitHub CLI](https://cli.github.com/), a minute or two after a change. It
    checks before every upload that the repository is private, and stops when something looks like a password, key or card number.
- **PC assistant** (Windows, off until you turn it on in Settings → PC assistant): a small model of its own in a bar that a shortcut
  (Ctrl+Shift+Space) opens over any app while Orbem is running. Type or talk.
  - **Always ready:** Orbem can start with Windows and stay as an icon near the clock when you close the window. The assistant runs by
    itself: the chat model can wait for your first message in a chat, and goes again five minutes after you close the window.
    Right-click the icon to mute the microphone, pause or quit.
  - **Game mode:** while a game fills the screen, Orbem unloads its models, closes the microphone and gives the shortcut back. It returns
    when the game ends, or ten minutes after you leave it. It knows games by their folder, Windows' own list of games and exclusive full
    screen. For any other, use **Pause for a game** in the icon's menu.
  - **The web:** it looks up the weather ([Open-Meteo](https://open-meteo.com)), news (Google News) and anything else (DuckDuckGo), without an
    account. Only your question goes out. The switch is the same as for web search in chats.
  - **Email** (Settings → Email & calendar): several accounts, with an app password (Gmail, iCloud, Yahoo and others) or through Proton's
    Bridge. It lists, searches and reads without marking anything as read. It only writes drafts: you see and can change each one, and
    only your click on **Send** sends it. Passwords are kept in Windows Credential Manager. Outlook and Hotmail don't work yet.
  - **Calendar:** it reads and changes your schedule in [Dayflow](https://github.com/XbinaryzeroX/Dayflow) 1.3 or later, once you allow it in Dayflow's settings.
  - After it has read a web page or an email, it asks before every step that changes something, because such texts can try to mislead it.
  - It finds files and apps by name, says what the PC has, what is running and what fills the drive, opens apps, files and Windows
    settings, clicks and types in apps, sets the volume and remembers facts about you. Bigger jobs go to the big model as a new chat.
  - **Call it by name:** give it a name, such as Ultron, and switch on "Hey <name>". The microphone is then always on while Orbem is
    running, except in game mode. What it hears is turned into words on this PC and dropped unless it starts with the name.
  - **Speech recognition:** much better with Parakeet: put `ggml-parakeet-tdt-0.6b-v3-q8_0.bin` (669 MB, from
    [ggml-org](https://huggingface.co/ggml-org/parakeet-GGUF), MIT) in `tools/whisper.cpp/models`. Without it, the small Whisper model is used.
    Choose and try your microphone in Settings → PC assistant.
  - **Voice:** Normal, or Machine: deep and metallic, with a character to match. It is an effect on a Piper voice, not a copy of anyone.
  - The list of file names is kept in memory only. It reads what is inside files only in folders you add, and never files that look
    like passwords or keys. The model runs on this PC, and what it reads in your files, emails and calendar stays here.
  - It always asks before deleting, sending, buying, installing or running a program, and a "no" ends it. Esc stops it.
  - The model: any small GGUF with tool calling in `.cache/gguf/assistant` in the project folder, with its `mmproj` file beside it for
    pictures. Tested with [Holo 3.1 4B](https://huggingface.co/Hcompany/Holo-3.1-4B) (Apache 2.0,
    [GGUF](https://huggingface.co/mradermacher/Holo-3.1-4B-GGUF), Q4_K_M, about 3 GB of graphics memory). It is a small model and makes mistakes.
- **Persistence mode** (llama.cpp models): **Persist** beside the permission mode. Orbem decides by itself instead of asking you,
  compares its work with your request before it stops, and gets up to 24 extra rounds, each only after the last one got
  something done. When it goes in circles it tries another approach, twice, before it gives up. Your permission mode still
  applies, so Manual keeps asking before edits and commands. Plan mode still waits for you.
- **Loops are stopped** (llama.cpp models): when the model keeps writing the same thoughts, also in slightly other words, in its
  answer, its thinking or a file, Orbem stops it, removes the repeats and has it check something concrete with more varied
  word choice. A line it already wrote before an earlier step isn't shown again. Steps that bring nothing new and failures
  that stay the same count as loops too. After four loops in one reply it stops and tells you what it knows and what it needs.
- **GPU, CPU & RAM** (llama.cpp models, in Settings): run a model on the GPU, the CPU or both, or choose its GPU layers yourself.
  - Limit its GPU memory and RAM, and set CPU threads and priority. A model that needs more RAM than the limit isn't loaded.
  - Bars show what is in use now and what the loaded model takes. **Unload model** gives the memory back. **Reset** returns to
    automatic.
  - On Windows, Automatic can't see GPU memory used by other apps. Set a GPU limit if you run games or other models beside it.
- **Get models** (in Settings and the model menu): paste a Hugging Face link and choose a size. Orbem says whether it should fit
  your computer, continues interrupted downloads and checks every file. A link without GGUF files shows pages that have them.
- **Limits for each model:** in Settings → Model & effort, choose **This model** to give it its own token limits, tool limits and temperature.
- **Recovers from model mistakes** (llama.cpp models): after a broken tool call or an empty reply, Orbem tells the model what was
  wrong and lets it try again, up to three times in a row.
- **Updates:** Settings → About finds and installs new versions through GitHub CLI and keeps the old one as `.bak`. On Ubuntu, close
  Orbem and open it again afterwards. Switch off **Look for updates** to stop the check at startup.
- **In every chat:** `@` attaches a file from the chat's folder, and **Branch**
  continues from an earlier reply in a new chat (a Code chat without a project gets a copy of its files).
- **Look: "Mono glass".** The UI is black and white only. The window is transparent, and Windows 11's **Acrylic**
  material shows your desktop through it, blurred.
  - Every panel is frosted glass that **reflects light**: one light source follows the pointer and glides
    smoothly. Each glass surface shows a soft sheen there, and its 1px edge glints where the light hits it. When
    the pointer leaves, the light rests overhead.
  - Code highlighting is greyscale. Wallpaper colours can still show through the glass; raise the tint or pick
    **Solid** for pure black or white.
  - Settings → Appearance switches between **Glass** (Acrylic), **Mica** (wallpaper tint) and **Solid**, and sets
    the glass tint from 15% to 90%.
- **Title strip** (custom, the window is frameless):
  - Chat-list toggle and **back/forward** through chats and pages (also Alt+←/→ and the mouse's side buttons).
  - Working **File / Edit / View / Help** menus. Moving across them while one is open switches menus.
  - A **Chat | Build** switch: Build opens the terminal and the browser around the conversation.
  - Model status, a side panel button (Ctrl+Alt+B), and minimize, maximize/restore and close. Drag the strip to move
    the window; double-click it to maximize.
- **Sidebar** (left): New chat, Projects, Assistants, Companions, Plugins & skills, Code review and More, then your
  pinned and recent chats. Point at the chats to filter them. At the bottom, your profile and a ring showing how full
  this chat's context window is (click it for usage). Ctrl+B shrinks it to icons.
- **Side panel** (right): a tab for each thing you open. **+** opens another; it can cover the chat or hide.
  - **Changes:** the git diff of the chat's folder (uncommitted, or the last commit), updated while Orbem edits files.
  - **Terminal**, **Browser** and **Canvas**. Orbem Chat has no folder, so it only offers the last two.
- **Plugins & skills:** a **Plugins** tab with all 316 Claude Code marketplace plugins by category.
  - The ones already on this PC install with **+**. The others say "Get in Claude Code".
  - It has search, Public and Personal views, an Installed list and a details view.
  - A **Skills** tab lets you create your own skills. They're saved as `SKILL.md` and can be used as
    `/personal:<name>`.
- **Assistants:** your own assistants (like GPTs), each with an emoji, instructions and conversation starters. Each
  opens its own chat home.
- **Code Review:** pick a git repository and review its uncommitted changes or last commit. The diff, up to 120k
  characters, is attached to a new review chat. Git is only read, never changed.
- **Sidebar pins:** pin Customize, Assistants, Code Review, Archived or Usage. Unpinned items go under **More**.
- **Usage popover** (gauge icon next to your profile): tokens and replies today and over the last 7 days, GPU
  time and average speed. There are no limits; everything runs on your GPU.
- **Toasts** for confirmations and errors. Empty pages have friendly explanations and an action button.

- **Sidebar:** New chat (Ctrl+N), Search (Ctrl+K, across every message), Projects, Archived, Pinned, Recents and
  your profile. It collapses with Ctrl+B. Each chat's **⋯** menu (or right-click) has Pin, Rename, Move to
  project, Export as Markdown (saved to Downloads), Archive and Delete.
- **Home:** a "Good afternoon, *name*" greeting, a project picker, the model menu and recent-chat cards.
- **Model menu:** Base or My adapter (reloads the model), **Effort** and **Context window**.
  - **Effort:** Low (no thinking, up to 512 tokens, brief), Medium (the model as trained and tested), High
    (Granite's thinking mode, up to 2k tokens) and Max (thinking, up to 4k tokens, double-checks). The reasoning
    streams into a collapsible "Thought process" section.
  - **Context window:** a meter in the message box shows tokens used after the last reply against the window
    size. Sizes are 4K, 8K, 16K or 24K; 24K may run out of memory on 12 GB.
- **Plugins (Claude Code format, read from .md files):** Settings → Plugins lists the plugins found in
  `~/.claude/plugins` (Claude Code's official marketplace: 57), the app's plugins folder and any folder you add.
  - Turned on, a plugin's **commands** (`commands/*.md`) work as `/plugin:command args`, expanding
    `$ARGUMENTS` and `$1…$9`.
  - Its **skills** (`skills/*/SKILL.md`) and **agents** (`agents/*.md`) attach their instructions to a message.
    Pick them from the `/` menu or **+**.
  - MCP servers (connectors) and hooks need tool calling, which this local setup doesn't have. They're labelled
    "not supported".
- **Projects:** a name, instructions and an optional **folder** whose `CLAUDE.md` and `AGENTS.md` are read at
  every message and added to the system prompt.
- **Companions and live voice:** Nova, Byte, Sage and Ember each have their own look, personality and voice. Click a face to
  hear it, **Talk** to speak with it, and start talking to interrupt. whisper.cpp listens and Piper speaks, both on the CPU,
  so the graphics card stays free. If the files are missing, **Get voices** on the Companions page downloads them (258 MB,
  Windows). The voices come from [LibriTTS-R](http://www.openslr.org/141/) (CC BY 4.0) through
  [piper-voices](https://huggingface.co/rhasspy/piper-voices). See the [licences of the speech tools](../tools/THIRD-PARTY-NOTICES.md).
- **Messages:** Copy, Edit and resend (↑ in an empty box edits your last message), 👍/👎 (saved for future
  preference training), Read aloud (Windows voices), Regenerate and stats. Files (code, text, .md) can be
  attached or dragged in.
- **Terminal** (Ctrl+`): PowerShell in the side panel. It starts in the folder of the chat you are in and stays there once
  you use it. The working folder persists (`cd` works), output streams, and you can **Stop**, Clear and **Add output to
  chat**.
  - Shell code blocks in replies get **▶ Run in terminal**. One-liners are put in the prompt for you to press
    Enter; scripts ask for confirmation first. The model never runs anything by itself.
- **Browser** (Ctrl+Shift+B): a real web view in the side panel, with back, forward, reload, address and search
  (DuckDuckGo), and **Add to chat**, which attaches the page's text, fetched without your cookies.
  - It has no app permissions: a page calling the app's commands gets "not allowed by ACL" (tested with
    `terminal_run`).
- **Settings page:** Profile, Personalization (custom instructions and response style, sent as a system prompt
  only when set), Model, Plugins, Appearance (dark, light or system theme, font size, Enter to send), Keyboard
  shortcuts, Data controls (export all as JSON, archive all, delete all), Archived chats, Usage stats and About.
- **Markdown:** tables and lists render, and code blocks get syntax highlighting and a **Copy** button. The
  model's raw HTML is escaped, images aren't loaded, and links aren't opened.
- **Storage:** SQLite at `%APPDATA%\com.aicoder.chat\chats.db`. Settings are in `settings.json` in the same folder.
- **Status indicator:** shows what's loaded, the inference device, GPU memory, load time and errors (with the
  inference log tail). The full log is `%APPDATA%\com.aicoder.chat\inference.log`.
- **Context handling:** if a conversation is longer than *context size − max output*, the oldest turns are left
  out, and the reply notes how many.

## Verified on this PC (2026-12-06, RTX 3060 12 GB)

With the real model (Granite-4.2-8B + pilot-short-001, 4-bit, `cuda:0`):

| Check | Result |
|---|---|
| Launch, load | ready in about 15 s from launch (model load 9–10 s), 5.57 GB VRAM, device `cuda:0 (NVIDIA GeForce RTX 3060)` |
| Coding question, streamed | Rust Fibonacci answer streamed with a highlighted code block, 106 tokens at 10.3 tok/s |
| Stop | button stopped a long answer at 73 tokens; Esc stopped a regenerated one at 51 tokens; partial replies saved |
| Stop latency (sidecar test) | 48 ms from cancel to done, mid-way through a 484-token answer |
| Regenerate | replaced the last reply |
| Rename, new chat, delete | all persisted |
| Restart | closed the app, rebuilt, relaunched: the renamed chat reopened with all messages, *stopped* tags and stats |
| History after restart | follow-up "the function from earlier" used the restored conversation |
| Copy | code-block Copy put the exact code on the clipboard |
| Settings | invalid value rejected with a message; valid value saved to settings.json and survived the restart |
| Load error | a nonexistent model folder showed a red status with the reason; restoring it reloaded the model |
| Shutdown | closing the window ended the inference process and freed the GPU (back to about 1.1 GB, the desktop) |
| Model files | safetensors/config/tokenizer timestamps unchanged (download and training times) |
| Non-ASCII | Japanese output and `→` stream correctly (UTF-8 end to end) |

Not verified: behaviour on another PC or GPU, and very long conversations near the 8k context limit.

## Known limits

- **Speed:** about 10–11 tok/s with the adapter, versus about 23 tok/s for the base model alone. The LoRA isn't
  merged, because merging into 4-bit weights would be another lossy step. Turning the adapter off in Settings
  roughly doubles the speed.
- **Quality:** the adapter scored lower than the base model on the benchmarks (`docs/reports/pilot-short.md`).
  The app runs whichever one you choose.
- **One reply at a time:** a single model instance serves one generation at a time.
- **Crash cleanup:** if the app crashes, the inference process sees its input pipe close, stops generating and
  exits on its own.

## Your data (chats, account, projects) and development

Orbem keeps everything personal **outside this repository**, so it is never part of a GitHub upload:

| What | Where |
|---|---|
| Chats, profile/account, settings, plugins, model log | `%APPDATA%\com.aicoder.chat\` (`chats.db`, `settings.json`, …) |
| The app window's browser data | `%LOCALAPPDATA%\com.aicoder.chat\` |
| Projects the agent builds | `Documents\Orbem Projects\` |

Orbem reopens on the page and chat you had open (Settings → General → "When the app starts").
The repository's `.gitignore` also blocks copies of these files (`*.db`, `settings.json`, logs) and the large
downloads (`tools/llama.cpp/bin`, generated training data).

**Working on Orbem never touches your real data:** a development build (`cargo run`) uses its own profile
(`%APPDATA%\com.aicoder.chat-dev`, `Documents\Orbem Projects (dev)`), and any build started with
`ORBEM_PROFILE=<name>` uses `com.aicoder.chat-<name>`. The window title then shows the profile, e.g. "Orbem (dev)".
Automated tests (`cargo test`) only use temporary folders and in-memory databases.
