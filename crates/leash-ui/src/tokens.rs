//! Leash design tokens: palette, OKLCH identity hues, sigils, kind marks,
//! evidence grades, agent states, size classes, and motion settings.
//!
//! Ported from `design/mock/leashkit.py` and `design/SPEC.md` §4.7, §5.4–5.6.
//! Pure data and deterministic math with no I/O or wall-clock access.

use std::fmt;

/// Errors returned when parsing or validating design token values.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TokenError {
    /// A hex color string did not have the form `#rrggbb` or `#rrggbbaa`.
    InvalidHexColor(String),
}

impl fmt::Display for TokenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidHexColor(raw) => {
                write!(
                    f,
                    "invalid hex color '{raw}': expected #rrggbb or #rrggbbaa"
                )
            }
        }
    }
}

impl std::error::Error for TokenError {}

/// Straight sRGB RGBA color with 8-bit channels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Rgba {
    /// Construct an opaque color (`a = 255`).
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    /// Construct a color with explicit alpha.
    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    /// Parse `#rrggbb` or `#rrggbbaa` (ASCII hex, case-insensitive).
    pub fn parse_hex(input: &str) -> Result<Self, TokenError> {
        let hex = input
            .strip_prefix('#')
            .ok_or_else(|| TokenError::InvalidHexColor(input.to_owned()))?;
        let bytes = hex.as_bytes();
        if (bytes.len() != 6 && bytes.len() != 8) || !bytes.iter().all(u8::is_ascii_hexdigit) {
            return Err(TokenError::InvalidHexColor(input.to_owned()));
        }
        let parse_pair = |idx: usize| -> Result<u8, TokenError> {
            let slice = std::str::from_utf8(&bytes[idx..idx + 2])
                .map_err(|_| TokenError::InvalidHexColor(input.to_owned()))?;
            u8::from_str_radix(slice, 16).map_err(|_| TokenError::InvalidHexColor(input.to_owned()))
        };
        let r = parse_pair(0)?;
        let g = parse_pair(2)?;
        let b = parse_pair(4)?;
        let a = if bytes.len() == 8 {
            parse_pair(6)?
        } else {
            255
        };
        Ok(Self { r, g, b, a })
    }

    /// Format as lowercase `#rrggbb` when opaque, or `#rrggbbaa` when translucent.
    pub fn to_hex(self) -> String {
        if self.a == 255 {
            format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
        } else {
            format!("#{:02x}{:02x}{:02x}{:02x}", self.r, self.g, self.b, self.a)
        }
    }
}

impl fmt::Display for Rgba {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_hex())
    }
}

/// Convert OKLCH (`l` in `[0, 1]`, chroma `c >= 0`, hue `h_deg` in degrees)
/// to gamut-clipped sRGB, matching `design/mock/leashkit.py::oklch`.
pub fn oklch(l: f64, c: f64, h_deg: f64) -> Rgba {
    let rad = h_deg.to_radians();
    let a = c * rad.cos();
    let b = c * rad.sin();

    let l_ = l + 0.3963377774 * a + 0.2158037573 * b;
    let m_ = l - 0.1055613458 * a - 0.0638541728 * b;
    let s_ = l - 0.0894841775 * a - 1.2914855480 * b;

    let l3 = l_ * l_ * l_;
    let m3 = m_ * m_ * m_;
    let s3 = s_ * s_ * s_;

    let r_lin = 4.0767416621 * l3 - 3.3077115913 * m3 + 0.2309699292 * s3;
    let g_lin = -1.2684380046 * l3 + 2.6097574011 * m3 - 0.3413193965 * s3;
    let b_lin = -0.0041960863 * l3 - 0.7034186147 * m3 + 1.7076147010 * s3;

    Rgba::rgb(encode_srgb(r_lin), encode_srgb(g_lin), encode_srgb(b_lin))
}

fn encode_srgb(linear: f64) -> u8 {
    let clamped = linear.clamp(0.0, 1.0);
    let encoded = if clamped <= 0.0031308 {
        12.92 * clamped
    } else {
        1.055 * clamped.powf(1.0 / 2.4) - 0.055
    };
    (255.0 * encoded).round_ties_even().clamp(0.0, 255.0) as u8
}

/// Linear mix of two colors in encoded sRGB (`t = 0.0` returns `a`, `t = 1.0` returns `b`).
pub fn mix(a: Rgba, b: Rgba, t: f64) -> Rgba {
    let blend = |x: u8, y: u8| -> u8 {
        let xf = f64::from(x);
        let yf = f64::from(y);
        (xf + (yf - xf) * t).round_ties_even().clamp(0.0, 255.0) as u8
    };
    Rgba::new(
        blend(a.r, b.r),
        blend(a.g, b.g),
        blend(a.b, b.b),
        blend(a.a, b.a),
    )
}

/// The Leash page palette, following `<nocturne/page_palette.h>` roles plus
/// Leash's semantic and tinted-ground tokens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    pub ink: Rgba,
    pub deep: Rgba,
    pub raised: Rgba,
    pub line: Rgba,
    pub faint: Rgba,
    pub dim: Rgba,
    pub text: Rgba,
    pub bright: Rgba,
    pub mint: Rgba,
    pub lilac: Rgba,
    pub amber: Rgba,
    pub rose: Rgba,
    pub sky: Rgba,
    pub good: Rgba,
    pub warn: Rgba,
    pub bad: Rgba,
    pub add_bg: Rgba,
    pub del_bg: Rgba,
    pub sel_bg: Rgba,
    pub hold_bg: Rgba,
    pub glass: Rgba,
}

impl Palette {
    /// Look up a palette color by its canonical role name (as in `leashkit.P`).
    pub fn by_name(&self, name: &str) -> Option<Rgba> {
        match name {
            "ink" => Some(self.ink),
            "deep" => Some(self.deep),
            "raised" => Some(self.raised),
            "line" => Some(self.line),
            "faint" => Some(self.faint),
            "dim" => Some(self.dim),
            "text" => Some(self.text),
            "bright" => Some(self.bright),
            "mint" => Some(self.mint),
            "lilac" => Some(self.lilac),
            "amber" => Some(self.amber),
            "rose" => Some(self.rose),
            "sky" => Some(self.sky),
            "good" => Some(self.good),
            "warn" => Some(self.warn),
            "bad" => Some(self.bad),
            "add_bg" => Some(self.add_bg),
            "del_bg" => Some(self.del_bg),
            "sel_bg" => Some(self.sel_bg),
            "hold_bg" => Some(self.hold_bg),
            "glass" => Some(self.glass),
            _ => None,
        }
    }
}

/// The default `leash` palette (`design/mock/leashkit.py::P`).
pub const LEASH_PALETTE: Palette = Palette {
    ink: Rgba::rgb(0x0a, 0x0d, 0x14),
    deep: Rgba::rgb(0x0e, 0x12, 0x1b),
    raised: Rgba::rgb(0x15, 0x1a, 0x26),
    line: Rgba::rgb(0x25, 0x2c, 0x3d),
    faint: Rgba::rgb(0x39, 0x42, 0x58),
    dim: Rgba::rgb(0x68, 0x74, 0x8f),
    text: Rgba::rgb(0xb4, 0xbf, 0xd6),
    bright: Rgba::rgb(0xee, 0xf2, 0xfb),
    mint: Rgba::rgb(0x7f, 0xe0, 0xc0),
    lilac: Rgba::rgb(0xb9, 0xa3, 0xf5),
    amber: Rgba::rgb(0xe8, 0xb8, 0x6d),
    rose: Rgba::rgb(0xe8, 0x8a, 0x9a),
    sky: Rgba::rgb(0x6f, 0xb7, 0xe9),
    good: Rgba::rgb(0x7f, 0xd1, 0xa6),
    warn: Rgba::rgb(0xe2, 0xb4, 0x6a),
    bad: Rgba::rgb(0xe0, 0x7a, 0x86),
    add_bg: Rgba::rgb(0x10, 0x26, 0x1f),
    del_bg: Rgba::rgb(0x2a, 0x15, 0x1b),
    sel_bg: Rgba::rgb(0x1b, 0x22, 0x33),
    hold_bg: Rgba::rgb(0x2a, 0x18, 0x20),
    glass: Rgba::new(0x0e, 0x12, 0x1b, 0xd9),
};

/// Stable single-cell agent sigils (`design/mock/leashkit.py::SIGILS`).
pub const SIGILS: [&str; 12] = ["◆", "●", "▲", "■", "⬢", "◈", "▼", "◐", "◉", "⬣", "◇", "○"];

/// Sigil for the chief of staff (neutral bright white, speaks for the operator).
pub const CHIEF_SIGIL: &str = "★";

/// Hollow mark used for human players (SPEC §5.4: hollow marks are people, solid are agents).
pub const HUMAN_SIGIL: &str = "○";

/// Golden-angle step in degrees used after the initial hand-spaced hues.
pub const GOLDEN_ANGLE_DEG: f64 = 137.508;

/// Default seed hue in degrees for identity palette generation.
pub const DEFAULT_SEED_HUE_DEG: f64 = 165.0;

/// Hand-spaced hues for the first eight agents (`design/mock/leashkit.py::HUES`).
pub const HAND_SPACED_HUES_DEG: [f64; 8] = [165.0, 75.0, 235.0, 320.0, 25.0, 130.0, 280.0, 200.0];

/// Visual identity of an agent: sigil plus three OKLCH-derived color tiers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AgentIdentity {
    pub sigil: &'static str,
    pub hue: Rgba,
    pub dim: Rgba,
    pub ground: Rgba,
}

/// Chief-of-staff identity (bright neutral, distinct from pack agent hues).
pub const CHIEF_IDENTITY: AgentIdentity = AgentIdentity {
    sigil: CHIEF_SIGIL,
    hue: LEASH_PALETTE.bright,
    dim: LEASH_PALETTE.dim,
    ground: LEASH_PALETTE.raised,
};

/// Derive an agent's lifelong identity from its stable ordinal using the default seed hue.
pub fn agent_identity(ordinal: usize) -> AgentIdentity {
    agent_identity_with_seed(ordinal, DEFAULT_SEED_HUE_DEG)
}

/// Derive an agent's visual identity from its stable ordinal and seed hue.
pub fn agent_identity_with_seed(ordinal: usize, seed_hue_deg: f64) -> AgentIdentity {
    let hue_deg = if ordinal < HAND_SPACED_HUES_DEG.len() {
        HAND_SPACED_HUES_DEG[ordinal]
    } else {
        (seed_hue_deg + (ordinal as f64) * GOLDEN_ANGLE_DEG).rem_euclid(360.0)
    };
    AgentIdentity {
        sigil: SIGILS[ordinal % SIGILS.len()],
        hue: oklch(0.80, 0.115, hue_deg),
        dim: oklch(0.52, 0.075, hue_deg),
        ground: oklch(0.24, 0.035, hue_deg),
    }
}

/// Visual event/record kinds (Shape = what, SPEC §5.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum KindToken {
    Prompt,
    Prose,
    Think,
    Tool,
    Shell,
    Edit,
    Wire,
    Net,
    Os,
    Hold,
    Msg,
    Plan,
    Usage,
    Memory,
    Record,
    Git,
    Result,
}

impl KindToken {
    /// All seventeen visual event kinds in specification order.
    pub const ALL: [Self; 17] = [
        Self::Prompt,
        Self::Prose,
        Self::Think,
        Self::Tool,
        Self::Shell,
        Self::Edit,
        Self::Wire,
        Self::Net,
        Self::Os,
        Self::Hold,
        Self::Msg,
        Self::Plan,
        Self::Usage,
        Self::Memory,
        Self::Record,
        Self::Git,
        Self::Result,
    ];

    /// Canonical key name matching `design/mock/leashkit.py::MARK`.
    pub const fn key(self) -> &'static str {
        match self {
            Self::Prompt => "prompt",
            Self::Prose => "prose",
            Self::Think => "think",
            Self::Tool => "tool",
            Self::Shell => "shell",
            Self::Edit => "edit",
            Self::Wire => "wire",
            Self::Net => "net",
            Self::Os => "os",
            Self::Hold => "hold",
            Self::Msg => "msg",
            Self::Plan => "plan",
            Self::Usage => "usage",
            Self::Memory => "memory",
            Self::Record => "record",
            Self::Git => "git",
            Self::Result => "result",
        }
    }

    /// Single-cell glyph for this kind (`design/mock/leashkit.py::MARK`).
    pub const fn mark(self) -> &'static str {
        match self {
            Self::Prompt => "❯",
            Self::Prose => "¶",
            Self::Think => "∴",
            Self::Tool => "ƒ",
            Self::Shell => "$",
            Self::Edit => "±",
            Self::Wire => "⇄",
            Self::Net => "⌁",
            Self::Os => "⚙",
            Self::Hold => "⚑",
            Self::Msg => "»",
            Self::Plan => "≡",
            Self::Usage => "Σ",
            Self::Memory => "⊛",
            Self::Record => "§",
            Self::Git => "⎇",
            Self::Result => "↳",
        }
    }

    /// Default foreground color for this kind from `palette` (`leashkit.KIND_INK`).
    pub const fn ink(self, palette: &Palette) -> Rgba {
        match self {
            Self::Prompt | Self::Msg => palette.bright,
            Self::Prose | Self::Plan => palette.text,
            Self::Think | Self::Os | Self::Usage | Self::Result => palette.dim,
            Self::Tool | Self::Memory => palette.lilac,
            Self::Shell | Self::Git => palette.amber,
            Self::Edit => palette.mint,
            Self::Wire | Self::Net => palette.sky,
            Self::Hold => palette.rose,
            Self::Record => palette.good,
        }
    }
}

/// Visual evidence grades (Finish = how sure, SPEC §4.7).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GradeToken {
    Observed,
    Held,
    Signed,
    Witnessed,
    Gap,
    Failed,
}

impl GradeToken {
    /// All six evidence grades.
    pub const ALL: [Self; 6] = [
        Self::Observed,
        Self::Held,
        Self::Signed,
        Self::Witnessed,
        Self::Gap,
        Self::Failed,
    ];

    /// Canonical key name matching `design/mock/leashkit.py::GRADE`.
    pub const fn key(self) -> &'static str {
        match self {
            Self::Observed => "observed",
            Self::Held => "held",
            Self::Signed => "signed",
            Self::Witnessed => "witnessed",
            Self::Gap => "gap",
            Self::Failed => "failed",
        }
    }

    /// Grade mark shown beside assertions (`design/mock/leashkit.py::GRADE`).
    pub const fn mark(self) -> &'static str {
        match self {
            Self::Observed => "·",
            Self::Held => "▪",
            Self::Signed => "✓",
            Self::Witnessed => "✓✓",
            Self::Gap => "?",
            Self::Failed => "✗",
        }
    }

    /// Foreground color for this grade from `palette`.
    pub const fn ink(self, palette: &Palette) -> Rgba {
        match self {
            Self::Observed => palette.dim,
            Self::Held => palette.text,
            Self::Signed => palette.good,
            Self::Witnessed => palette.mint,
            Self::Gap => palette.warn,
            Self::Failed => palette.bad,
        }
    }
}

/// Visual styling for agent runtime states (`design/mock/world.py::STATE_INK`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AgentStateToken {
    Working,
    Waiting,
    Held,
    Idle,
    Listening,
    Done,
}

impl AgentStateToken {
    pub const fn key(self) -> &'static str {
        match self {
            Self::Working => "working",
            Self::Waiting => "waiting",
            Self::Held => "held",
            Self::Idle => "idle",
            Self::Listening => "listening",
            Self::Done => "done",
        }
    }

    pub const fn ink(self, palette: &Palette) -> Rgba {
        match self {
            Self::Working => palette.mint,
            Self::Waiting => palette.amber,
            Self::Held => palette.rose,
            Self::Idle | Self::Done => palette.dim,
            Self::Listening => palette.bright,
        }
    }
}

/// Minimum supported terminal dimensions (SPEC §5.6, INV-22).
pub const MIN_COLUMNS: u16 = 80;
pub const MIN_ROWS: u16 = 25;

/// Breakpoints matching `design/SPEC.md` §5.6 and `design/mock/leashkit.py`.
pub const COMPACT_THRESHOLD_COLUMNS: u16 = 120;
pub const STANDING_LENS_THRESHOLD_COLUMNS: u16 = 150;
pub const WIDE_THRESHOLD_COLUMNS: u16 = 160;
pub const SHORT_THRESHOLD_ROWS: u16 = 36;
pub const TIGHT_THRESHOLD_ROWS: u16 = 46;
pub const TALL_THRESHOLD_ROWS: u16 = 56;

/// Required golden-frame sizes from `design/MILESTONES.md`.
pub const GOLDEN_SIZES: [(u16, u16); 4] = [(84, 26), (124, 38), (160, 48), (200, 56)];

/// Horizontal size class (SPEC §5.6).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WidthClass {
    /// 80 to 119 columns.
    Compact,
    /// 120 to 159 columns.
    Regular,
    /// 160 columns and up.
    Wide,
}

/// Vertical size class (SPEC §5.6).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HeightClass {
    /// 25 to 35 rows.
    Short,
    /// 36 to 55 rows.
    Regular,
    /// 56 rows and up.
    Tall,
}

/// Classified viewport dimensions and folding flags.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SizeClass {
    pub columns: u16,
    pub rows: u16,
    pub width: WidthClass,
    pub height: HeightClass,
}

impl SizeClass {
    /// Classify terminal dimensions according to SPEC §5.6 and `leashkit.py`.
    pub const fn classify(columns: u16, rows: u16) -> Self {
        let width = if columns < COMPACT_THRESHOLD_COLUMNS {
            WidthClass::Compact
        } else if columns < WIDE_THRESHOLD_COLUMNS {
            WidthClass::Regular
        } else {
            WidthClass::Wide
        };
        let height = if rows < SHORT_THRESHOLD_ROWS {
            HeightClass::Short
        } else if rows < TALL_THRESHOLD_ROWS {
            HeightClass::Regular
        } else {
            HeightClass::Tall
        };
        Self {
            columns,
            rows,
            width,
            height,
        }
    }

    /// Clamp dimensions to the minimum supported viewport (80 × 25).
    pub const fn clamp_viewport(columns: u16, rows: u16) -> (u16, u16) {
        let c = if columns < MIN_COLUMNS {
            MIN_COLUMNS
        } else {
            columns
        };
        let r = if rows < MIN_ROWS { MIN_ROWS } else { rows };
        (c, r)
    }

    /// True when `/view/columns < 120` (`leashkit.COMPACT`).
    pub const fn is_compact(self) -> bool {
        self.columns < COMPACT_THRESHOLD_COLUMNS
    }

    /// True when `/view/columns < 150` (`leashkit.BELOW_WIDE`: standing lens folds to sheet).
    pub const fn is_below_wide(self) -> bool {
        self.columns < STANDING_LENS_THRESHOLD_COLUMNS
    }

    /// True when `/view/rows < 36` (`leashkit.SHORT`: detail panels fold).
    pub const fn is_short(self) -> bool {
        self.rows < SHORT_THRESHOLD_ROWS
    }

    /// True when `/view/rows < 46` (`leashkit.TIGHT`: lists lose spacer rows).
    pub const fn is_tight(self) -> bool {
        self.rows < TIGHT_THRESHOLD_ROWS
    }

    /// True when `/view/rows >= 56` (feeds gain a second shelf).
    pub const fn is_tall(self) -> bool {
        self.rows >= TALL_THRESHOLD_ROWS
    }
}

/// User motion preference (SPEC §5.5, INV-24).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum MotionSetting {
    /// Full arrivals and ambient motion.
    #[default]
    Full,
    /// Arrivals only; no ambient motion.
    Reduced,
    /// No animation; first frame equals the settled frame.
    Still,
}

impl MotionSetting {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::Reduced => "reduced",
            Self::Still => "still",
        }
    }
}

/// Return true if `ch` is a single-cell (narrow/neutral, non-combining, non-control, non-wide)
/// Unicode scalar suitable for a Leash glyph mark.
pub const fn is_single_cell_scalar(ch: char) -> bool {
    let cp = ch as u32;
    // Reject ASCII/C1 controls and DEL.
    if cp < 0x20 || (cp >= 0x7f && cp <= 0x9f) {
        return false;
    }
    // Reject combining marks (general common blocks) and zero-width joiners/selectors.
    if (cp >= 0x0300 && cp <= 0x036f)
        || (cp >= 0x1ab0 && cp <= 0x1aff)
        || (cp >= 0x1dc0 && cp <= 0x1dff)
        || (cp >= 0x200b && cp <= 0x200f)
        || (cp >= 0x20d0 && cp <= 0x20ff)
        || (cp >= 0xfe00 && cp <= 0xfe0f)
        || (cp >= 0xfe20 && cp <= 0xfe2f)
    {
        return false;
    }
    // Reject East Asian Wide / Emoji presentation blocks.
    if (cp >= 0x1100 && cp <= 0x115f)
        || (cp >= 0x2e80 && cp <= 0xa4cf)
        || (cp >= 0xac00 && cp <= 0xd7a3)
        || (cp >= 0xf900 && cp <= 0xfaff)
        || (cp >= 0xfe10 && cp <= 0xfe19)
        || (cp >= 0xfe30 && cp <= 0xfe6f)
        || (cp >= 0xff00 && cp <= 0xff60)
        || (cp >= 0xffe0 && cp <= 0xffe6)
        || cp >= 0x1f000
    {
        return false;
    }
    true
}

/// Measure display cell width of a Leash mark string composed of single-cell scalars.
/// Returns `None` if the string is empty or contains any non-single-cell scalar.
pub fn measure_mark_cells(mark: &str) -> Option<usize> {
    if mark.is_empty() {
        return None;
    }
    let mut cells = 0usize;
    for ch in mark.chars() {
        if !is_single_cell_scalar(ch) {
            return None;
        }
        cells += 1;
    }
    Some(cells)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_matches_mock_kit_hex_values() {
        let expected = [
            ("ink", "#0a0d14"),
            ("deep", "#0e121b"),
            ("raised", "#151a26"),
            ("line", "#252c3d"),
            ("faint", "#394258"),
            ("dim", "#68748f"),
            ("text", "#b4bfd6"),
            ("bright", "#eef2fb"),
            ("mint", "#7fe0c0"),
            ("lilac", "#b9a3f5"),
            ("amber", "#e8b86d"),
            ("rose", "#e88a9a"),
            ("sky", "#6fb7e9"),
            ("good", "#7fd1a6"),
            ("warn", "#e2b46a"),
            ("bad", "#e07a86"),
            ("add_bg", "#10261f"),
            ("del_bg", "#2a151b"),
            ("sel_bg", "#1b2233"),
            ("hold_bg", "#2a1820"),
            ("glass", "#0e121bd9"),
        ];
        for (name, hex) in expected {
            let color = LEASH_PALETTE
                .by_name(name)
                .unwrap_or_else(|| panic!("missing palette role {name}"));
            assert_eq!(color.to_hex(), hex, "palette role {name}");
            assert_eq!(Rgba::parse_hex(hex).unwrap(), color);
        }
        assert!(LEASH_PALETTE.by_name("unknown").is_none());
    }

    #[test]
    fn hex_parsing_rejects_invalid_inputs() {
        for bad in [
            "",
            "0a0d14",
            "#123",
            "#12345",
            "#1234567",
            "#zzzzzz",
            "#+1+2+3",
            "#-10203",
            "#0a0d14ff00",
        ] {
            assert!(
                Rgba::parse_hex(bad).is_err(),
                "expected invalid hex color for {bad:?}"
            );
        }
    }

    #[test]
    fn oklch_identities_match_mock_kit_exact_hex() {
        // Exact reference vectors from design/mock/leashkit.py::identity(0..12).
        let expected = [
            (0, "◆", "#6ed5ab", "#3a775e", "#0d251b"),
            (1, "●", "#e9b364", "#826235", "#291d0b"),
            (2, "▲", "#6cc9fd", "#39708e", "#0d222d"),
            (3, "■", "#dfa5ec", "#7c5b84", "#271a2a"),
            (4, "⬢", "#ffa098", "#8f5753", "#2e1817"),
            (5, "◈", "#a5cd7c", "#5b7243", "#1a2310"),
            (6, "▼", "#afb5ff", "#606494", "#1c1d30"),
            (7, "◐", "#4dd4db", "#27767a", "#062426"),
            (8, "◉", "#54d6c7", "#2b776f", "#072521"),
            (9, "⬣", "#e1a5e9", "#7e5a82", "#271a29"),
            (10, "◇", "#cfc063", "#736a34", "#23200b"),
            (11, "○", "#70c8ff", "#3b6f8f", "#0e222e"),
        ];
        for (ordinal, sigil, hue, dim, ground) in expected {
            let ident = agent_identity(ordinal);
            assert_eq!(ident.sigil, sigil, "ordinal {ordinal} sigil");
            assert_eq!(ident.hue.to_hex(), hue, "ordinal {ordinal} hue");
            assert_eq!(ident.dim.to_hex(), dim, "ordinal {ordinal} dim");
            assert_eq!(ident.ground.to_hex(), ground, "ordinal {ordinal} ground");
        }
        assert_eq!(CHIEF_IDENTITY.sigil, "★");
        assert_eq!(CHIEF_IDENTITY.hue, LEASH_PALETTE.bright);
        assert_eq!(CHIEF_IDENTITY.dim, LEASH_PALETTE.dim);
        assert_eq!(CHIEF_IDENTITY.ground, LEASH_PALETTE.raised);
    }

    #[test]
    fn mix_matches_mock_kit() {
        assert_eq!(
            mix(LEASH_PALETTE.ink, LEASH_PALETTE.bright, 0.5).to_hex(),
            "#7c8088"
        );
        assert_eq!(
            mix(LEASH_PALETTE.mint, LEASH_PALETTE.rose, 0.0),
            LEASH_PALETTE.mint
        );
        assert_eq!(
            mix(LEASH_PALETTE.mint, LEASH_PALETTE.rose, 1.0),
            LEASH_PALETTE.rose
        );
    }

    #[test]
    fn kind_marks_and_inks_match_mock_kit_and_measure_one_cell() {
        let expected = [
            (KindToken::Prompt, "prompt", "❯", LEASH_PALETTE.bright),
            (KindToken::Prose, "prose", "¶", LEASH_PALETTE.text),
            (KindToken::Think, "think", "∴", LEASH_PALETTE.dim),
            (KindToken::Tool, "tool", "ƒ", LEASH_PALETTE.lilac),
            (KindToken::Shell, "shell", "$", LEASH_PALETTE.amber),
            (KindToken::Edit, "edit", "±", LEASH_PALETTE.mint),
            (KindToken::Wire, "wire", "⇄", LEASH_PALETTE.sky),
            (KindToken::Net, "net", "⌁", LEASH_PALETTE.sky),
            (KindToken::Os, "os", "⚙", LEASH_PALETTE.dim),
            (KindToken::Hold, "hold", "⚑", LEASH_PALETTE.rose),
            (KindToken::Msg, "msg", "»", LEASH_PALETTE.bright),
            (KindToken::Plan, "plan", "≡", LEASH_PALETTE.text),
            (KindToken::Usage, "usage", "Σ", LEASH_PALETTE.dim),
            (KindToken::Memory, "memory", "⊛", LEASH_PALETTE.lilac),
            (KindToken::Record, "record", "§", LEASH_PALETTE.good),
            (KindToken::Git, "git", "⎇", LEASH_PALETTE.amber),
            (KindToken::Result, "result", "↳", LEASH_PALETTE.dim),
        ];
        assert_eq!(expected.len(), KindToken::ALL.len());
        for (kind, key, mark, ink) in expected {
            assert_eq!(kind.key(), key);
            assert_eq!(kind.mark(), mark);
            assert_eq!(kind.ink(&LEASH_PALETTE), ink);
            assert_eq!(
                measure_mark_cells(kind.mark()),
                Some(1),
                "kind mark {:?} must measure 1 cell",
                kind.mark()
            );
        }
    }

    #[test]
    fn sigils_and_grades_match_mock_kit_and_cell_widths() {
        for sigil in SIGILS {
            assert_eq!(
                measure_mark_cells(sigil),
                Some(1),
                "sigil {sigil:?} must measure 1 cell"
            );
        }
        assert_eq!(measure_mark_cells(CHIEF_SIGIL), Some(1));
        assert_eq!(measure_mark_cells(HUMAN_SIGIL), Some(1));

        let expected_grades = [
            (GradeToken::Observed, "observed", "·", LEASH_PALETTE.dim, 1),
            (GradeToken::Held, "held", "▪", LEASH_PALETTE.text, 1),
            (GradeToken::Signed, "signed", "✓", LEASH_PALETTE.good, 1),
            (
                GradeToken::Witnessed,
                "witnessed",
                "✓✓",
                LEASH_PALETTE.mint,
                2,
            ),
            (GradeToken::Gap, "gap", "?", LEASH_PALETTE.warn, 1),
            (GradeToken::Failed, "failed", "✗", LEASH_PALETTE.bad, 1),
        ];
        assert_eq!(expected_grades.len(), GradeToken::ALL.len());
        for (grade, key, mark, ink, cells) in expected_grades {
            assert_eq!(grade.key(), key);
            assert_eq!(grade.mark(), mark);
            assert_eq!(grade.ink(&LEASH_PALETTE), ink);
            assert_eq!(
                measure_mark_cells(grade.mark()),
                Some(cells),
                "grade mark {:?} must measure {cells} cell(s)",
                grade.mark()
            );
        }
    }

    #[test]
    fn size_classes_match_spec_breakpoints() {
        let compact_short = SizeClass::classify(84, 26);
        assert_eq!(compact_short.width, WidthClass::Compact);
        assert_eq!(compact_short.height, HeightClass::Short);
        assert!(compact_short.is_compact());
        assert!(compact_short.is_below_wide());
        assert!(compact_short.is_short());
        assert!(compact_short.is_tight());
        assert!(!compact_short.is_tall());

        let regular = SizeClass::classify(124, 38);
        assert_eq!(regular.width, WidthClass::Regular);
        assert_eq!(regular.height, HeightClass::Regular);
        assert!(!regular.is_compact());
        assert!(regular.is_below_wide());
        assert!(!regular.is_short());
        assert!(regular.is_tight());
        assert!(!regular.is_tall());

        let below_wide_boundary = SizeClass::classify(150, 46);
        assert_eq!(below_wide_boundary.width, WidthClass::Regular);
        assert!(!below_wide_boundary.is_below_wide());
        assert!(!below_wide_boundary.is_tight());

        let wide = SizeClass::classify(160, 48);
        assert_eq!(wide.width, WidthClass::Wide);
        assert_eq!(wide.height, HeightClass::Regular);
        assert!(!wide.is_compact());
        assert!(!wide.is_below_wide());
        assert!(!wide.is_short());
        assert!(!wide.is_tight());
        assert!(!wide.is_tall());

        let tall = SizeClass::classify(200, 56);
        assert_eq!(tall.width, WidthClass::Wide);
        assert_eq!(tall.height, HeightClass::Tall);
        assert!(tall.is_tall());

        assert_eq!(SizeClass::clamp_viewport(40, 10), (80, 25));
        assert_eq!(SizeClass::clamp_viewport(120, 40), (120, 40));
    }
}
