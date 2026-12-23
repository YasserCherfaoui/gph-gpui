use gph_core::{parse_hex_color, ThemeConfig, ThemeMode};

pub const BG: u32 = 0x1e1e22;
pub const BG_ELEV: u32 = 0x18181b;
pub const BG_HOVER: u32 = 0x27272d;
pub const BG_ACTIVE: u32 = 0x2e2545;
pub const BORDER: u32 = 0x2c2c34;
pub const TEXT: u32 = 0xe8e8ee;
pub const MUTED: u32 = 0x8e8e9e;
pub const ACCENT: u32 = 0x8b5cf6;
pub const TAG_COLOR: u32 = 0xa78bfa;
pub const QUOTE_COLOR: u32 = 0x9ca3af;
pub const CODE_BG: u32 = 0x141417;
pub const WARN: u32 = 0xf59e0b;

#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub ribbon_bg: u32,
    pub bg: u32,
    pub bg_elev: u32,
    pub bg_hover: u32,
    pub bg_active: u32,
    pub border: u32,
    pub text: u32,
    pub muted: u32,
    pub accent: u32,
    pub accent_bright: u32,
    pub tag: u32,
}

impl Palette {
    pub fn from_config(cfg: &ThemeConfig) -> Self {
        let fallback = match cfg.mode {
            ThemeMode::Dark => Self::dark(),
            ThemeMode::Light => Self::light(),
        };
        let p = cfg.active_palette();
        Self {
            ribbon_bg: parse_hex_color(&p.ribbon_bg).unwrap_or(fallback.ribbon_bg),
            bg: parse_hex_color(&p.bg).unwrap_or(fallback.bg),
            bg_elev: parse_hex_color(&p.bg_elev).unwrap_or(fallback.bg_elev),
            bg_hover: parse_hex_color(&p.bg_hover).unwrap_or(fallback.bg_hover),
            bg_active: parse_hex_color(&p.bg_active).unwrap_or(fallback.bg_active),
            border: parse_hex_color(&p.border).unwrap_or(fallback.border),
            text: parse_hex_color(&p.text).unwrap_or(fallback.text),
            muted: parse_hex_color(&p.muted).unwrap_or(fallback.muted),
            accent: parse_hex_color(&p.accent).unwrap_or(fallback.accent),
            accent_bright: parse_hex_color(&p.accent_bright).unwrap_or(fallback.accent_bright),
            tag: parse_hex_color(&p.tag).unwrap_or(fallback.tag),
        }
    }

    pub fn dark() -> Self {
        Self {
            ribbon_bg: 0x141417,
            bg: BG,
            bg_elev: BG_ELEV,
            bg_hover: BG_HOVER,
            bg_active: BG_ACTIVE,
            border: BORDER,
            text: TEXT,
            muted: MUTED,
            accent: ACCENT,
            accent_bright: TAG_COLOR,
            tag: TAG_COLOR,
        }
    }

    pub fn light() -> Self {
        Self {
            ribbon_bg: 0xececf1,
            bg: 0xffffff,
            bg_elev: 0xf5f5f7,
            bg_hover: 0xe7e7ee,
            bg_active: 0xede9fe,
            border: 0xdcdce4,
            text: 0x1c1c24,
            muted: 0x626273,
            accent: 0x6d28d9,
            accent_bright: 0x7c3aed,
            tag: 0x6d28d9,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorToken {
    Accent,
    AccentBright,
    Bg,
    BgElev,
    RibbonBg,
    Border,
    Text,
    Muted,
    Tag,
}

impl ColorToken {
    pub const ALL: [ColorToken; 9] = [
        ColorToken::Accent,
        ColorToken::AccentBright,
        ColorToken::Bg,
        ColorToken::BgElev,
        ColorToken::RibbonBg,
        ColorToken::Border,
        ColorToken::Text,
        ColorToken::Muted,
        ColorToken::Tag,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ColorToken::Accent => "Accent",
            ColorToken::AccentBright => "Accent Bright",
            ColorToken::Bg => "Canvas",
            ColorToken::BgElev => "Sidebar",
            ColorToken::RibbonBg => "Ribbon / Bar",
            ColorToken::Border => "Border",
            ColorToken::Text => "Text",
            ColorToken::Muted => "Muted",
            ColorToken::Tag => "Tags",
        }
    }

    pub fn get(self, p: &gph_core::ThemePalette) -> &str {
        match self {
            ColorToken::Accent => &p.accent,
            ColorToken::AccentBright => &p.accent_bright,
            ColorToken::Bg => &p.bg,
            ColorToken::BgElev => &p.bg_elev,
            ColorToken::RibbonBg => &p.ribbon_bg,
            ColorToken::Border => &p.border,
            ColorToken::Text => &p.text,
            ColorToken::Muted => &p.muted,
            ColorToken::Tag => &p.tag,
        }
    }

    pub fn get_mut(self, p: &mut gph_core::ThemePalette) -> &mut String {
        match self {
            ColorToken::Accent => &mut p.accent,
            ColorToken::AccentBright => &mut p.accent_bright,
            ColorToken::Bg => &mut p.bg,
            ColorToken::BgElev => &mut p.bg_elev,
            ColorToken::RibbonBg => &mut p.ribbon_bg,
            ColorToken::Border => &mut p.border,
            ColorToken::Text => &mut p.text,
            ColorToken::Muted => &mut p.muted,
            ColorToken::Tag => &mut p.tag,
        }
    }
}
