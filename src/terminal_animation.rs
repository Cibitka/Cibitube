use crate::lyric_snapshot::LyricsSnapshot;
use ab_glyph::{point, Font, FontArc, PxScale, ScaleFont};
use std::time::Instant;

const TRANSITION_SECONDS: f32 = 0.45;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Style {
    #[default]
    Blocks,
    Ascii,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Options {
    pub style: Option<Style>,
    pub color: Option<[u8; 3]>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            style: None,
            color: Some([100, 220, 175]),
        }
    }
}

impl Options {
    pub(crate) fn colorize(&self, output: String) -> String {
        if let Some([r, g, b]) = self.color {
            let code = format!("\x1b[1;38;2;{r};{g};{b}m");
            output
                .replace("\x1b[1;32m", &code)
                .replace("\x1b[1;38;2;100;220;175m", &code)
        } else {
            // Remove only color/style sequences; preserve cursor and screen controls.
            let mut result = String::new();
            let mut remaining = output.as_str();
            while let Some(start) = remaining.find("\x1b[") {
                result.push_str(&remaining[..start]);
                remaining = &remaining[start..];
                let end = remaining[2..].find(|ch: char| ch.is_ascii_alphabetic());
                if let Some(end) = end {
                    let end = end + 2;
                    if remaining.as_bytes()[end] != b'm' {
                        result.push_str(&remaining[..=end]);
                    }
                    remaining = &remaining[end + 1..];
                } else {
                    break;
                }
            }
            result.push_str(remaining);
            result
        }
    }
}

fn parse_color(value: &str) -> Result<[u8; 3], String> {
    Ok(match value {
        "mint" => [100, 220, 175],
        "green" => [80, 220, 100],
        "cyan" => [70, 210, 240],
        "blue" => [100, 150, 255],
        "purple" => [190, 130, 255],
        "pink" => [255, 130, 200],
        "red" => [255, 100, 100],
        "orange" => [255, 170, 70],
        "yellow" => [245, 220, 90],
        "white" => [240, 240, 240],
        _ => {
            let hex = value.strip_prefix('#').unwrap_or(value);
            if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err("Color must be a listed name or #RRGGBB; see cibitube --help".into());
            }
            let mut rgb = [0; 3];
            for (i, channel) in rgb.iter_mut().enumerate() {
                *channel = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).unwrap();
            }
            rgb
        }
    })
}

pub(crate) fn parse_options(args: impl IntoIterator<Item = String>) -> Result<Options, String> {
    let mut args = args.into_iter().peekable();
    let mut options = Options::default();
    while let Some(arg) = args.next() {
        if arg == "--no-color" {
            options.color = None;
            continue;
        }
        if arg == "--color" || arg.starts_with("--color=") {
            let value = if arg == "--color" {
                args.next()
                    .ok_or("Missing --color value; see cibitube --help")?
            } else {
                arg[8..].to_owned()
            };
            options.color = if value == "none" {
                None
            } else {
                Some(parse_color(&value)?)
            };
            continue;
        }
        let value = if arg == "--animation" {
            if args.peek().is_some_and(|value| !value.starts_with('-')) {
                args.next().unwrap()
            } else {
                "blocks".into()
            }
        } else if let Some(value) = arg.strip_prefix("--animation=") {
            value.to_owned()
        } else {
            return Err(format!("Unknown lyrics option: {arg}; see cibitube --help"));
        };
        options.style = Some(match value.as_str() {
            "blocks" => Style::Blocks,
            "ascii" => Style::Ascii,
            _ => return Err("Animation mode must be blocks or ascii".into()),
        });
    }
    Ok(options)
}

/// Rasterize only when the lyric or terminal size changes; animation uses the cached pixels.
pub(crate) struct Animation {
    font: FontArc,
    style: Style,
    key: Option<(String, String, u64, usize, usize)>,
    pixels: Vec<bool>,
    previous: Vec<bool>,
    changed: Instant,
}

impl Animation {
    pub(crate) fn new() -> Self {
        let font = [
            "/usr/share/fonts/TTF/DejaVuSans-Bold.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
        ]
        .into_iter()
        .find_map(|path| {
            std::fs::read(path)
                .ok()
                .and_then(|bytes| FontArc::try_from_vec(bytes).ok())
        })
        .unwrap_or_else(|| {
            let definitions = eframe::egui::FontDefinitions::default();
            FontArc::try_from_vec(definitions.font_data["Ubuntu-Light"].font.to_vec())
                .expect("the embedded interface font is valid")
        });
        Self {
            font,
            style: Style::Blocks,
            key: None,
            pixels: Vec::new(),
            previous: Vec::new(),
            changed: Instant::now(),
        }
    }

    pub(crate) fn with_style(style: Style) -> Self {
        Self {
            style,
            ..Self::new()
        }
    }

    fn prepare(&mut self, snapshot: &LyricsSnapshot, line: &str, width: usize, height: usize) {
        let key = (
            snapshot.track_id.clone(),
            line.to_owned(),
            snapshot.revision,
            width,
            height,
        );
        if self.key.as_ref() == Some(&key) {
            return;
        }
        self.previous = if self
            .key
            .as_ref()
            .is_some_and(|old| old.3 == width && old.4 == height)
        {
            std::mem::take(&mut self.pixels)
        } else {
            Vec::new()
        };
        self.pixels = rasterize(&self.font, line, width, height);
        self.key = Some(key);
        self.changed = Instant::now();
    }

    pub(crate) fn render(
        &mut self,
        snapshot: &LyricsSnapshot,
        lines: &[String],
        width: usize,
        height: usize,
    ) -> Option<String> {
        if !snapshot.available || !snapshot.synced || width < 16 || height < 8 {
            return None;
        }
        let line = snapshot
            .active
            .and_then(|index| lines.get(index))
            .map(String::as_str)
            .unwrap_or("");
        // Bound work even if a terminal reports an unusually large window.
        let columns = width.saturating_sub(2).min(320);
        let rows = height.saturating_sub(6).min(100);
        let (pixel_width, pixel_height) = if self.style == Style::Ascii {
            (columns * 2, rows * 4)
        } else {
            (columns, rows * 2)
        };
        self.prepare(snapshot, line, pixel_width, pixel_height);
        let progress = (self.changed.elapsed().as_secs_f32() / TRANSITION_SECONDS).min(1.0);
        let mut output = String::from("\x1b[H");
        output.push_str(&super::terminal_lyrics::clean_line(
            &format!("{} — {}", snapshot.title, snapshot.artist),
            width.saturating_sub(2),
        ));
        output.push_str("\x1b[K\r\n");
        output.push_str(&super::terminal_lyrics::clean_line(
            &super::terminal_lyrics::playback_status(snapshot),
            width.saturating_sub(2),
        ));
        output.push_str("\x1b[K\r\n\x1b[1;38;2;100;220;175m");
        output.push_str(&super::terminal_lyrics::progress_bar(snapshot, columns));
        output.push_str("\x1b[0m\x1b[K\r\n\x1b[1;38;2;100;220;175m");
        let left = width.saturating_sub(columns) / 2;
        for row in 0..rows {
            output.push_str(&" ".repeat(left));
            for column in 0..columns {
                if self.style == Style::Ascii {
                    let mut mask = 0u8;
                    for y in 0..4 {
                        for x in 0..2 {
                            if self.pixel(column * 2 + x, row * 4 + y, pixel_width, progress) {
                                mask |= 1 << (y * 2 + x);
                            }
                        }
                    }
                    output.push(ascii_cell(mask));
                } else {
                    let top = self.pixel(column, row * 2, columns, progress);
                    let bottom = self.pixel(column, row * 2 + 1, columns, progress);
                    output.push(match (top, bottom) {
                        (true, true) => '█',
                        (true, false) => '▀',
                        (false, true) => '▄',
                        (false, false) => ' ',
                    });
                }
            }
            output.push_str("\x1b[K\r\n");
        }
        output.push_str("\x1b[0m\x1b[K\r\n");
        output.push_str(&super::terminal_lyrics::clean_line(
            super::terminal_lyrics::controls_hint(),
            width.saturating_sub(2),
        ));
        output.push_str("\x1b[K\x1b[J");
        Some(output)
    }

    pub(crate) fn is_transitioning(&self) -> bool {
        self.changed.elapsed().as_secs_f32() < TRANSITION_SECONDS
    }

    fn pixel(&self, x: usize, y: usize, width: usize, progress: f32) -> bool {
        let index = y * width + x;
        // Ordered, deterministic dissolve; no random generator or extra repaint of the player.
        let noise = ((x * 73 + y * 139 + x * y * 7) % 251) as f32 / 251.0;
        let reveal = progress * 1.35 - x as f32 / width as f32 * 0.35;
        let new =
            self.pixels.get(index).copied().unwrap_or(false) && (progress >= 1.0 || noise < reveal);
        let old =
            self.previous.get(index).copied().unwrap_or(false) && noise > (progress * 2.5).min(1.0);
        new || old
    }
}

// Every character occupies one terminal column. Match stroke direction first,
// then ink density, keeping the result stable while the lyric is unchanged.
fn ascii_cell(mask: u8) -> char {
    match mask {
        0 => ' ',
        0xff => '@',
        0x55 | 0xaa => '|',
        0x5a => '/',
        0xa5 => '\\',
        0x03 => '"',
        0xc0 => '_',
        0x0c | 0x30 | 0x3c => '-',
        0x81 | 0x42 => ':',
        0x69 | 0x96 => 'x',
        0x7d => '[',
        0xbe => ']',
        _ => match mask.count_ones() {
            1 => {
                if mask & 0xf0 != 0 {
                    '.'
                } else {
                    '\''
                }
            }
            2 => {
                if mask & 0x0f == 0 {
                    ','
                } else {
                    ':'
                }
            }
            3 => ';',
            4 => '+',
            5 => '*',
            6 => '%',
            _ => '#',
        },
    }
}

fn measure(font: &ab_glyph::PxScaleFont<&FontArc>, text: &str) -> f32 {
    let mut previous = None;
    text.chars().fold(0.0, |width, ch| {
        let id = font.glyph_id(ch);
        let kern = previous.map_or(0.0, |previous| font.kern(previous, id));
        previous = Some(id);
        width + kern + font.h_advance(id)
    })
}

fn wrap(font: &ab_glyph::PxScaleFont<&FontArc>, text: &str, width: f32) -> Vec<String> {
    let mut rows = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        if measure(font, word) > width {
            if !current.is_empty() {
                rows.push(std::mem::take(&mut current));
            }
            for ch in word.chars() {
                let candidate = format!("{current}{ch}");
                if !current.is_empty() && measure(font, &candidate) > width {
                    rows.push(std::mem::take(&mut current));
                }
                current.push(ch);
            }
            continue;
        }
        let candidate = if current.is_empty() {
            word.to_owned()
        } else {
            format!("{current} {word}")
        };
        if measure(font, &candidate) > width && !current.is_empty() {
            rows.push(std::mem::take(&mut current));
        }
        if !current.is_empty() {
            current.push(' ');
        }
        current.push_str(word);
    }
    if !current.is_empty() {
        rows.push(current);
    }
    rows
}

fn rasterize(font: &FontArc, text: &str, width: usize, height: usize) -> Vec<bool> {
    let text = super::terminal_lyrics::clean_line(text, 4096).to_uppercase();
    let mut size = (height as f32 * 0.7).clamp(3.0, 64.0);
    let (scaled, rows) = loop {
        let scaled = font.as_scaled(PxScale::from(size));
        let rows = wrap(&scaled, &text, width.saturating_sub(4) as f32);
        let fits = rows.len() as f32 * scaled.height() <= height as f32
            && rows.iter().all(|row| measure(&scaled, row) <= width as f32);
        if fits || size <= 2.0 {
            break (scaled, rows);
        }
        size -= 1.0;
    };
    let mut pixels = vec![false; width * height];
    let top = (height as f32 - rows.len() as f32 * scaled.height()).max(0.0) / 2.0;
    for (row, text) in rows.iter().enumerate() {
        let mut x = (width as f32 - measure(&scaled, text)).max(0.0) / 2.0;
        let y = top + row as f32 * scaled.height() + scaled.ascent();
        let mut previous = None;
        for ch in text.chars() {
            let id = scaled.glyph_id(ch);
            if let Some(previous) = previous {
                x += scaled.kern(previous, id);
            }
            let glyph = id.with_scale_and_position(scaled.scale(), point(x, y));
            if let Some(outline) = scaled.outline_glyph(glyph) {
                let bounds = outline.px_bounds();
                outline.draw(|gx, gy, coverage| {
                    let px = bounds.min.x as i32 + gx as i32;
                    let py = bounds.min.y as i32 + gy as i32;
                    if coverage >= 0.3
                        && px >= 0
                        && py >= 0
                        && px < width as i32
                        && py < height as i32
                    {
                        pixels[py as usize * width + px as usize] = true;
                    }
                });
            }
            x += scaled.h_advance(id);
            previous = Some(id);
        }
    }
    pixels
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_animation_modes_and_rejects_typos() {
        let parse = |args: &[&str]| {
            parse_options(args.iter().map(|s| s.to_string())).map(|options| options.style)
        };
        assert_eq!(parse(&[]).unwrap(), None);
        assert_eq!(parse(&["--animation"]).unwrap(), Some(Style::Blocks));
        assert_eq!(
            parse(&["--animation", "ascii"]).unwrap(),
            Some(Style::Ascii)
        );
        assert!(parse(&["--animation=plain"]).is_err());
        assert!(parse(&["--animation", "typo"]).is_err());
    }

    #[test]
    fn colors_parse_in_any_order_and_plain_output_keeps_cursor_controls() {
        let options =
            parse_options(["--animation", "--color", "#a1B2c3"].map(str::to_owned)).unwrap();
        assert_eq!(options.style, Some(Style::Blocks));
        assert_eq!(options.color, Some([161, 178, 195]));
        assert!(parse_options(["--color=not-a-color".into()]).is_err());
        assert!(parse_options(["--color".into()]).is_err());
        let plain = parse_options(["--no-color".into()]).unwrap();
        assert_eq!(
            plain.colorize("\x1b[H\x1b[1;32mText\x1b[0m\x1b[K".into()),
            "\x1b[HText\x1b[K"
        );
        assert!(options
            .colorize("\x1b[1;32mText".into())
            .contains("38;2;161;178;195m"));
    }

    #[test]
    fn ascii_uses_a_varied_single_column_palette() {
        let palette: std::collections::HashSet<_> = (0..=255).map(ascii_cell).collect();
        assert!(palette.len() >= 18);
        assert!(palette.iter().all(char::is_ascii));
        assert_eq!(ascii_cell(0), ' ');
        assert_eq!(ascii_cell(0xff), '@');
        assert_eq!(ascii_cell(0x5a), '/');
        let snapshot = LyricsSnapshot {
            track_id: "modes".into(),
            available: true,
            synced: true,
            active: Some(0),
            ..Default::default()
        };
        let mut animation = Animation::with_style(Style::Ascii);
        let lines = vec!["Привет мир".into()];
        animation.render(&snapshot, &lines, 80, 24);
        animation.changed = Instant::now() - std::time::Duration::from_secs(1);
        let output = animation.render(&snapshot, &lines, 80, 24).unwrap();
        let art = output
            .rsplit("\x1b[1;38;2;100;220;175m")
            .next()
            .unwrap()
            .split("\x1b[0m")
            .next()
            .unwrap();
        assert!(art.is_ascii());
        let used: std::collections::HashSet<_> =
            art.chars().filter(|ch| palette.contains(ch)).collect();
        assert!(used.len() > 6);
        assert_eq!(output, animation.render(&snapshot, &lines, 80, 24).unwrap());
    }

    #[test]
    fn animated_letters_use_blocks_and_never_braille_dots() {
        let mut animation = Animation::new();
        let snapshot = LyricsSnapshot {
            track_id: "blocks".into(),
            available: true,
            synced: true,
            active: Some(0),
            ..Default::default()
        };
        let lines = vec!["Дом".into()];
        animation.render(&snapshot, &lines, 80, 24);
        animation.changed = Instant::now() - std::time::Duration::from_secs(1);
        let output = animation.render(&snapshot, &lines, 80, 24).unwrap();
        assert!(output.chars().any(|ch| matches!(ch, '█' | '▀' | '▄')));
        assert!(!output
            .chars()
            .any(|ch| ('\u{2800}'..='\u{28ff}').contains(&ch)));
    }

    #[test]
    fn tiny_terminal_keeps_block_lettering_without_braille() {
        let mut animation = Animation::new();
        let snapshot = LyricsSnapshot {
            track_id: "long".into(),
            available: true,
            synced: true,
            active: Some(0),
            ..Default::default()
        };
        let lines = vec!["Длинная строка песни для небольшого окна терминала".into()];
        animation.render(&snapshot, &lines, 40, 12);
        animation.changed = Instant::now() - std::time::Duration::from_secs(1);
        let output = animation.render(&snapshot, &lines, 40, 12).unwrap();
        assert!(output.chars().any(|ch| matches!(ch, '█' | '▀' | '▄')));
        assert!(!output
            .chars()
            .any(|ch| ('\u{2800}'..='\u{28ff}').contains(&ch)));
    }

    #[test]
    fn animated_text_supports_cyrillic_and_resizes_without_stale_pixels() {
        let mut animation = Animation::new();
        let snapshot = LyricsSnapshot {
            track_id: "fixture".into(),
            available: true,
            synced: true,
            active: Some(0),
            ..Default::default()
        };
        animation
            .render(&snapshot, &["Привет, мир".into()], 80, 24)
            .unwrap();
        assert!(animation.pixels.iter().any(|pixel| *pixel));
        let output = animation
            .render(&snapshot, &["Привет, мир".into()], 80, 24)
            .unwrap();
        assert!(output.contains("00:00 / 00:00"));
        let scaled = animation.font.as_scaled(PxScale::from(18.0));
        assert!(wrap(&scaled, "Сверхдлинноесловобезпробелов", 45.0)
            .iter()
            .all(|row| measure(&scaled, row) <= 45.0));
        animation
            .render(&snapshot, &["Привет, мир".into()], 40, 12)
            .unwrap();
        assert_eq!(animation.pixels.len(), 38 * 12);
        assert!(animation.previous.is_empty());
        assert!(animation.render(&snapshot, &[], 10, 4).is_none());
    }

    #[test]
    fn dissolve_finishes_with_exactly_the_new_lyric() {
        let mut animation = Animation::new();
        animation.pixels = vec![true, false, true, false];
        animation.previous = vec![false, true, false, true];
        for x in 0..4 {
            assert_eq!(animation.pixel(x, 0, 4, 1.0), animation.pixels[x]);
        }
    }
}
