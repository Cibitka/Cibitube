use super::{io, Control, Write};
use windows_sys::Win32::System::Console::*;

pub(super) struct TerminalScreen {
    mode: u32,
    legacy: Option<LegacyScreen>,
}

impl TerminalScreen {
    pub(super) fn enter() -> Result<Self, String> {
        let mut mode = 0;
        let mut info = CONSOLE_SCREEN_BUFFER_INFO::default();
        let out = unsafe { GetStdHandle(STD_OUTPUT_HANDLE) };
        if unsafe {
            GetConsoleMode(out, &mut mode) == 0 || GetConsoleScreenBufferInfo(out, &mut info) == 0
        } {
            return Err(io::Error::last_os_error().to_string());
        }
        let mut guard = Self { mode, legacy: None };
        // Some console hosts accept the mode flag but print escape sequences
        // verbatim. A reset of text attributes must not advance the cursor.
        let enabled = unsafe {
            SetConsoleMode(
                out,
                mode | ENABLE_PROCESSED_OUTPUT | ENABLE_VIRTUAL_TERMINAL_PROCESSING,
            ) != 0
        };
        if enabled {
            write!(io::stdout(), "\x1b[0m")
                .and_then(|_| io::stdout().flush())
                .map_err(|e| e.to_string())?;
            let mut probe = CONSOLE_SCREEN_BUFFER_INFO::default();
            if unsafe { GetConsoleScreenBufferInfo(out, &mut probe) != 0 }
                && probe.dwCursorPosition.X == info.dwCursorPosition.X
                && probe.dwCursorPosition.Y == info.dwCursorPosition.Y
            {
                write!(io::stdout(), "\x1b[?1049h\x1b[?25l")
                    .and_then(|_| io::stdout().flush())
                    .map_err(|e| e.to_string())?;
                return Ok(guard);
            }
            unsafe {
                let mut n = 0;
                FillConsoleOutputCharacterW(out, 32, 4, info.dwCursorPosition, &mut n);
                SetConsoleCursorPosition(out, info.dwCursorPosition);
            }
        }
        guard.legacy = Some(LegacyScreen::save(info).map_err(|e| e.to_string())?);
        Ok(guard)
    }

    pub(super) fn draw(&self, output: &str) -> io::Result<()> {
        if let Some(legacy) = &self.legacy {
            legacy.draw(output)
        } else {
            io::stdout().write_all(output.as_bytes())?;
            io::stdout().flush()
        }
    }

    pub(super) fn controls(&mut self) -> Vec<Control> {
        let mut commands = Vec::new();
        // Drain queued console events without waiting for a full line.
        unsafe {
            let input = GetStdHandle(STD_INPUT_HANDLE);
            let mut count = 0;
            if GetNumberOfConsoleInputEvents(input, &mut count) == 0 || count == 0 {
                return commands;
            }
            let mut events = [INPUT_RECORD::default(); 32];
            if ReadConsoleInputW(input, events.as_mut_ptr(), count.min(32), &mut count) == 0 {
                return commands;
            }
            for event in &events[..count as usize] {
                if event.EventType as u32 != KEY_EVENT {
                    continue;
                }
                let key = event.Event.KeyEvent;
                if key.bKeyDown == 0
                    || key.dwControlKeyState & (LEFT_CTRL_PRESSED | RIGHT_CTRL_PRESSED) == 0
                {
                    continue;
                }
                match key.wVirtualKeyCode {
                    0x20 => commands.push(Control::Toggle),
                    0x25 => commands.push(Control::Previous),
                    0x27 => commands.push(Control::Next),
                    _ => {}
                }
            }
        }
        commands
    }
}
impl Drop for TerminalScreen {
    fn drop(&mut self) {
        if let Some(screen) = &mut self.legacy {
            screen.restore();
        } else {
            let _ = write!(io::stdout(), "\x1b[0m\x1b[?25h\x1b[?1049l");
            let _ = io::stdout().flush();
        }
        unsafe {
            SetConsoleMode(GetStdHandle(STD_OUTPUT_HANDLE), self.mode);
        }
    }
}

// Older Windows console hosts have a 16-colour cell buffer instead of an
// alternate VT screen. Save just the viewport and restore it on exit.
struct LegacyScreen {
    original: CONSOLE_SCREEN_BUFFER_INFO,
    cursor: CONSOLE_CURSOR_INFO,
    cells: Vec<CHAR_INFO>,
}

fn dimensions(rect: SMALL_RECT) -> io::Result<COORD> {
    let w = i32::from(rect.Right) - i32::from(rect.Left) + 1;
    let h = i32::from(rect.Bottom) - i32::from(rect.Top) + 1;
    if w < 1 || h < 1 || w > 32767 || h > 32767 || w * h > 2_000_000 {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(COORD {
        X: w as i16,
        Y: h as i16,
    })
}

impl LegacyScreen {
    fn save(original: CONSOLE_SCREEN_BUFFER_INFO) -> io::Result<Self> {
        let mut rect = original.srWindow;
        let size = dimensions(rect)?;
        let mut cells = vec![CHAR_INFO::default(); size.X as usize * size.Y as usize];
        let mut cursor = CONSOLE_CURSOR_INFO::default();
        unsafe {
            let out = GetStdHandle(STD_OUTPUT_HANDLE);
            if ReadConsoleOutputW(out, cells.as_mut_ptr(), size, COORD::default(), &mut rect) == 0
                || GetConsoleCursorInfo(out, &mut cursor) == 0
            {
                return Err(io::Error::last_os_error());
            }
            SetConsoleCursorInfo(
                out,
                &CONSOLE_CURSOR_INFO {
                    bVisible: 0,
                    ..cursor
                },
            );
        }
        Ok(Self {
            original,
            cursor,
            cells,
        })
    }
    fn restore(&mut self) {
        let mut rect = self.original.srWindow;
        unsafe {
            let out = GetStdHandle(STD_OUTPUT_HANDLE);
            if let Ok(size) = dimensions(rect) {
                WriteConsoleOutputW(out, self.cells.as_ptr(), size, COORD::default(), &mut rect);
            }
            SetConsoleCursorPosition(out, self.original.dwCursorPosition);
            SetConsoleCursorInfo(out, &self.cursor);
        }
    }
    fn draw(&self, output: &str) -> io::Result<()> {
        let out = unsafe { GetStdHandle(STD_OUTPUT_HANDLE) };
        let mut info = CONSOLE_SCREEN_BUFFER_INFO::default();
        if unsafe { GetConsoleScreenBufferInfo(out, &mut info) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut rect = info.srWindow;
        let size = dimensions(rect)?;
        let cells = legacy_cells(output, size, self.original.wAttributes);
        if unsafe { WriteConsoleOutputW(out, cells.as_ptr(), size, COORD::default(), &mut rect) }
            == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

fn legacy_cells(output: &str, size: COORD, normal: u16) -> Vec<CHAR_INFO> {
    let width = size.X as usize;
    let mut cells = vec![
        CHAR_INFO {
            Char: CHAR_INFO_0 { UnicodeChar: 32 },
            Attributes: normal
        };
        width * size.Y as usize
    ];
    let mut attr = normal;
    // The renderer emits complete rows with SGR colours and erase commands.
    // The grid already starts empty, so only text and colour changes matter.
    for (row, line) in cells.chunks_mut(width).zip(output.lines()) {
        let mut x = 0;
        for (i, segment) in line.split("\x1b[").enumerate() {
            let text = if i == 0 {
                segment
            } else {
                let Some(end) = segment.find(|c: char| c.is_ascii_alphabetic()) else {
                    continue;
                };
                let (code, text) = segment.split_at(end + 1);
                match code {
                    "0m" => attr = normal,
                    "90m" => attr = (normal & 0xf0) | 8,
                    _ if code.starts_with("1;38;2;") => {
                        let mut rgb = code[7..]
                            .trim_end_matches('m')
                            .split(';')
                            .filter_map(|s| s.parse::<u16>().ok());
                        if let (Some(r), Some(g), Some(b)) = (rgb.next(), rgb.next(), rgb.next()) {
                            let threshold = r.max(g).max(b) * 2 / 3;
                            attr = (normal & 0xf0)
                                | 8
                                | (((r >= threshold) as u16) * 4)
                                | (((g >= threshold) as u16) * 2)
                                | (b >= threshold) as u16;
                        }
                    }
                    _ => {}
                }
                text
            };
            for unit in text.encode_utf16().take(width - x) {
                row[x] = CHAR_INFO {
                    Char: CHAR_INFO_0 { UnicodeChar: unit },
                    Attributes: attr,
                };
                x += 1;
            }
        }
    }
    cells
}

#[cfg(test)]
#[test]
fn legacy_renderer_preserves_unicode_and_clears_rows() {
    let cells = legacy_cells(
        "\x1b[HЖ\x1b[K\r\n\x1b[1;38;2;70;210;240m█\x1b[0m\x1b[K\x1b[J",
        COORD { X: 3, Y: 2 },
        7,
    );
    let units = cells
        .iter()
        .map(|cell| unsafe { cell.Char.UnicodeChar })
        .collect::<Vec<_>>();
    assert_eq!(String::from_utf16(&units).unwrap(), "Ж  █  ");
    assert_eq!(cells[3].Attributes, 11);
}

pub(super) fn terminal_size() -> (usize, usize) {
    let mut info = CONSOLE_SCREEN_BUFFER_INFO::default();
    if unsafe { GetConsoleScreenBufferInfo(GetStdHandle(STD_OUTPUT_HANDLE), &mut info) } == 0 {
        return (80, 24);
    }
    let r = info.srWindow;
    (
        (r.Right - r.Left + 1) as usize,
        (r.Bottom - r.Top + 1) as usize,
    )
}
