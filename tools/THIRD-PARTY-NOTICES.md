# Third-party tools in this folder

These programs were made by others and come with their own licences. The full texts are in [licenses/](licenses/).
The files are the official Windows builds, unchanged. Orbem runs them as separate programs.

## Piper 2023.11.14-2 (speaks)

In `piper/bin/` and `piper/dl/piper_windows_amd64.zip`, from [rhasspy/piper](https://github.com/rhasspy/piper/releases/tag/2023.11.14-2).

| Part | Licence | Text |
|---|---|---|
| Piper | MIT, © 2022 Michael Hansen | [piper-MIT.txt](licenses/piper-MIT.txt) |
| piper-phonemize | MIT, © 2023 Michael Hansen | [piper-phonemize-MIT.txt](licenses/piper-phonemize-MIT.txt) |
| eSpeak NG and `espeak-ng-data` | GPL 3.0 or later | [espeak-ng-GPL-3.0.txt](licenses/espeak-ng-GPL-3.0.txt), with parts under [Apache 2.0](licenses/espeak-ng-Apache-2.0.txt), [BSD 2-Clause](licenses/espeak-ng-BSD-2-Clause.txt) and the [Unicode data terms](licenses/espeak-ng-Unicode-data.txt) |
| ONNX Runtime 1.14.1 | MIT, © Microsoft Corporation | [onnxruntime-MIT.txt](licenses/onnxruntime-MIT.txt), [its third-party notices](licenses/onnxruntime-ThirdPartyNotices.txt) |
| libtashkeel model | MIT, © 2023 Musharraf | [libtashkeel-MIT.txt](licenses/libtashkeel-MIT.txt) |
| spdlog, fmt, JSON for Modern C++ | MIT | [spdlog](licenses/spdlog-MIT.txt), [fmt](licenses/fmt-MIT.txt), [json](licenses/nlohmann-json-MIT.txt) |

**Source code for the GPL part.** Piper's build uses eSpeak NG at commit
[`0f65aa3`](https://github.com/rhasspy/espeak-ng/tree/0f65aa301e0d6bae5e172cc74197d32a6182200f)
([download](https://github.com/rhasspy/espeak-ng/archive/0f65aa301e0d6bae5e172cc74197d32a6182200f.zip)). The source of the programs that
use it is at [piper 2023.11.14-2](https://github.com/rhasspy/piper/tree/2023.11.14-2) and
[piper-phonemize](https://github.com/rhasspy/piper-phonemize).

## whisper.cpp b5130 (listens)

In `whisper.cpp/bin/` and `whisper.cpp/dl/whisper-bin-x64.zip`, from [ggml-org/whisper.cpp](https://github.com/ggml-org/whisper.cpp/releases/tag/b5130).

| Part | Licence | Text |
|---|---|---|
| whisper.cpp, ggml and llama.cpp | MIT, © 2023-2026 The ggml authors | [whisper.cpp-MIT.txt](licenses/whisper.cpp-MIT.txt) |
| SDL 2.28.5 | Zlib, © 1997-2023 Sam Lantinga | [SDL2-Zlib.txt](licenses/SDL2-Zlib.txt) |
| cpp-httplib, JSON for Modern C++ | MIT | [cpp-httplib](licenses/cpp-httplib-MIT.txt), [json](licenses/nlohmann-json-MIT.txt) |
| miniaudio, stb_vorbis | public domain | no text needed |

## Voice: en_US-lessac-medium

In `piper/voices/`, from [piper-voices](https://huggingface.co/rhasspy/piper-voices/tree/main/en/en_US/lessac/medium). Its
[model card](https://huggingface.co/rhasspy/piper-voices/blob/main/en/en_US/lessac/medium/MODEL_CARD) says it was trained on the Lessac
recordings for the Blizzard Challenge 2013. Their [licence](https://www.cstr.ed.ac.uk/projects/blizzard/2013/lessac_blizzard2013/license.html)
allows research use only. Read it before you use or share this voice for anything else.

The companions' own voices are not in this repository. Orbem downloads them: [LibriTTS-R](http://www.openslr.org/141/), CC BY 4.0,
through [piper-voices](https://huggingface.co/rhasspy/piper-voices).
