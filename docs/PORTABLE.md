# Running a portable release

1. Extract the entire ZIP into a normal writable folder. Keep `wispr-broke.exe`,
   `wispr-broke-stt-worker.exe`, and `wispr-broke.ico` together.
2. Use Windows 10/11 x64 with an AVX2-capable CPU and the Microsoft Edge WebView2
   Runtime. This release does not support ARM64 or CPUs without AVX2.
3. Run `wispr-broke.exe --settings`, or open Settings from its tray icon.
4. No model weights are included. On first launch, download Parakeet Unified English 0.6B (Q8_0) for speech and optionally wisprbroke-Qwen3-0.6B for cleanup. Choose alternatives in **Models**.
5. For cleanup, open **Models > Cleanup** and choose **Download CPU** or **Download GPU** (Vulkan). You can also browse for an existing llama-server.exe.
6. Settings save automatically. Shortcuts work while Settings is open except
   while you record a new binding.

| Default shortcut | Action |
| --- | --- |
| Ctrl+Space | Dictate |
| Ctrl+Shift+Space | Dictate and clean |
| Ctrl+Alt+Space | Clean selected text, or the whole field if nothing is selected |
| Escape | Cancel |

Tap to toggle or hold for at least 300 ms. After successful insertion, your
previous clipboard is preserved. If the app cannot confirm insertion, paste
the result manually from the clipboard. Check the target first to avoid duplicates.

Portable refers to the extracted program files. Settings, models, logs, and retained
recordings are stored under `%LOCALAPPDATA%\WisprBroke`. The default history limit
is five recordings; set it to zero in Advanced to disable retention.

The app is unsigned unless the release notes explicitly state otherwise. Verify
the download source and published SHA-256 checksums. Do not disable Windows security
protections to run an unexpected or untrusted executable.

No Node.js server is required. If Settings tries to reach localhost:1420, the wrong
development build was packaged. Report the release version and use the normal
embedded-assets build.

See README.md, THIRD_PARTY_NOTICES.md, and the included dependency-license inventory.
Full project documentation and source: https://github.com/anmxlr/wispr-broke
