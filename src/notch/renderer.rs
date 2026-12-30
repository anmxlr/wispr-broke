use super::{MUTED, Phase, Preview, Scroll, WHITE};
use anyhow::{Result, ensure};
use std::time::{Duration, Instant};
use std::{collections::HashMap, mem::size_of, ptr, slice};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{
            Direct2D::{Common::*, *},
            DirectWrite::*,
            Dxgi::Common::*,
            Gdi::*,
        },
        UI::WindowsAndMessaging::*,
    },
    core::w,
};

fn gray(shade: u8) -> D2D1_COLOR_F {
    let value = f32::from(shade) / 255.0;
    D2D1_COLOR_F {
        r: value,
        g: value,
        b: value,
        a: 1.0,
    }
}

struct Label {
    text: String,
    key: (i32, bool, u32, u32, u32, u32),
    layout: IDWriteTextLayout,
}

const FADE: Duration = Duration::from_millis(70);

struct WordFade {
    index: usize,
    start: Instant,
    brush: ID2D1SolidColorBrush,
    pending: bool,
    x: f32,
}

fn word_starts(source: &Preview) -> Vec<usize> {
    let mut starts = Vec::new();
    let mut space = true;
    let mut offset = 0;
    for ch in source.settled.chars().chain(source.pending.chars()) {
        if space && !ch.is_whitespace() {
            starts.push(offset);
        }
        space = ch.is_whitespace();
        offset += ch.len_utf16();
    }
    starts
}

fn fade_progress(start: Instant, now: Instant) -> f32 {
    let t = (now.saturating_duration_since(start).as_secs_f32() / FADE.as_secs_f32()).min(1.0);
    t * t * (3.0 - 2.0 * t)
}

struct Transcript {
    words: usize,
    fades: Vec<WordFade>,
    source: Preview,
    scale: u32,
    layout: IDWriteTextLayout,
    width: f32,
    settled_width: f32,
}

// Render-target resources are dropped before the bound GDI surface.
pub(super) struct Canvas {
    target: ID2D1DCRenderTarget,
    ink: ID2D1SolidColorBrush,
    pending: ID2D1SolidColorBrush,
    write: IDWriteFactory,
    pub(super) fonts: HashMap<(i32, bool, u32), IDWriteTextFormat>,
    labels: Vec<Label>,
    transcript: Option<Transcript>,
    painting: bool,
    error: Option<anyhow::Error>,
    fade: Option<(i32, i32, i32, bool, bool)>,
    pub(super) size: SIZE,
    surface: BitmapSurface,
}

impl Canvas {
    pub(super) fn new(size: SIZE) -> Result<Self> {
        let surface = BitmapSurface::new(size)?;
        unsafe {
            let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let target = factory.CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                usage: D2D1_RENDER_TARGET_USAGE_NONE,
                minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
            })?;
            target.BindDC(
                surface.dc,
                &RECT {
                    left: 0,
                    top: 0,
                    right: size.cx,
                    bottom: size.cy,
                },
            )?;
            target.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            // Grayscale is appropriate for a transparent layered window: no RGB fringes.
            target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let ink = target.CreateSolidColorBrush(&gray(255), None)?;
            let pending = target.CreateSolidColorBrush(&gray(154), None)?;
            let write = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            Ok(Self {
                target,
                ink,
                pending,
                write,
                fonts: HashMap::new(),
                labels: Vec::new(),
                transcript: None,
                painting: false,
                error: None,
                fade: None,
                size,
                surface,
            })
        }
    }

    fn ensure_drawing(&mut self) {
        if !self.painting {
            unsafe {
                self.target.BeginDraw();
                self.target.Clear(None);
            }
            self.painting = true;
            self.fade = None;
        }
    }

    pub(super) fn begin_frame(&mut self, scale: f32) {
        self.begin_pill(
            scale,
            [
                0.0,
                0.0,
                self.size.cx as f32 / scale,
                self.size.cy as f32 / scale,
            ],
        );
    }

    pub(super) fn begin_pill(&mut self, scale: f32, bounds: [f32; 4]) {
        if self.painting
            && let Err(error) = self.finish()
        {
            self.error = Some(error);
        }
        self.ensure_drawing();
        // Only the pill fades. Restore the shared brush before drawing text or bars.
        let opacity = 1.0 - f32::from(super::TRANSPARENCY.get()) / 100.0;
        unsafe { self.ink.SetOpacity(opacity) };
        self.rounded(bounds, bounds[3] * 0.5, 0, scale);
        unsafe { self.ink.SetOpacity(1.0) };
    }

    pub(super) fn rounded(
        &mut self,
        [x, y, width, height]: [f32; 4],
        radius: f32,
        shade: u8,
        scale: f32,
    ) {
        self.ensure_drawing();
        unsafe {
            self.ink.SetColor(&gray(shade));
            self.target.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: x * scale,
                        top: y * scale,
                        right: (x + width) * scale,
                        bottom: (y + height) * scale,
                    },
                    radiusX: radius * scale,
                    radiusY: radius * scale,
                },
                &self.ink,
            );
        }
    }

    fn format(&mut self, size: i32, bold: bool, scale: f32) -> Result<IDWriteTextFormat> {
        let key = (size, bold, scale.to_bits());
        if let Some(format) = self.fonts.get(&key) {
            return Ok(format.clone());
        }
        unsafe {
            let format = self.write.CreateTextFormat(
                w!("Segoe UI"),
                None,
                if bold {
                    DWRITE_FONT_WEIGHT_SEMI_BOLD
                } else {
                    DWRITE_FONT_WEIGHT_NORMAL
                },
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                (size as f32 * scale).round(),
                w!(""),
            )?;
            format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            self.fonts.insert(key, format.clone());
            Ok(format)
        }
    }

    pub(super) fn text(
        &mut self,
        text: &str,
        bounds: [f32; 4],
        style: (i32, bool, COLORREF, DRAW_TEXT_FORMAT),
        scale: f32,
    ) {
        if let Err(error) = self.draw_label(text, bounds, style, scale) {
            self.error = Some(error);
        }
    }

    fn draw_label(
        &mut self,
        text: &str,
        bounds: [f32; 4],
        (size, bold, color, align): (i32, bool, COLORREF, DRAW_TEXT_FORMAT),
        scale: f32,
    ) -> Result<()> {
        if text.is_empty() || bounds[2] <= bounds[0] {
            return Ok(());
        }
        self.ensure_drawing();
        let [left, top, right, bottom] = bounds.map(|v| v * scale);
        let key = (
            size,
            bold,
            scale.to_bits(),
            (right - left).to_bits(),
            (bottom - top).to_bits(),
            align.0,
        );
        let layout = if let Some(label) = self
            .labels
            .iter()
            .find(|label| label.text == text && label.key == key)
        {
            label.layout.clone()
        } else {
            let format = self.format(size, bold, scale)?;
            let units: Vec<_> = text
                .encode_utf16()
                .map(|unit| {
                    if matches!(unit, 9 | 10 | 13) {
                        32
                    } else {
                        unit
                    }
                })
                .collect();
            let layout = unsafe {
                let layout =
                    self.write
                        .CreateTextLayout(&units, &format, right - left, bottom - top)?;
                layout.SetTextAlignment(if align == DT_CENTER {
                    DWRITE_TEXT_ALIGNMENT_CENTER
                } else if align == DT_RIGHT {
                    DWRITE_TEXT_ALIGNMENT_TRAILING
                } else {
                    DWRITE_TEXT_ALIGNMENT_LEADING
                })?;
                let ellipsis = self.write.CreateEllipsisTrimmingSign(&format)?;
                layout.SetTrimming(
                    &DWRITE_TRIMMING {
                        granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                        ..Default::default()
                    },
                    &ellipsis,
                )?;
                layout
            };
            if self.labels.len() == 8 {
                self.labels.remove(0);
            }
            self.labels.push(Label {
                text: text.into(),
                key,
                layout: layout.clone(),
            });
            layout
        };
        unsafe {
            self.ink.SetColor(&gray((color.0 & 255) as u8));
            self.target.DrawTextLayout(
                D2D_POINT_2F { x: left, y: top },
                &layout,
                &self.ink,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
            );
        }
        Ok(())
    }

    #[cfg(test)]
    pub(super) fn settle_words(&mut self) {
        if let Some(preview) = &mut self.transcript {
            for word in &mut preview.fades {
                word.start -= Duration::from_secs(1);
            }
        }
    }

    pub(super) fn preview(
        &mut self,
        preview: &Preview,
        edges: [f32; 2],
        phase: Phase,
        scale: f32,
        scroll: &mut Scroll,
    ) {
        if let Err(error) = self.draw_preview(preview, edges, phase, scale, scroll, Instant::now())
        {
            self.error = Some(error);
        }
    }

    fn draw_preview(
        &mut self,
        source: &Preview,
        [start, end]: [f32; 2],
        phase: Phase,
        scale: f32,
        scroll: &mut Scroll,
        now: Instant,
    ) -> Result<()> {
        let (left, right) = (start * scale, end * scale);
        if left >= right {
            return Ok(());
        }
        self.ensure_drawing();
        if self
            .transcript
            .as_ref()
            .is_none_or(|cached| cached.source != *source || cached.scale != scale.to_bits())
        {
            let mut units: Vec<_> = source.settled.encode_utf16().collect();
            let boundary = units.len();
            units.extend(source.pending.encode_utf16());
            for unit in &mut units {
                *unit = match *unit {
                    10 => '\u{21b5}' as u16,
                    9 | 13 => b' ' as u16,
                    other => other,
                };
            }
            let format = self.format(20, false, scale)?;
            let layout = unsafe {
                self.write
                    .CreateTextLayout(&units, &format, 1_000_000.0, self.size.cy as f32)?
            };
            let mut metrics = DWRITE_TEXT_METRICS::default();
            unsafe {
                layout.GetMetrics(&mut metrics)?;
            }
            let width = metrics.widthIncludingTrailingWhitespace;
            let position = |index: usize| -> Result<f32> {
                if index == 0 {
                    return Ok(0.0);
                }
                if index >= units.len() {
                    return Ok(width);
                }
                let (mut x, mut y) = (0.0, 0.0);
                let mut hit = DWRITE_HIT_TEST_METRICS::default();
                unsafe {
                    layout.HitTestTextPosition(index as u32, false, &mut x, &mut y, &mut hit)?;
                }
                Ok(x)
            };
            let settled_width = position(boundary)?;
            if boundary < units.len() {
                unsafe {
                    layout.SetDrawingEffect(
                        &self.pending,
                        DWRITE_TEXT_RANGE {
                            startPosition: boundary as u32,
                            length: (units.len() - boundary) as u32,
                        },
                    )?;
                }
            }
            let mut fades = Vec::new();
            let starts = word_starts(source);
            if phase == Phase::Listening {
                let previous = self.transcript.as_ref();
                let old_count = previous.map_or(0, |t| t.words);
                // Limit brush allocations on very long first results and snippet expansions.
                let tail = starts.len().saturating_sub(12);
                let added = starts.len().saturating_sub(old_count.max(tail));
                let latest = previous
                    .and_then(|t| t.fades.last())
                    .map_or(now, |f| f.start.max(now));
                let budget = 0.08 - latest.duration_since(now).as_secs_f32().min(0.08);
                // Spread a burst over at most 80 ms. Never restart a fade when
                // recognition revises a word or promotes pending text to settled.
                let step = (budget / added.saturating_sub(1).max(1) as f32).min(0.024);
                let first = previous
                    .and_then(|t| t.fades.first())
                    .map_or(old_count, |f| f.index);
                for (index, &start) in starts.iter().enumerate().skip(first.max(tail)) {
                    let at = if index < old_count {
                        let Some(old) =
                            previous.and_then(|t| t.fades.iter().find(|f| f.index == index))
                        else {
                            continue;
                        };
                        if now.saturating_duration_since(old.start) >= FADE {
                            continue;
                        }
                        old.start
                    } else {
                        latest
                            + Duration::from_secs_f32(step * (index - old_count.max(tail)) as f32)
                    };
                    let end = starts.get(index + 1).copied().unwrap_or(units.len());
                    let brush = unsafe { self.target.CreateSolidColorBrush(&gray(255), None)? };
                    unsafe {
                        layout.SetDrawingEffect(
                            &brush,
                            DWRITE_TEXT_RANGE {
                                startPosition: start as u32,
                                length: (end - start) as u32,
                            },
                        )?;
                    }
                    fades.push(WordFade {
                        index,
                        start: at,
                        brush,
                        pending: start >= boundary,
                        x: position(start)?,
                    });
                }
            }
            self.transcript = Some(Transcript {
                words: starts.len(),
                fades,
                source: source.clone(),
                scale: scale.to_bits(),
                layout,
                width,
                settled_width,
            });
        }
        let cached = self
            .transcript
            .as_ref()
            .expect("prepared transcript layout");
        let max = right - left;
        scroll.revealing = phase == Phase::Listening
            && cached
                .fades
                .iter()
                .any(|f| now.saturating_duration_since(f.start) < FADE);
        if phase == Phase::Cleaning {
            scroll.retarget((cached.settled_width - max * 0.72).max(0.0));
        } else if scroll.opening.is_none() {
            // Avoid scrolling through empty space ahead of words still waiting to appear.
            let visible = if scroll.revealing {
                cached
                    .fades
                    .iter()
                    .find(|f| f.start > now)
                    .map_or(cached.width, |f| f.x)
            } else {
                cached.width
            };
            scroll.track_text(visible, max);
        }
        let offset = scroll.follow();
        let (primary, secondary) = match phase {
            Phase::Cleaning => (WHITE, COLORREF(0x858585)),
            Phase::Working => (MUTED, COLORREF(0x858585)),
            _ => (WHITE, COLORREF(0xcccccc)),
        };
        unsafe {
            let alpha = scroll.opening.map_or(1.0, |start| {
                let t = (start.elapsed().as_secs_f32() / FADE.as_secs_f32()).min(1.0);
                t * t * (3.0 - 2.0 * t)
            });
            self.ink
                .SetColor(&gray(((primary.0 & 255) as f32 * alpha) as u8));
            self.pending
                .SetColor(&gray(((secondary.0 & 255) as f32 * alpha) as u8));
            for word in &cached.fades {
                let color = if word.pending { secondary } else { primary };
                let opacity = if scroll.revealing {
                    fade_progress(word.start, now)
                } else {
                    1.0
                };
                word.brush
                    .SetColor(&gray(((color.0 & 255) as f32 * alpha) as u8));
                word.brush.SetOpacity(opacity);
            }
            self.target.PushAxisAlignedClip(
                &D2D_RECT_F {
                    left,
                    top: 0.0,
                    right,
                    bottom: self.size.cy as f32,
                },
                D2D1_ANTIALIAS_MODE_ALIASED,
            );
            self.target.DrawTextLayout(
                D2D_POINT_2F {
                    x: left - offset,
                    y: 0.0,
                },
                &cached.layout,
                &self.ink,
                D2D1_DRAW_TEXT_OPTIONS_NONE,
            );
            self.target.PopAxisAlignedClip();
        }
        let fade_left = offset > 0.0;
        let fade_right = cached.width - offset > max;
        self.fade = (fade_left || fade_right).then_some((
            left.round() as i32,
            right.round() as i32,
            (8.0 * scale).round() as i32,
            fade_left,
            fade_right,
        ));
        Ok(())
    }

    pub(super) fn finish(&mut self) -> Result<()> {
        if self.painting {
            self.painting = false;
            unsafe {
                self.target.EndDraw(None, None)?;
                let _ = GdiFlush();
            }
            if let Some((left, right, fade, fade_left, fade_right)) = self.fade.take() {
                let width = self.size.cx;
                let height = self.size.cy;
                let pixels = self.surface.pixels();
                for y in 0..height {
                    for distance in 0..fade.min(right - left) {
                        let coverage = distance as u32 * 255 / fade as u32;
                        for x in [
                            fade_left.then_some(left + distance),
                            fade_right.then_some(right - 1 - distance),
                        ]
                        .into_iter()
                        .flatten()
                        {
                            let pixel = &mut pixels[(y * width + x) as usize];
                            let red = ((*pixel >> 16) & 255) * coverage / 255;
                            let green = ((*pixel >> 8) & 255) * coverage / 255;
                            let blue = (*pixel & 255) * coverage / 255;
                            *pixel = (*pixel & 0xff00_0000) | (red << 16) | (green << 8) | blue;
                        }
                    }
                }
            }
        }
        if let Some(error) = self.error.take() {
            return Err(error);
        }
        Ok(())
    }

    #[cfg(test)]
    pub(super) fn pixels(&mut self) -> &mut [u32] {
        self.surface.pixels()
    }

    pub(super) fn present(&mut self, window: HWND, position: POINT) -> Result<()> {
        self.finish()?;
        unsafe {
            UpdateLayeredWindow(
                window,
                None,
                Some(&position),
                Some(&self.size),
                self.surface.dc,
                Some(&POINT::default()),
                COLORREF(0),
                Some(&BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    BlendFlags: 0,
                    SourceConstantAlpha: 255,
                    AlphaFormat: AC_SRC_ALPHA as u8,
                }),
                ULW_ALPHA,
            )?;
        }
        Ok(())
    }
}

struct BitmapSurface {
    dc: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    bits: *mut u32,
    size: SIZE,
}
impl BitmapSurface {
    fn new(size: SIZE) -> Result<Self> {
        ensure!(size.cx > 0 && size.cy > 0, "Invalid notch surface size.");
        unsafe {
            let mut bits = ptr::null_mut();
            let bitmap = CreateDIBSection(
                None,
                &BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER {
                        biSize: size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: size.cx,
                        biHeight: -size.cy,
                        biPlanes: 1,
                        biBitCount: 32,
                        biCompression: BI_RGB.0,
                        ..Default::default()
                    },
                    ..Default::default()
                },
                DIB_RGB_COLORS,
                &mut bits,
                None,
                0,
            )?;
            let dc = CreateCompatibleDC(None);
            if dc.0.is_null() {
                let _ = DeleteObject(bitmap);
                return Err(windows::core::Error::from_win32().into());
            }
            let previous = SelectObject(dc, bitmap);
            Ok(Self {
                dc,
                bitmap,
                previous,
                bits: bits.cast(),
                size,
            })
        }
    }
    fn pixels(&mut self) -> &mut [u32] {
        unsafe {
            slice::from_raw_parts_mut(self.bits, self.size.cx as usize * self.size.cy as usize)
        }
    }
}
impl Drop for BitmapSurface {
    fn drop(&mut self) {
        unsafe {
            let _ = SelectObject(self.dc, self.previous);
            let _ = DeleteObject(self.bitmap);
            let _ = DeleteDC(self.dc);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::core::Interface;
    #[test]
    fn transparency_only_affects_the_pill() {
        let mut canvas = Canvas::new(SIZE { cx: 100, cy: 40 }).unwrap();
        for (percent, alpha) in [(0, 255), (50, 128), (100, 0)] {
            super::super::TRANSPARENCY.set(percent);
            canvas.begin_frame(1.0);
            canvas.rounded([46.0, 12.0, 8.0, 16.0], 4.0, 255, 1.0);
            canvas.finish().unwrap();
            let pixels = canvas.pixels();
            assert!((pixels[2025] >> 24).abs_diff(alpha) <= 1);
            assert_eq!(pixels[2050], 0xffffffff);
        }
        super::super::TRANSPARENCY.set(0);
    }
    #[test]
    fn status_labels_remain_single_line_with_multiline_errors() {
        let mut canvas = Canvas::new(SIZE { cx: 600, cy: 44 }).unwrap();
        canvas.begin_frame(1.0);
        canvas.text(
            "An error\nwith more details",
            [18.0, 0.0, 580.0, 44.0],
            (12, false, WHITE, DT_LEFT),
            1.0,
        );
        canvas.finish().unwrap();
        let mut metrics = DWRITE_TEXT_METRICS::default();
        unsafe {
            canvas.labels[0].layout.GetMetrics(&mut metrics).unwrap();
        }
        assert_eq!(metrics.lineCount, 1);
    }

    #[test]
    fn fractional_text_positions_change_coverage_without_rebuilding_layouts() {
        let mut canvas = Canvas::new(SIZE { cx: 600, cy: 44 }).unwrap();
        let mut images = Vec::new();
        for x in [48.25, 48.75] {
            canvas.begin_frame(1.0);
            canvas.text(
                "Fractional text",
                [x, 0.0, x + 300.0, 44.0],
                (12, false, WHITE, DT_LEFT),
                1.0,
            );
            canvas.finish().unwrap();
            images.push(canvas.pixels().to_vec());
        }
        assert_eq!(canvas.labels.len(), 1);
        assert_ne!(
            images[0], images[1],
            "Subpixel motion must not round back to a whole pixel"
        );
    }
    #[test]
    fn incoming_words_fade_in_order_without_restarting_on_confirmation() {
        let mut canvas = Canvas::new(SIZE { cx: 600, cy: 60 }).unwrap();
        let mut scroll = Scroll::default();
        let mut preview = Preview {
            settled: "Earlier ".into(),
            pending: String::new(),
        };
        let start = Instant::now();
        let mut frame = |preview: &Preview, ms| {
            canvas.begin_frame(1.0);
            canvas
                .draw_preview(
                    preview,
                    [12.0, 580.0],
                    Phase::Listening,
                    1.0,
                    &mut scroll,
                    start + Duration::from_millis(ms),
                )
                .unwrap();
            canvas.finish().unwrap();
            let levels: Vec<_> = canvas
                .transcript
                .as_ref()
                .unwrap()
                .fades
                .iter()
                .map(|f| unsafe { f.brush.GetOpacity() })
                .collect();
            (scroll.revealing, levels)
        };
        frame(&preview, 0);
        preview.pending = "one two three".into();
        assert_eq!(frame(&preview, 400), (true, vec![0.0; 3]));
        let (_, levels) = frame(&preview, 435);
        assert!(levels[0] > levels[1] && levels[1] > 0.0 && levels[2] == 0.0);
        preview.settled.push_str("one ");
        preview.pending = "two three".into();
        let (_, confirmed) = frame(&preview, 440);
        assert!(confirmed[0] > levels[0] && confirmed[1] > levels[1]);
        assert_eq!(frame(&preview, 530), (false, vec![1.0; 3]));
    }

    #[test]
    fn word_offsets_follow_utf16_across_partial_words() {
        assert_eq!(
            word_starts(&Preview {
                settled: "\u{1F600} hel".into(),
                pending: "lo  world".into()
            }),
            vec![0, 3, 10]
        );
    }

    #[test]
    fn multilingual_preview_layouts_are_reused_across_animation_frames() {
        let mut canvas = Canvas::new(SIZE { cx: 900, cy: 66 }).unwrap();
        let preview = Preview {
            settled: "????? ?? ??????? e? ".into(),
            pending: "?? more text".into(),
        };
        let mut scroll = Scroll::default();
        canvas.begin_frame(1.5);
        canvas.preview(&preview, [48.0, 470.0], Phase::Listening, 1.5, &mut scroll);
        canvas.finish().unwrap();
        let layout = canvas.transcript.as_ref().unwrap().layout.clone();
        for _ in 0..5 {
            canvas.begin_frame(1.5);
            canvas.preview(&preview, [48.0, 470.0], Phase::Cleaning, 1.5, &mut scroll);
            canvas.finish().unwrap();
            let current = canvas.transcript.as_ref().unwrap();
            assert_eq!(layout.as_raw(), current.layout.as_raw());
            assert!(current.width.is_finite() && current.width > 0.0);
            assert!((0.0..=current.width).contains(&current.settled_width));
        }
    }
}
