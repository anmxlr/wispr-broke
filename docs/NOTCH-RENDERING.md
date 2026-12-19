# Native notch rendering

The notch keeps its borderless black surface and white content. The UI thread
uses a premultiplied BGRA Direct2D DC render target and DirectWrite text layouts.
Grayscale antialiasing suits the transparent layered window; layouts retain
fractional glyph positions, shaping, and font fallback. See Microsoft's
[DC rendering guide](https://learn.microsoft.com/en-us/windows/win32/direct2d/direct2d-and-gdi-interoperation-overview)
and [alpha-mode guidance](https://learn.microsoft.com/en-us/windows/win32/direct2d/supported-pixel-formats-and-alpha-modes).

The DC target renders into a reusable bitmap, then UpdateLayeredWindow presents
one completed frame. Formats, labels, and the current transcript layout are cached.
Layout rebuilding happens when text or scale changes, rather than on every
animation frame. A failed target is discarded and recreated on the next frame.

## Motion and scheduling

A dedicated high-resolution waitable timer posts frame messages to the UI thread.
It uses the active monitor rate, accepting the DWM fractional rate when compatible,
and caps work at 240 Hz. Older Windows versions fall back to a standard waitable
timer. It does not request a system-wide timer-resolution change.

Only one frame can be pending. A busy UI skips obsolete frames and uses the latest
transcript and meter targets. Painting stays on the UI thread. Waveform easing uses
elapsed time, so movement speed remains consistent at different refresh rates.
Scrolling uses fractional positions while preserving the pauses between readable
sections. The clock parks when the overlay is hidden or listening content settles.

## Verification

In PowerShell from the app repository:

```powershell
cargo test --locked notch::
cargo test --locked notch::tests::render_design_samples -- --ignored
cargo test --locked notch::tests::benchmark_renderer -- --ignored --nocapture
cargo test --locked notch::animation::timing_benchmark::benchmark_frame_delivery -- --ignored --nocapture
```

Preview BMPs appear under .artifacts/notch at 100%, 125%, 150%, and 200% scale.
They use synthetic text and do not record audio or display an overlay. The timing
benchmark uses its own hidden test window and measures message delivery at 60 and
144 Hz. Regular tests verify opacity, Unicode layout reuse, fractional rasterization,
frame-rate-independent motion, and bounded frame queuing.

Render-only timings exclude desktop composition and speech inference. Record the
build profile, DPI, hardware, and system load when comparing measurements. Timing
benchmarks report distributions and intentionally do not enforce a machine-specific
millisecond threshold in CI.
