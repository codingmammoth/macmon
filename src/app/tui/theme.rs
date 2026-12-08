//! Colors from the terminal's own palette (the default foreground and the 16 ANSI colors), so
//! macmon follows the terminal theme, and the bar glyphs the terminal draws without gaps.

use std::borrow::Cow;

use ratatui::style::{Color, Modifier, Style};
use ratatui::text::Span;

/// Borders: bright black (ANSI 8).
pub(super) const BORDER: Color = Color::DarkGray;
/// Secondary text (separators, units, zeros): bright black (ANSI 8).
pub(super) const DIM: Color = Color::DarkGray;
/// Titles and text: the terminal's default foreground.
pub(super) const TEXT: Color = Color::Reset;
/// The key in a hint or a button: cyan (ANSI 6), which no value uses (green, yellow and red are
/// load, blue is links).
pub(super) const KEY: Color = Color::Cyan;
/// Selected process row: reverse video over the default colors, so the row reads as one bar
/// instead of reversing each load color in it.
pub(super) const SELECTED: Style = Style::new().fg(TEXT).add_modifier(Modifier::REVERSED);
/// Exited PID on a selected row: dim red text on the normal terminal background.
pub(super) const SELECTED_EXITED_PID: Style =
  Style::new().fg(Color::Red).add_modifier(Modifier::DIM).remove_modifier(Modifier::REVERSED);

/// Steps of the load gradient: green below `YELLOW_FROM`, yellow below `RED_FROM`, red from it.
pub(super) const YELLOW_FROM: f64 = 0.75;
pub(super) const RED_FROM: f64 = 0.9;

/// Box or metric name: bold, in the default color.
pub(super) fn heading<'a>(text: impl Into<Cow<'a, str>>) -> Span<'a> {
  Span::styled(text, Style::new().fg(TEXT).add_modifier(Modifier::BOLD))
}

/// Paused process or file browsing: prominent on the bottom border.
pub(super) fn paused() -> Span<'static> {
  Span::styled("paused", Style::new().fg(Color::Yellow).add_modifier(Modifier::BOLD))
}

/// A working agent: green (ANSI 2).
pub(super) const BUSY: Color = Color::Green;

pub(super) fn busy<'a>(text: impl Into<Cow<'a, str>>) -> Span<'a> {
  Span::styled(text, BUSY)
}

/// A filter word that is ignored: red (ANSI 1).
pub(super) fn warn<'a>(text: impl Into<Cow<'a, str>>) -> Span<'a> {
  Span::styled(text, Color::Red)
}

/// Text in the default color. The color is set, not left out, so text drawn over a border doesn't
/// take the border's color.
pub(super) fn text<'a>(text: impl Into<Cow<'a, str>>) -> Span<'a> {
  Span::styled(text, TEXT)
}

pub(super) fn dim<'a>(text: impl Into<Cow<'a, str>>) -> Span<'a> {
  Span::styled(text, DIM)
}

/// The key to press in a hint or a button: `KEY`, no modifier.
pub(super) fn key<'a>(text: impl Into<Cow<'a, str>>) -> Span<'a> {
  Span::styled(text, KEY)
}

/// The label of a hint or a button: the default color, faint (SGR 2). Terminals that support it
/// blend the text toward the background, so it reads the same in light and dark themes, unlike
/// ANSI 8; the others show plain text.
pub(super) fn faint<'a>(text: impl Into<Cow<'a, str>>) -> Span<'a> {
  Span::styled(text, Style::new().fg(TEXT).add_modifier(Modifier::DIM))
}

/// Link text: underlined blue (ANSI 4).
pub(super) fn link<'a>(text: impl Into<Cow<'a, str>>) -> Span<'a> {
  Span::styled(text, Style::new().fg(Color::Blue).add_modifier(Modifier::UNDERLINED))
}

/// Load color for `t` in `0.0..=1.0`: the terminal's green, yellow or red, yellow from
/// `YELLOW_FROM` and red from `RED_FROM`. Values below the range (and NaN) are green, above it red.
pub(super) fn gradient(t: f64) -> Color {
  if t.is_nan() || t < YELLOW_FROM {
    Color::Green
  } else if t < RED_FROM {
    Color::Yellow
  } else {
    Color::Red
  }
}

/// Color of a macOS level, such as the memory pressure's: 0 normal (green), 1 warning (yellow),
/// 2 critical (red).
pub(super) fn level(level: u8) -> Color {
  [Color::Green, Color::Yellow].get(usize::from(level)).copied().unwrap_or(Color::Red)
}

/// Color of a plan limit by its pace, the percent it ends at when used on as so far: green below
/// 80, yellow below 100, red from 100, as it runs out before the reset.
pub(super) fn pace(percent: f32) -> Color {
  gradient(match percent {
    p if p >= 100.0 => RED_FROM,
    p if p >= 80.0 => YELLOW_FROM,
    _ => 0.0,
  })
}

/// True in Apple Terminal (`TERM_PROGRAM`), which draws gaps between the eighth blocks, so graph
/// bars come in three levels there (blank, `▄`, `█`).
pub(super) fn detect_three_level_bars() -> bool {
  is_apple_terminal(std::env::var("TERM_PROGRAM").ok().as_deref())
}

fn is_apple_terminal(term_program: Option<&str>) -> bool {
  term_program == Some("Apple_Terminal")
}

#[cfg(test)]
mod tests {
  use ratatui::style::Color;

  use super::{gradient, level, pace};

  #[test]
  fn gradient_steps_through_terminal_colors() {
    // values below the range (and NaN) are green, above it red
    let steps = [
      (f64::NAN, Color::Green),
      (-1.0, Color::Green),
      (0.74, Color::Green),
      (0.75, Color::Yellow),
      (0.89, Color::Yellow),
      (0.9, Color::Red),
      (2.0, Color::Red),
    ];
    for (t, color) in steps {
      assert_eq!(gradient(t), color, "{t}");
    }
  }

  #[test]
  fn levels_and_paces_have_their_own_steps() {
    let levels = [0, 1, 2, 4].map(level);
    assert_eq!(levels, [Color::Green, Color::Yellow, Color::Red, Color::Red]);
    let paces = [0.0, 79.9, 80.0, 99.9, 100.0, 350.0].map(pace);
    let (green, yellow, red) = (Color::Green, Color::Yellow, Color::Red);
    assert_eq!(paces, [green, green, yellow, yellow, red, red]);
  }
}
