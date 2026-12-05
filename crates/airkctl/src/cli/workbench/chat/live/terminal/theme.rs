// SPDX-License-Identifier: Apache-2.0
//! Resolve the terminal background once, before the first Workbench paint.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Theme {
    Light,
    #[default]
    Dark,
}

impl Theme {
    pub(super) fn detect(observe: impl FnOnce() -> Option<Self>) -> Self {
        if !super::color_mode() {
            return Self::Dark;
        }
        Self::select(
            std::env::var("AIRK_WORKBENCH_THEME").ok().as_deref(),
            observe,
            std::env::var("COLORFGBG").ok().as_deref(),
        )
    }

    fn select(
        setting: Option<&str>,
        observe: impl FnOnce() -> Option<Self>,
        fallback: Option<&str>,
    ) -> Self {
        match setting {
            Some("light") => Self::Light,
            Some("dark") => Self::Dark,
            _ => observe()
                .or_else(|| Self::colorfgbg(fallback?))
                .unwrap_or_default(),
        }
    }

    pub(super) fn rgb(r: u8, g: u8, b: u8) -> Self {
        // Perceived luma keeps saturated yellow light and saturated blue dark.
        let luma = 299 * u32::from(r) + 587 * u32::from(g) + 114 * u32::from(b);
        if luma >= 128_000 {
            Self::Light
        } else {
            Self::Dark
        }
    }

    fn colorfgbg(value: &str) -> Option<Self> {
        let (_, background) = value.rsplit_once(';')?;
        let index = background.trim().parse::<u8>().ok()?;
        // COLORFGBG uses ANSI indices, including the xterm color cube and gray ramp.
        const ANSI: [u32; 16] = [
            0x000000, 0x800000, 0x008000, 0x808000, 0x000080, 0x800080, 0x008080, 0xc0c0c0,
            0x808080, 0xff0000, 0x00ff00, 0xffff00, 0x0000ff, 0xff00ff, 0x00ffff, 0xffffff,
        ];
        match index {
            0..=15 => {
                let rgb = ANSI[usize::from(index)];
                Some(Self::rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8))
            }
            16..=231 => {
                let n = index - 16;
                let level = |i| [0, 95, 135, 175, 215, 255][usize::from(i)];
                Some(Self::rgb(level(n / 36), level(n / 6 % 6), level(n % 6)))
            }
            _ => {
                let gray = 8 + (index - 232) * 10;
                Some(Self::rgb(gray, gray, gray))
            }
        }
    }

    #[cfg(any(unix, test))]
    pub(super) fn osc(payload: &[u8]) -> Option<Self> {
        let mut channels = std::str::from_utf8(payload.strip_prefix(b"11;rgb:")?)
            .ok()?
            .split('/');
        let mut component = || {
            let hex = channels.next()?;
            if !(1..=4).contains(&hex.len()) || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                return None;
            }
            let max = (1u32 << (4 * hex.len())) - 1;
            Some((u32::from_str_radix(hex, 16).ok()? * 255 / max) as u8)
        };
        let rgb = Self::rgb(component()?, component()?, component()?);
        channels.next().is_none().then_some(rgb)
    }
}

#[cfg(test)]
mod tests {
    use super::Theme::{self, Dark, Light};

    #[test]
    fn terminal_theme_uses_override_then_terminal_then_colorfgbg() {
        for (setting, want) in [("light", Light), ("dark", Dark)] {
            assert_eq!(
                Theme::select(Some(setting), || panic!("unnecessary query"), None),
                want
            );
        }
        assert_eq!(
            Theme::select(Some("auto"), || Some(Dark), Some("0;15")),
            Dark
        );
        for (value, want) in [
            ("0;15", Light),
            ("0;default;7", Light),
            ("0;231", Light),
            ("0;8", Light),
            ("0;232", Dark),
            ("0;4", Dark),
            ("broken", Dark),
        ] {
            assert_eq!(Theme::select(None, || None, Some(value)), want);
        }
        assert_eq!(Theme::select(None, || None, None), Dark);
        assert_eq!(Theme::osc(b"11;rgb:f/ee/ffff"), Some(Light));
        assert_eq!(Theme::osc(b"11;rgb:0000/00/0"), Some(Dark));
        assert_eq!(Theme::osc(b"11;rgb:ff/ff/ff/00"), None);
        assert_eq!(Theme::osc(b"11;rgb:xxxx/ff/ff"), None);
    }
}
