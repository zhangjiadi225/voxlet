//! Pixel-native virtual-grid rasterizer for crisp speech bubbles and animated emotion bursts.
//!
//! Renders directly into the low-resolution virtual pixel buffer (`vw × vh`) so text, icons,
//! borders, tails, and burst particles share the exact pixel grid of the voxel/sprite scene.

use glam::{Mat4, Vec4};
use voxlet_sim::{ActiveEmotionBurst, ActiveSpeechBubble};

const OUTLINE_RGBA: [u8; 4] = [34, 28, 36, 255];
const FILL_RGBA: [u8; 4] = [252, 246, 228, 255];
const SHADE_RGBA: [u8; 4] = [228, 218, 194, 255];
const TEXT_RGBA: [u8; 4] = [36, 30, 38, 255];

const GLYPH_W: i32 = 5;
const GLYPH_H: i32 = 7;
const GLYPH_STEP: i32 = 6;
const LINE_STEP: i32 = 9;
const ICON_SIZE: i32 = 7;

/// Complete 5×7 pixel bitmap font for printable ASCII (`0x20..=0x7E`, 95 glyphs).
/// Each byte encodes 5 horizontal pixels in bits `4..=0` (bit 4 = leftmost column).
const FONT_5X7: [[u8; 7]; 95] = [
    // 0x20 ' '
    [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000],
    // 0x21 '!'
    [0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00000, 0b00100],
    // 0x22 '"'
    [0b01010, 0b01010, 0b01010, 0b00000, 0b00000, 0b00000, 0b00000],
    // 0x23 '#'
    [0b01010, 0b01010, 0b11111, 0b01010, 0b11111, 0b01010, 0b01010],
    // 0x24 '$'
    [0b00100, 0b01111, 0b10100, 0b01110, 0b00101, 0b11110, 0b00100],
    // 0x25 '%'
    [0b11000, 0b11001, 0b00010, 0b00100, 0b01000, 0b10011, 0b00011],
    // 0x26 '&'
    [0b01100, 0b10010, 0b10100, 0b01000, 0b10101, 0b10010, 0b01101],
    // 0x27 '\''
    [0b00100, 0b00100, 0b01000, 0b00000, 0b00000, 0b00000, 0b00000],
    // 0x28 '('
    [0b00010, 0b00100, 0b01000, 0b01000, 0b01000, 0b00100, 0b00010],
    // 0x29 ')'
    [0b01000, 0b00100, 0b00010, 0b00010, 0b00010, 0b00100, 0b01000],
    // 0x2A '*'
    [0b00000, 0b00100, 0b10101, 0b01110, 0b10101, 0b00100, 0b00000],
    // 0x2B '+'
    [0b00000, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0b00000],
    // 0x2C ','
    [0b00000, 0b00000, 0b00000, 0b00000, 0b00110, 0b00100, 0b01000],
    // 0x2D '-'
    [0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000],
    // 0x2E '.'
    [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b01100, 0b01100],
    // 0x2F '/'
    [0b00001, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b10000],
    // 0x30 '0'
    [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110],
    // 0x31 '1'
    [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
    // 0x32 '2'
    [0b01110, 0b10001, 0b00001, 0b00010, 0b00100, 0b01000, 0b11111],
    // 0x33 '3'
    [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110],
    // 0x34 '4'
    [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
    // 0x35 '5'
    [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
    // 0x36 '6'
    [0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110],
    // 0x37 '7'
    [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
    // 0x38 '8'
    [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
    // 0x39 '9'
    [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100],
    // 0x3A ':'
    [0b00000, 0b00110, 0b00110, 0b00000, 0b00110, 0b00110, 0b00000],
    // 0x3B ';'
    [0b00000, 0b00110, 0b00110, 0b00000, 0b00110, 0b00100, 0b01000],
    // 0x3C '<'
    [0b00010, 0b00100, 0b01000, 0b10000, 0b01000, 0b00100, 0b00010],
    // 0x3D '='
    [0b00000, 0b00000, 0b11111, 0b00000, 0b11111, 0b00000, 0b00000],
    // 0x3E '>'
    [0b01000, 0b00100, 0b00010, 0b00001, 0b00010, 0b00100, 0b01000],
    // 0x3F '?'
    [0b01110, 0b10001, 0b00001, 0b00010, 0b00100, 0b00000, 0b00100],
    // 0x40 '@'
    [0b01110, 0b10001, 0b10111, 0b10101, 0b10110, 0b10000, 0b01110],
    // 0x41 'A'
    [0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
    // 0x42 'B'
    [0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110],
    // 0x43 'C'
    [0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110],
    // 0x44 'D'
    [0b11100, 0b10010, 0b10001, 0b10001, 0b10001, 0b10010, 0b11100],
    // 0x45 'E'
    [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111],
    // 0x46 'F'
    [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000],
    // 0x47 'G'
    [0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01111],
    // 0x48 'H'
    [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
    // 0x49 'I'
    [0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
    // 0x4A 'J'
    [0b00111, 0b00010, 0b00010, 0b00010, 0b00010, 0b10010, 0b01100],
    // 0x4B 'K'
    [0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001],
    // 0x4C 'L'
    [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111],
    // 0x4D 'M'
    [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001],
    // 0x4E 'N'
    [0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001],
    // 0x4F 'O'
    [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
    // 0x50 'P'
    [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000],
    // 0x51 'Q'
    [0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101],
    // 0x52 'R'
    [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001],
    // 0x53 'S'
    [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110],
    // 0x54 'T'
    [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
    // 0x55 'U'
    [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
    // 0x56 'V'
    [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100],
    // 0x57 'W'
    [0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b10001],
    // 0x58 'X'
    [0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001],
    // 0x59 'Y'
    [0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100],
    // 0x5A 'Z'
    [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111],
    // 0x5B '['
    [0b01110, 0b01000, 0b01000, 0b01000, 0b01000, 0b01000, 0b01110],
    // 0x5C '\\'
    [0b10000, 0b10000, 0b01000, 0b00100, 0b00010, 0b00001, 0b00001],
    // 0x5D ']'
    [0b01110, 0b00010, 0b00010, 0b00010, 0b00010, 0b00010, 0b01110],
    // 0x5E '^'
    [0b00100, 0b01010, 0b10001, 0b00000, 0b00000, 0b00000, 0b00000],
    // 0x5F '_'
    [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b11111],
    // 0x60 '`'
    [0b01000, 0b00100, 0b00010, 0b00000, 0b00000, 0b00000, 0b00000],
    // 0x61 'a'
    [0b00000, 0b00000, 0b01110, 0b00001, 0b01111, 0b10001, 0b01111],
    // 0x62 'b'
    [0b10000, 0b10000, 0b11110, 0b10001, 0b10001, 0b10001, 0b11110],
    // 0x63 'c'
    [0b00000, 0b00000, 0b01110, 0b10000, 0b10000, 0b10001, 0b01110],
    // 0x64 'd'
    [0b00001, 0b00001, 0b01111, 0b10001, 0b10001, 0b10001, 0b01111],
    // 0x65 'e'
    [0b00000, 0b00000, 0b01110, 0b10001, 0b11111, 0b10000, 0b01110],
    // 0x66 'f'
    [0b00110, 0b01001, 0b01000, 0b11100, 0b01000, 0b01000, 0b01000],
    // 0x67 'g'
    [0b00000, 0b01111, 0b10001, 0b10001, 0b01111, 0b00001, 0b01110],
    // 0x68 'h'
    [0b10000, 0b10000, 0b11110, 0b10001, 0b10001, 0b10001, 0b10001],
    // 0x69 'i'
    [0b00100, 0b00000, 0b01100, 0b00100, 0b00100, 0b00100, 0b01110],
    // 0x6A 'j'
    [0b00010, 0b00000, 0b00110, 0b00010, 0b00010, 0b10010, 0b01100],
    // 0x6B 'k'
    [0b10000, 0b10000, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010],
    // 0x6C 'l'
    [0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
    // 0x6D 'm'
    [0b00000, 0b00000, 0b11010, 0b10101, 0b10101, 0b10101, 0b10001],
    // 0x6E 'n'
    [0b00000, 0b00000, 0b11110, 0b10001, 0b10001, 0b10001, 0b10001],
    // 0x6F 'o'
    [0b00000, 0b00000, 0b01110, 0b10001, 0b10001, 0b10001, 0b01110],
    // 0x70 'p'
    [0b00000, 0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000],
    // 0x71 'q'
    [0b00000, 0b01111, 0b10001, 0b10001, 0b01111, 0b00001, 0b00001],
    // 0x72 'r'
    [0b00000, 0b00000, 0b10110, 0b11001, 0b10000, 0b10000, 0b10000],
    // 0x73 's'
    [0b00000, 0b00000, 0b01111, 0b10000, 0b01110, 0b00001, 0b11110],
    // 0x74 't'
    [0b01000, 0b01000, 0b11100, 0b01000, 0b01000, 0b01001, 0b00110],
    // 0x75 'u'
    [0b00000, 0b00000, 0b10001, 0b10001, 0b10001, 0b10011, 0b01101],
    // 0x76 'v'
    [0b00000, 0b00000, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100],
    // 0x77 'w'
    [0b00000, 0b00000, 0b10001, 0b10001, 0b10101, 0b10101, 0b01010],
    // 0x78 'x'
    [0b00000, 0b00000, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001],
    // 0x79 'y'
    [0b00000, 0b10001, 0b10001, 0b10001, 0b01111, 0b00001, 0b01110],
    // 0x7A 'z'
    [0b00000, 0b00000, 0b11111, 0b00010, 0b00100, 0b01000, 0b11111],
    // 0x7B '{'
    [0b00010, 0b00100, 0b00100, 0b01000, 0b00100, 0b00100, 0b00010],
    // 0x7C '|'
    [0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
    // 0x7D '}'
    [0b01000, 0b00100, 0b00100, 0b00010, 0b00100, 0b00100, 0b01000],
    // 0x7E '~'
    [0b00000, 0b00000, 0b01001, 0b10110, 0b00000, 0b00000, 0b00000],
];

const FALLBACK_GLYPH: [u8; 7] = [
    0b00000, 0b01110, 0b10001, 0b10001, 0b10001, 0b01110, 0b00000,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PixelIcon {
    Sparkle,
    Heart,
    Idea,
    Error,
    Sleepy,
    Happy,
    Code,
    Music,
}

struct IconSpec {
    pattern: [&'static [u8; 7]; 7],
    outline: [u8; 3],
    primary: [u8; 3],
    highlight: [u8; 3],
}

impl PixelIcon {
    fn from_tag(tag: &str) -> Option<Self> {
        let trimmed = tag.trim();
        if trimmed.is_empty() {
            return None;
        }
        let lower = trimmed.to_ascii_lowercase();
        if lower.contains("sparkle")
            || lower.contains("star")
            || lower.contains("celebrat")
            || lower.contains("wow")
            || trimmed.contains('✨')
            || trimmed.contains('⭐')
            || trimmed.contains('🌟')
            || trimmed.contains('🎉')
        {
            Some(Self::Sparkle)
        } else if lower.contains("heart")
            || lower.contains("love")
            || lower.contains("like")
            || trimmed.contains('❤')
            || trimmed.contains('💕')
            || trimmed.contains('💖')
            || trimmed.contains('💗')
        {
            Some(Self::Heart)
        } else if lower.contains("idea")
            || lower.contains("think")
            || lower.contains("bulb")
            || trimmed.contains('💡')
            || trimmed.contains('💭')
            || trimmed.contains('🤔')
        {
            Some(Self::Idea)
        } else if lower.contains("error")
            || lower.contains("alert")
            || lower.contains("warn")
            || lower.contains("shock")
            || lower.contains("pout")
            || lower == "!"
            || trimmed.contains('❗')
            || trimmed.contains('⚠')
            || trimmed.contains('❌')
            || trimmed.contains('💢')
        {
            Some(Self::Error)
        } else if lower.contains("sleep")
            || lower.contains("tired")
            || lower == "z"
            || lower == "zzz"
            || trimmed.contains('💤')
            || trimmed.contains('😴')
        {
            Some(Self::Sleepy)
        } else if lower.contains("happy")
            || lower.contains("smile")
            || lower.contains("joy")
            || lower.contains("glad")
            || trimmed.contains('😊')
            || trimmed.contains('😄')
            || trimmed.contains('🙂')
            || trimmed.contains('😁')
            || trimmed.contains('☺')
        {
            Some(Self::Happy)
        } else if lower.contains("code")
            || lower.contains("coding")
            || lower.contains("build")
            || lower.contains("dev")
            || lower.contains("work")
            || lower.contains("rust")
            || trimmed.contains('💻')
            || trimmed.contains('🦀')
            || trimmed.contains('⚡')
            || trimmed.contains('🛠')
        {
            Some(Self::Code)
        } else if lower.contains("music")
            || lower.contains("note")
            || lower.contains("song")
            || lower.contains("sing")
            || trimmed.contains('🎵')
            || trimmed.contains('🎶')
            || trimmed.contains('🎧')
        {
            Some(Self::Music)
        } else {
            None
        }
    }

    fn spec(self) -> IconSpec {
        match self {
            Self::Sparkle => IconSpec {
                pattern: [
                    b"...c...",
                    b"..oco..",
                    b".ochco.",
                    b"cchhhcc",
                    b".ochco.",
                    b"..oco..",
                    b"...c...",
                ],
                outline: [168, 108, 18],
                primary: [250, 204, 46],
                highlight: [255, 252, 214],
            },
            Self::Heart => IconSpec {
                pattern: [
                    b".oo.oo.",
                    b"ohcocco",
                    b"occccco",
                    b"occccco",
                    b".occco.",
                    b"..oco..",
                    b"...o...",
                ],
                outline: [118, 20, 36],
                primary: [230, 56, 82],
                highlight: [255, 174, 188],
            },
            Self::Idea => IconSpec {
                pattern: [
                    b"..ooo..",
                    b".ohcco.",
                    b"ohcccco",
                    b".occco.",
                    b"..oco..",
                    b"..ooo..",
                    b"...o...",
                ],
                outline: [108, 78, 22],
                primary: [248, 202, 48],
                highlight: [255, 252, 212],
            },
            Self::Error => IconSpec {
                pattern: [
                    b".ooooo.",
                    b".ochco.",
                    b"..oco..",
                    b"..ooo..",
                    b".......",
                    b"..oco..",
                    b"..ooo..",
                ],
                outline: [96, 18, 22],
                primary: [228, 52, 56],
                highlight: [255, 220, 216],
            },
            Self::Sleepy => IconSpec {
                pattern: [
                    b"ooooooo",
                    b"ochhhco",
                    b"...oco.",
                    b"..oco..",
                    b".oco...",
                    b"occccco",
                    b"ooooooo",
                ],
                outline: [36, 52, 108],
                primary: [92, 134, 228],
                highlight: [206, 226, 255],
            },
            Self::Happy => IconSpec {
                pattern: [
                    b"..ooo..",
                    b".ohcco.",
                    b"ocococo",
                    b"occccco",
                    b"ocoooco",
                    b".occco.",
                    b"..ooo..",
                ],
                outline: [64, 42, 24],
                primary: [248, 198, 56],
                highlight: [255, 246, 198],
            },
            Self::Code => IconSpec {
                pattern: [
                    b".......",
                    b"..c.c..",
                    b".ch.hc.",
                    b"ch...hc",
                    b".co.oc.",
                    b"..o.o..",
                    b".......",
                ],
                outline: [20, 74, 82],
                primary: [46, 194, 178],
                highlight: [192, 252, 242],
            },
            Self::Music => IconSpec {
                pattern: [
                    b"...ooo.",
                    b"...oco.",
                    b"...occo",
                    b"...oc.o",
                    b".oooc..",
                    b"ohcco..",
                    b".ooo...",
                ],
                outline: [64, 28, 108],
                primary: [168, 92, 236],
                highlight: [234, 202, 255],
            },
        }
    }
}

struct OverlayCanvas<'a> {
    rgba: &'a mut [u8],
    width: u32,
    height: u32,
    dirty: Option<[u32; 4]>,
}

impl OverlayCanvas<'_> {
    fn put_px(&mut self, x: i32, y: i32, rgba: [u8; 4]) {
        if x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 || rgba[3] == 0 {
            return;
        }
        let (x, y) = (x as u32, y as u32);
        let rect = self.dirty.get_or_insert([x, y, x + 1, y + 1]);
        rect[0] = rect[0].min(x);
        rect[1] = rect[1].min(y);
        rect[2] = rect[2].max(x + 1);
        rect[3] = rect[3].max(y + 1);

        let buf = &mut self.rgba;
        let idx = ((y as usize) * (self.width as usize) + (x as usize)) * 4;
        if rgba[3] == 255 || buf[idx + 3] == 0 {
            buf[idx..idx + 4].copy_from_slice(&rgba);
            return;
        }
        let sa = rgba[3] as f32 / 255.0;
        let da = buf[idx + 3] as f32 / 255.0;
        let out_a = sa + da * (1.0 - sa);
        if out_a > 1e-5 {
            for c in 0..3 {
                let src = rgba[c] as f32 / 255.0;
                let dst = buf[idx + c] as f32 / 255.0;
                let out_c = (src * sa + dst * da * (1.0 - sa)) / out_a;
                buf[idx + c] = (out_c.clamp(0.0, 1.0) * 255.0).round() as u8;
            }
            buf[idx + 3] = (out_a.clamp(0.0, 1.0) * 255.0).round() as u8;
        }
    }
}

fn draw_icon(canvas: &mut OverlayCanvas<'_>, ox: i32, oy: i32, icon: PixelIcon, alpha: f32) {
    let a = (alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
    if a == 0 {
        return;
    }
    let spec = icon.spec();
    for (row_idx, row) in spec.pattern.iter().enumerate() {
        for (col_idx, &ch) in row.iter().enumerate() {
            let rgb = match ch {
                b'o' => spec.outline,
                b'c' => spec.primary,
                b'h' => spec.highlight,
                _ => continue,
            };
            canvas.put_px(
                ox + col_idx as i32,
                oy + row_idx as i32,
                [rgb[0], rgb[1], rgb[2], a],
            );
        }
    }
}

fn glyph_bitmap(ch: char) -> &'static [u8; 7] {
    let code = ch as u32;
    if (0x20..=0x7E).contains(&code) {
        &FONT_5X7[(code - 0x20) as usize]
    } else {
        &FALLBACK_GLYPH
    }
}

fn draw_text_line(canvas: &mut OverlayCanvas<'_>, ox: i32, oy: i32, line: &str, rgba: [u8; 4]) {
    let mut cx = ox;
    for ch in line.chars() {
        let bmp = glyph_bitmap(ch);
        for (ry, &bits) in bmp.iter().enumerate() {
            for rx in 0..GLYPH_W {
                if (bits & (1u8 << (4 - rx))) != 0 {
                    canvas.put_px(cx + rx, oy + ry as i32, rgba);
                }
            }
        }
        cx += GLYPH_STEP;
    }
}

fn sanitize_ascii_text(raw: &str) -> (String, bool) {
    let mut out = String::with_capacity(raw.len());
    let mut had_unsupported_unicode = false;
    for ch in raw.chars() {
        match ch {
            '\n' | '\r' | '\t' | '\u{3000}' => out.push(' '),
            '…' => out.push_str("..."),
            '—' | '–' => out.push('-'),
            '‘' | '’' | '「' | '」' => out.push('\''),
            '“' | '”' | '『' | '』' => out.push('"'),
            '！' => out.push('!'),
            '？' => out.push('?'),
            '，' | '、' => out.push(','),
            '。' => out.push('.'),
            '：' => out.push(':'),
            '；' => out.push(';'),
            '（' => out.push('('),
            '）' => out.push(')'),
            '【' => out.push('['),
            '】' => out.push(']'),
            '～' => out.push('~'),
            c if (0x20..=0x7E).contains(&(c as u32)) => out.push(c),
            c if !c.is_control() && !c.is_whitespace() => {
                // Avoid turning CJK/Unicode text into unreadable "OOOOO" circles on the 5×7 ASCII bitmap font.
                had_unsupported_unicode = true;
            }
            _ => {}
        }
    }
    (out, had_unsupported_unicode)
}

fn text_pixel_width(line: &str) -> i32 {
    let n = line.chars().count() as i32;
    if n == 0 {
        0
    } else {
        n * GLYPH_STEP - 1
    }
}

fn truncate_with_ellipsis(s: &str, max_chars: usize) -> String {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= max_chars {
        return s.to_string();
    }
    if max_chars <= 2 {
        return chars.into_iter().take(max_chars).collect();
    }
    let mut res: String = chars.into_iter().take(max_chars - 2).collect();
    res.push_str("..");
    res
}

fn wrap_text_two_lines(text: &str, max_chars: usize) -> Vec<String> {
    let max_chars = max_chars.max(2);
    let (clean_raw, had_unsupported_unicode) = sanitize_ascii_text(text);
    let clean = if had_unsupported_unicode
        && !clean_raw.chars().any(|c| c.is_ascii_alphanumeric())
    {
        "...".to_string()
    } else {
        clean_raw
    };
    let words: Vec<&str> = clean.split_whitespace().collect();
    if words.is_empty() {
        return Vec::new();
    }

    let mut lines: Vec<String> = Vec::with_capacity(2);
    let mut current = String::new();
    let mut cur_len = 0usize;
    let mut truncated = false;

    for word in words {
        let w_len = word.chars().count();
        if cur_len == 0 {
            if w_len <= max_chars {
                current.push_str(word);
                cur_len = w_len;
            } else {
                let mut iter = word.chars();
                let first: String = iter.by_ref().take(max_chars).collect();
                let rest: String = iter.collect();
                if lines.is_empty() {
                    lines.push(first);
                    if rest.chars().count() <= max_chars {
                        current = rest;
                        cur_len = current.chars().count();
                    } else {
                        current = truncate_with_ellipsis(&rest, max_chars);
                        truncated = true;
                        break;
                    }
                } else {
                    current = truncate_with_ellipsis(word, max_chars);
                    truncated = true;
                    break;
                }
            }
        } else if cur_len + 1 + w_len <= max_chars {
            current.push(' ');
            current.push_str(word);
            cur_len += 1 + w_len;
        } else if lines.is_empty() {
            lines.push(std::mem::take(&mut current));
            if w_len <= max_chars {
                current.push_str(word);
                cur_len = w_len;
            } else {
                current = truncate_with_ellipsis(word, max_chars);
                truncated = true;
                break;
            }
        } else {
            truncated = true;
            break;
        }
    }

    if !current.is_empty() {
        if truncated && lines.len() == 1 {
            let need_ellipsis = !current.ends_with("..");
            if need_ellipsis {
                let c_len = current.chars().count();
                if c_len + 2 <= max_chars {
                    current.push_str("..");
                } else {
                    current = truncate_with_ellipsis(&current, max_chars);
                }
            }
        }
        lines.push(current);
    }

    lines
}

fn project_world_to_virtual(
    view_proj: Mat4,
    world_pos: [f32; 3],
    vw: u32,
    vh: u32,
) -> Option<(i32, i32)> {
    let clip = view_proj * Vec4::new(world_pos[0], world_pos[1], world_pos[2], 1.0);
    if clip.w.abs() < 1e-5 || clip.w < 0.0 {
        return None;
    }
    let ndc_x = clip.x / clip.w;
    let ndc_y = clip.y / clip.w;
    if !ndc_x.is_finite() || !ndc_y.is_finite() {
        return None;
    }
    let sx = ((ndc_x * 0.5 + 0.5) * vw as f32).round() as i32;
    let sy = ((0.5 - ndc_y * 0.5) * vh as f32).round() as i32;
    Some((sx, sy))
}

fn draw_speech_bubble(
    canvas: &mut OverlayCanvas<'_>,
    view_proj: Mat4,
    bubble: &ActiveSpeechBubble,
) {
    let (vw, vh) = (canvas.width, canvas.height);
    let Some((sx, sy)) = project_world_to_virtual(view_proj, bubble.world_pos, vw, vh) else {
        return;
    };

    let icon = bubble
        .emoji
        .as_deref()
        .and_then(PixelIcon::from_tag)
        .or_else(|| PixelIcon::from_tag(&bubble.text));
    let max_bubble_w = (vw as i32 - 4).clamp(14, 180);
    let icon_reserve = if icon.is_some() { ICON_SIZE + 3 } else { 0 };
    let max_text_w = (max_bubble_w - 10 - icon_reserve).max(GLYPH_W * 2);
    let max_chars = (((max_text_w + 1) / GLYPH_STEP).clamp(2, 24)) as usize;

    let lines = wrap_text_two_lines(&bubble.text, max_chars);
    if lines.is_empty() && icon.is_none() {
        return;
    }

    let max_line_w = lines
        .iter()
        .map(|l| text_pixel_width(l))
        .max()
        .unwrap_or(0);
    let text_h = if lines.len() >= 2 {
        GLYPH_H + LINE_STEP
    } else if lines.len() == 1 {
        GLYPH_H
    } else {
        0
    };
    let icon_gap = if icon.is_some() && max_line_w > 0 {
        3
    } else {
        0
    };
    let icon_w = if icon.is_some() { ICON_SIZE } else { 0 };
    let content_w = icon_w + icon_gap + max_line_w;
    let content_h = text_h.max(if icon.is_some() { ICON_SIZE } else { 0 });

    let pad_x = 4;
    let pad_y = 3;
    let tail_h = 3;
    let bw = (content_w + pad_x * 2 + 2).min(vw as i32 - 4).max(12);
    let bh = (content_h + pad_y * 2 + 2).min(vh as i32 - 4 - tail_h).max(11);

    let max_bx = (vw as i32 - 2 - bw).max(2);
    let max_by = (vh as i32 - 2 - bh - tail_h).max(2);
    let bx = (sx - bw / 2).clamp(2, max_bx);
    let by = (sy - 1 - tail_h - bh).clamp(2, max_by);

    // Rounded-corner 1px dark-outlined cream box with subtle bottom inner shade.
    for dy in 0..bh {
        for dx in 0..bw {
            let is_corner = (dx == 0 || dx == bw - 1) && (dy == 0 || dy == bh - 1);
            if is_corner {
                continue;
            }
            let is_border = dx == 0 || dx == bw - 1 || dy == 0 || dy == bh - 1;
            let rgba = if is_border {
                OUTLINE_RGBA
            } else if dy == bh - 2 {
                SHADE_RGBA
            } else {
                FILL_RGBA
            };
            canvas.put_px(bx + dx, by + dy, rgba);
        }
    }

    // 3px-tall pixel pointer tail aimed at (sx, sy), attached cleanly inside the bottom border.
    let bottom_y = by + bh - 1;
    let tail_x = if bw >= 13 {
        sx.clamp(bx + 4, bx + bw - 5)
    } else {
        bx + bw / 2
    };
    if bw >= 13 {
        // 5px opening -> 3px -> 1px -> 1px tip (3px tall below bubble border).
        for dx in -2..=2 {
            canvas.put_px(tail_x + dx, bottom_y, SHADE_RGBA);
        }
        canvas.put_px(tail_x - 2, bottom_y + 1, OUTLINE_RGBA);
        for dx in -1..=1 {
            canvas.put_px(tail_x + dx, bottom_y + 1, FILL_RGBA);
        }
        canvas.put_px(tail_x + 2, bottom_y + 1, OUTLINE_RGBA);

        canvas.put_px(tail_x - 1, bottom_y + 2, OUTLINE_RGBA);
        canvas.put_px(tail_x, bottom_y + 2, FILL_RGBA);
        canvas.put_px(tail_x + 1, bottom_y + 2, OUTLINE_RGBA);

        canvas.put_px(tail_x, bottom_y + 3, OUTLINE_RGBA);
    } else {
        // Compact 3px opening fallback for very narrow bubbles.
        for dx in -1..=1 {
            canvas.put_px(tail_x + dx, bottom_y, SHADE_RGBA);
        }
        canvas.put_px(tail_x - 1, bottom_y + 1, OUTLINE_RGBA);
        canvas.put_px(tail_x, bottom_y + 1, FILL_RGBA);
        canvas.put_px(tail_x + 1, bottom_y + 1, OUTLINE_RGBA);
        canvas.put_px(tail_x, bottom_y + 2, OUTLINE_RGBA);
    }

    // Center optional leading 7×7 pixel icon + 1-2 lines of 5×7 pixel text inside the box.
    let inner_x = bx + (bw - content_w) / 2;
    if let Some(ic) = icon {
        let iy = by + (bh - ICON_SIZE) / 2;
        draw_icon(canvas, inner_x, iy, ic, 1.0);
    }
    let text_area_x = inner_x + icon_w + icon_gap;
    let text_top_y = by + (bh - text_h) / 2;
    for (li, line) in lines.iter().enumerate() {
        let lw = text_pixel_width(line);
        let lx = text_area_x + (max_line_w - lw) / 2;
        let ly = text_top_y + (li as i32) * LINE_STEP;
        draw_text_line(canvas, lx, ly, line, TEXT_RGBA);
    }
}

fn draw_emotion_burst(
    canvas: &mut OverlayCanvas<'_>,
    view_proj: Mat4,
    burst: &ActiveEmotionBurst,
) {
    let p = burst.progress.clamp(0.0, 1.0);
    if p >= 1.0 || burst.intensity <= 0.01 {
        return;
    }
    let (vw, vh) = (canvas.width, canvas.height);
    let Some((sx, sy)) = project_world_to_virtual(view_proj, burst.world_pos, vw, vh) else {
        return;
    };

    let icon = PixelIcon::from_tag(&burst.emotion).unwrap_or(PixelIcon::Sparkle);
    let spec = icon.spec();
    let primary_rgb = spec.primary;
    let highlight_rgb = spec.highlight;

    let intensity = burst.intensity.clamp(0.25, 1.0);
    let fade_in = (p / 0.12).min(1.0);
    let fade_out = ((1.0 - p) / 0.35).clamp(0.0, 1.0);
    let alpha = (fade_in * fade_out * intensity).clamp(0.0, 1.0);
    if alpha <= 0.01 {
        return;
    }

    let ease_out = 1.0 - (1.0 - p) * (1.0 - p);
    let rise_px = (4.0 + ease_out * 14.0).round() as i32;
    let cx = sx.clamp(5, (vw as i32 - 6).max(5));
    let cy = (sy - rise_px).clamp(5, (vh as i32 - 6).max(5));

    // 8 expanding & rising pixel particles around the burst center.
    const PARTICLE_COUNT: usize = 8;
    let p_alpha = ((alpha * (1.0 - p * 0.25)).clamp(0.0, 1.0) * 255.0).round() as u8;
    for i in 0..PARTICLE_COUNT {
        let ang = (i as f32) * (std::f32::consts::TAU / PARTICLE_COUNT as f32) + 0.39;
        let speed_var = 10.0 + (i % 3) as f32 * 3.0;
        let radius = 4.0 + ease_out * speed_var * (0.7 + 0.3 * intensity);
        let px = cx + (ang.cos() * radius).round() as i32;
        let py = cy + (ang.sin() * radius * 0.85 - p * 5.0).round() as i32;
        let rgb = if i % 2 == 0 {
            primary_rgb
        } else {
            highlight_rgb
        };
        let rgba = [rgb[0], rgb[1], rgb[2], p_alpha];
        canvas.put_px(px, py, rgba);
        if p < 0.55 && i % 2 == 0 {
            canvas.put_px(px + 1, py, rgba);
            canvas.put_px(px, py + 1, rgba);
        }
    }

    // Central 7×7 pixel icon popping up above the actor.
    draw_icon(canvas, cx - ICON_SIZE / 2, cy - ICON_SIZE / 2, icon, alpha);
}

/// Clear the previous drawing and return the exclusive bounds that need uploading.
/// Only the new drawing remains dirty for the next frame.
pub fn update_pixel_overlay(
    rgba: &mut Vec<u8>,
    dirty: &mut Option<[u32; 4]>,
    vw: u32,
    vh: u32,
    view_proj: Mat4,
    bubbles: &[ActiveSpeechBubble],
    bursts: &[ActiveEmotionBurst],
) -> Option<[u32; 4]> {
    let expected = (vw as usize).saturating_mul(vh as usize).saturating_mul(4);
    let old = if rgba.len() == expected {
        let old = dirty.take();
        if let Some([x0, y0, x1, y1]) = old {
            for y in y0..y1 {
                let row = y as usize * vw as usize;
                rgba[(row + x0 as usize) * 4..(row + x1 as usize) * 4].fill(0);
            }
        }
        old
    } else {
        dirty.take();
        rgba.clear();
        None
    };
    if vw < 16 || vh < 16 || (bubbles.is_empty() && bursts.is_empty()) {
        return old;
    }

    rgba.resize(expected, 0);
    let mut canvas = OverlayCanvas {
        rgba,
        width: vw,
        height: vh,
        dirty: None,
    };
    for burst in bursts {
        draw_emotion_burst(&mut canvas, view_proj, burst);
    }
    for bubble in bubbles {
        draw_speech_bubble(&mut canvas, view_proj, bubble);
    }
    *dirty = canvas.dirty;
    match (old, canvas.dirty) {
        (Some(a), Some(b)) => Some([
            a[0].min(b[0]),
            a[1].min(b[1]),
            a[2].max(b[2]),
            a[3].max(b[3]),
        ]),
        _ => old.or(canvas.dirty),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count_rgba_matches(buf: &[u8], pred: impl Fn([u8; 4]) -> bool) -> usize {
        buf.as_chunks::<4>()
            .0
            .iter()
            .filter(|&&c| pred(c))
            .count()
    }

    #[test]
    fn overlay_upload_bounds_cover_only_previous_and_current_pixels() {
        let mut rgba = Vec::new();
        let mut dirty = None;
        let mut bubble = ActiveSpeechBubble {
            actor_id: "a".into(),
            text: "A".into(),
            emoji: None,
            remaining_ms: 800,
            world_pos: [-0.5, 0.0, 0.0],
        };
        let update =
            |buf: &mut Vec<u8>, bounds: &mut Option<[u32; 4]>, bubbles: &[ActiveSpeechBubble]| {
                update_pixel_overlay(buf, bounds, 160, 120, Mat4::IDENTITY, bubbles, &[])
            };
        assert_eq!(update(&mut rgba, &mut dirty, &[]), None);
        assert!(rgba.is_empty());
        let first = update(&mut rgba, &mut dirty, std::slice::from_ref(&bubble)).unwrap();
        assert_eq!(dirty, Some(first));
        assert!(first[0] > 0 && first[2] < 80 && first[1] > 0 && first[3] < 120);
        let ptr = rgba.as_ptr();
        bubble.world_pos[0] = 0.5;
        let moved = update(&mut rgba, &mut dirty, std::slice::from_ref(&bubble)).unwrap();
        let second = dirty.unwrap();
        assert_eq!(second, [first[0] + 80, first[1], first[2] + 80, first[3]]);
        assert_eq!(moved, [first[0], first[1], second[2], second[3]]);
        assert!(rgba
            .as_chunks::<{ 160 * 4 }>()
            .0
            .iter()
            .all(|row| row[..80 * 4].iter().all(|&b| b == 0)));
        assert!(rgba.iter().any(|&b| b != 0));
        assert_eq!(update(&mut rgba, &mut dirty, &[]), Some(second));
        assert!(dirty.is_none());
        assert!(rgba.iter().all(|&b| b == 0));
        assert_eq!(update(&mut rgba, &mut dirty, &[]), None);
        assert_eq!(rgba.as_ptr(), ptr);
    }

    #[test]
    fn speech_bubble_rasterizes_border_fill_text_and_tail() {
        let vw = 160u32;
        let vh = 120u32;
        let view_proj = Mat4::IDENTITY;
        let bubble = ActiveSpeechBubble {
            actor_id: "pet_0".into(),
            text: "Hello pixel world!".into(),
            emoji: Some("sparkle".into()),
            remaining_ms: 1500,
            world_pos: [0.0, 0.0, 0.0], // projects to center (80, 60)
        };

        let mut rgba = Vec::new();
        update_pixel_overlay(&mut rgba, &mut None, vw, vh, view_proj, &[bubble], &[]);
        assert_eq!(rgba.len(), (vw * vh * 4) as usize);

        let opaque_count = count_rgba_matches(&rgba, |px| px[3] == 255);
        let fill_count = count_rgba_matches(&rgba, |px| px == FILL_RGBA);
        let border_count = count_rgba_matches(&rgba, |px| px == OUTLINE_RGBA);
        let text_count = count_rgba_matches(&rgba, |px| px == TEXT_RGBA);

        assert!(opaque_count > 120, "expected substantial bubble pixels, got {opaque_count}");
        assert!(fill_count > 60, "expected cream fill pixels, got {fill_count}");
        assert!(border_count > 40, "expected dark outline border pixels, got {border_count}");
        assert!(text_count > 20, "expected 5x7 text ink pixels, got {text_count}");

        // Pointer tail should reach just above projected anchor (80, 60) -> tail tip at (80, 58)
        let tail_tip_idx = ((58usize * vw as usize) + 80usize) * 4;
        assert_eq!(
            &rgba[tail_tip_idx..tail_tip_idx + 4],
            &OUTLINE_RGBA,
            "expected dark outline tail tip at (80, 58)"
        );
        // One pixel above tip should be cream tail interior
        let tail_mid_idx = ((57usize * vw as usize) + 80usize) * 4;
        assert_eq!(
            &rgba[tail_mid_idx..tail_mid_idx + 4],
            &FILL_RGBA,
            "expected cream tail interior at (80, 57)"
        );

        // Outer 2px screen margin must remain completely transparent
        for x in 0..vw as usize {
            assert_eq!(rgba[(x) * 4 + 3], 0);
            assert_eq!(rgba[(vw as usize + x) * 4 + 3], 0);
            assert_eq!(rgba[((vh as usize - 1) * vw as usize + x) * 4 + 3], 0);
        }
    }

    #[test]
    fn emotion_burst_rasterizes_icon_and_expanding_particles_at_progress_035() {
        let vw = 160u32;
        let vh = 120u32;
        let view_proj = Mat4::IDENTITY;
        let burst = ActiveEmotionBurst {
            actor_id: "pet_0".into(),
            emotion: "love".into(),
            progress: 0.35,
            intensity: 1.0,
            world_pos: [0.0, 0.0, 0.0], // projects to (80, 60)
        };

        let mut rgba = Vec::new();
        update_pixel_overlay(&mut rgba, &mut None, vw, vh, view_proj, &[], &[burst]);
        assert_eq!(rgba.len(), (vw * vh * 4) as usize);

        let visible_pixels = count_rgba_matches(&rgba, |px| px[3] > 0);
        // 7x7 heart (~35 pixels) + 8 expanding particles (4x 3px + 4x 1px = 16 pixels)
        assert!(
            visible_pixels >= 40,
            "expected icon + 8 particles (>=40 visible pixels), got {visible_pixels}"
        );

        // Verify pixels exist both near the risen center AND expanded outward (radius > 6px)
        let ease_out = 1.0f32 - (1.0 - 0.35) * (1.0 - 0.35);
        let rise_px = (4.0 + ease_out * 14.0).round() as i32;
        let cy = 60 - rise_px;
        let cx = 80;

        let mut center_hits = 0usize;
        let mut outer_hits = 0usize;
        for y in 0..vh as i32 {
            for x in 0..vw as i32 {
                let a = rgba[((y as usize * vw as usize) + x as usize) * 4 + 3];
                if a > 0 {
                    let dist = ((x - cx).pow(2) + (y - cy).pow(2)) as f32;
                    if dist <= 16.0 {
                        center_hits += 1;
                    } else if dist >= 49.0 {
                        outer_hits += 1;
                    }
                }
            }
        }
        assert!(center_hits >= 15, "expected central 7x7 icon hits, got {center_hits}");
        assert!(outer_hits >= 6, "expected expanding particle hits, got {outer_hits}");
    }

    #[test]
    fn ascii_font_covers_full_printable_range() {
        assert_eq!(FONT_5X7.len(), (0x7Eu8 - 0x20u8 + 1) as usize);
        for code in 0x21u8..=0x7Eu8 {
            let bmp = glyph_bitmap(code as char);
            assert!(
                bmp.iter().any(|&row| row != 0),
                "printable ASCII 0x{code:02X} ('{}') should have lit pixels",
                code as char
            );
        }
    }

    #[test]
    fn cjk_text_normalizes_punctuation_and_avoids_fallback_circles() {
        assert_eq!(wrap_text_two_lines("MIT v5！", 20), vec!["MIT v5!"]);
        assert_eq!(wrap_text_two_lines("测试通过！", 20), vec!["..."]);
        assert_eq!(wrap_text_two_lines("测试通过", 20), vec!["..."]);
    }
}
