//! Labs › Edge glow's colours: the desktop theme's active-border colour, so
//! the glow reads as the focused window's own edge lighting up, and a
//! near-white highlight mixed from it. Omarchy keeps its theme's colours in
//! `colors.toml`; read at each recording's start, so a theme switch shows on
//! the next dictation. Without one, a soft blue.

use std::path::PathBuf;

/// Colours in display (sRGB-encoded) values, 0..1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Colors {
    pub border: [f32; 3],
    pub highlight: [f32; 3],
}

const FALLBACK_BORDER: [f32; 3] = [0.60, 0.69, 0.88];
const WHITE: [f32; 3] = [0.95, 0.94, 0.97];
/// How far the highlight goes from the border colour toward white.
const HIGHLIGHT_MIX: f32 = 0.8;

impl Default for Colors {
    fn default() -> Self {
        Self::from(FALLBACK_BORDER, WHITE)
    }
}

impl Colors {
    fn from(border: [f32; 3], white: [f32; 3]) -> Self {
        let mix = |i: usize| border[i] + (white[i] - border[i]) * HIGHLIGHT_MIX;
        Self {
            border,
            highlight: [mix(0), mix(1), mix(2)],
        }
    }
}

fn candidates() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    let home = crate::app_paths::home_dir();
    let state = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| home.as_ref().map(|home| home.join(".local/state")));
    if let Some(state) = state {
        paths.push(state.join("omarchy/current/theme/colors.toml"));
    }
    if let Some(home) = home {
        paths.push(home.join(".config/omarchy/current/theme/colors.toml"));
    }
    paths
}

/// The current theme's colours, or the fallback.
pub(crate) fn current() -> Colors {
    candidates()
        .iter()
        .find_map(|path| std::fs::read_to_string(path).ok())
        .and_then(|text| parse(&text))
        .unwrap_or_default()
}

fn parse(text: &str) -> Option<Colors> {
    let value = |key: &str| {
        text.lines().find_map(|line| {
            let (name, value) = line.split_once('=')?;
            (name.trim() == key).then(|| color(value.trim().trim_matches('"')))?
        })
    };
    let border = value("hyprland_active_border")
        .or_else(|| value("accent"))
        .or_else(|| value("blue"))?;
    let white = value("bright_foreground")
        .or_else(|| value("foreground"))
        .unwrap_or(WHITE);
    Some(Colors::from(border, white))
}

/// `#rrggbb`, `rgb(rrggbb)` or `rgba(rrggbbaa)`; the alpha is dropped.
fn color(value: &str) -> Option<[f32; 3]> {
    let hex = value
        .strip_prefix('#')
        .or_else(|| value.strip_prefix("rgba(")?.strip_suffix(')'))
        .or_else(|| value.strip_prefix("rgb(")?.strip_suffix(')'))?;
    if hex.len() < 6 || !hex.is_char_boundary(6) {
        return None;
    }
    let channel = |i: usize| {
        u8::from_str_radix(hex.get(i..i + 2)?, 16)
            .ok()
            .map(|c| f32::from(c) / 255.0)
    };
    Some([channel(0)?, channel(2)?, channel(4)?])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_active_border_and_mixes_a_highlight() {
        let colors = parse(
            "accent = \"#000000\"\nhyprland_active_border = \"#94A7D4\"\nbright_foreground = \"#F2EFF8\"\n",
        )
        .unwrap();
        assert_eq!(colors.border, [148.0 / 255.0, 167.0 / 255.0, 212.0 / 255.0]);
        assert!((colors.highlight[0] - 0.877).abs() < 0.01);
    }

    #[test]
    fn falls_back_to_the_accent_and_reads_hyprland_rgba() {
        assert_eq!(
            color("rgba(414768aa)"),
            Some([65.0 / 255.0, 71.0 / 255.0, 104.0 / 255.0])
        );
        let colors = parse("accent = \"#ffffff\"\n").unwrap();
        assert_eq!(colors.border, [1.0, 1.0, 1.0]);
        assert_eq!(parse("mode = \"dark\"\n"), None);
    }
}
