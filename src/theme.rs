//! RustSpot visual system: six original "colour cards" and the lyric-card themes.

use gpui::{Rgba, rgb, rgba};
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Clone, Copy)]
pub struct Palette {
	pub id: &'static str,
	pub name: &'static str,
	pub tagline: &'static str,
	/// Window background
	pub bg: u32,
	/// Sidebar / rail background
	pub bg_alt: u32,
	/// Card surface
	pub surface: u32,
	/// Raised surface (chips, inputs)
	pub surface_hi: u32,
	pub border: u32,
	pub text: u32,
	pub muted: u32,
	pub accent: u32,
	pub accent2: u32,
	pub on_accent: u32,
	/// Card gradient start / end
	pub grad_a: u32,
	pub grad_b: u32,
	pub success: u32,
	pub warn: u32,
	pub danger: u32,
}

impl Palette {
	pub fn bg(&self) -> Rgba {
		rgb(self.bg)
	}
	pub fn bg_alt(&self) -> Rgba {
		rgb(self.bg_alt)
	}
	pub fn surface(&self) -> Rgba {
		rgb(self.surface)
	}
	pub fn surface_hi(&self) -> Rgba {
		rgb(self.surface_hi)
	}
	pub fn border(&self) -> Rgba {
		rgb(self.border)
	}
	pub fn text(&self) -> Rgba {
		rgb(self.text)
	}
	pub fn muted(&self) -> Rgba {
		rgb(self.muted)
	}
	pub fn accent(&self) -> Rgba {
		rgb(self.accent)
	}
	pub fn accent2(&self) -> Rgba {
		rgb(self.accent2)
	}
	pub fn on_accent(&self) -> Rgba {
		rgb(self.on_accent)
	}
	pub fn grad_a(&self) -> Rgba {
		rgb(self.grad_a)
	}
	pub fn grad_b(&self) -> Rgba {
		rgb(self.grad_b)
	}
	pub fn success(&self) -> Rgba {
		rgb(self.success)
	}
	pub fn warn(&self) -> Rgba {
		rgb(self.warn)
	}
	pub fn danger(&self) -> Rgba {
		rgb(self.danger)
	}
	/// translucent accent tint for badges
	pub fn accent_soft(&self) -> Rgba {
		rgba((self.accent << 8) | 0x26)
	}
	pub fn accent2_soft(&self) -> Rgba {
		rgba((self.accent2 << 8) | 0x24)
	}
	pub fn surface_soft(&self) -> Rgba {
		rgba((self.surface_hi << 8) | 0xB0)
	}
	pub fn line(&self) -> Rgba {
		rgba((self.border << 8) | 0xCC)
	}
}

/// Six brand-new colour cards. None of these are copied from Spotify or SpotX.
pub const PALETTES: [Palette; 6] = [
	Palette {
		id: "ember",
		name: "Ember Dusk",
		tagline: "charcoal + tangerine heat",
		bg: 0x14100E,
		bg_alt: 0x0F0C0A,
		surface: 0x1D1714,
		surface_hi: 0x2A211C,
		border: 0x3A2E27,
		text: 0xF7EFE8,
		muted: 0xA7978B,
		accent: 0xFF7A45,
		accent2: 0xFFC857,
		on_accent: 0x1A0F08,
		grad_a: 0xFF7A45,
		grad_b: 0xFFC857,
		success: 0x5FD68A,
		warn: 0xFFC857,
		danger: 0xFF5D5D,
	},
	Palette {
		id: "tidal",
		name: "Tidal Mint",
		tagline: "deep sea glass + mint signal",
		bg: 0x06181A,
		bg_alt: 0x041213,
		surface: 0x0C2528,
		surface_hi: 0x123338,
		border: 0x1D474C,
		text: 0xE6FBF7,
		muted: 0x7FA9A6,
		accent: 0x2DE1C2,
		accent2: 0x4F9DFF,
		on_accent: 0x032222,
		grad_a: 0x2DE1C2,
		grad_b: 0x4F9DFF,
		success: 0x7CF5B5,
		warn: 0xFFD166,
		danger: 0xFF6B81,
	},
	Palette {
		id: "ultraviolet",
		name: "Ultraviolet",
		tagline: "midnight plum + electric orchid",
		bg: 0x0F0A1D,
		bg_alt: 0x0A0715,
		surface: 0x19122E,
		surface_hi: 0x261B43,
		border: 0x36285E,
		text: 0xF1ECFF,
		muted: 0x9C90C4,
		accent: 0xA78BFA,
		accent2: 0xF472B6,
		on_accent: 0x140C28,
		grad_a: 0xA78BFA,
		grad_b: 0xF472B6,
		success: 0x6EE7B7,
		warn: 0xFBBF24,
		danger: 0xFB7185,
	},
	Palette {
		id: "citrus",
		name: "Citrus Pop",
		tagline: "roasted olive + lime soda",
		bg: 0x11150A,
		bg_alt: 0x0C0F07,
		surface: 0x1A2010,
		surface_hi: 0x262F18,
		border: 0x374323,
		text: 0xF6F9E8,
		muted: 0xA0AB84,
		accent: 0xC8F560,
		accent2: 0xFFE066,
		on_accent: 0x121A04,
		grad_a: 0xC8F560,
		grad_b: 0xFFE066,
		success: 0xA3E635,
		warn: 0xFACC15,
		danger: 0xFF6B4A,
	},
	Palette {
		id: "rosewater",
		name: "Rosewater",
		tagline: "midnight plum + rose quartz",
		bg: 0x150D14,
		bg_alt: 0x0F080E,
		surface: 0x21161F,
		surface_hi: 0x2F1F2C,
		border: 0x412B3D,
		text: 0xFDF0F5,
		muted: 0xB593A4,
		accent: 0xFF7A9C,
		accent2: 0xFFB38A,
		on_accent: 0x2A0C17,
		grad_a: 0xFF7A9C,
		grad_b: 0xFFB38A,
		success: 0x7CE0B0,
		warn: 0xFFD27D,
		danger: 0xFF4D6D,
	},
	Palette {
		id: "arcade",
		name: "Neon Arcade",
		tagline: "abyss blue + laser cyan / magenta",
		bg: 0x070A13,
		bg_alt: 0x05070D,
		surface: 0x0F1524,
		surface_hi: 0x18223A,
		border: 0x263556,
		text: 0xEAF2FF,
		muted: 0x8194B8,
		accent: 0x38BDF8,
		accent2: 0xF0ABFC,
		on_accent: 0x06121F,
		grad_a: 0x38BDF8,
		grad_b: 0xF0ABFC,
		success: 0x4ADE80,
		warn: 0xFDE047,
		danger: 0xFF5C8A,
	},
];

pub fn palette_by_id(id: &str) -> Palette {
	PALETTES
		.iter()
		.copied()
		.find(|p| p.id == id)
		.unwrap_or(PALETTES[0])
}

pub fn palette_index(id: &str) -> usize {
	PALETTES.iter().position(|p| p.id == id).unwrap_or(0)
}

#[derive(Clone, Debug, Deserialize)]
pub struct LyricsColors {
	pub pasttext: String,
	pub current: String,
	pub next: String,
	pub hover: String,
	pub background: String,
	pub maxmatch: String,
}

/// Bundled copy of the 27 `themelyrics` palettes used by SpotX's lyric cards.
pub fn bundled_lyrics_themes() -> BTreeMap<String, LyricsColors> {
	const JSON: &str = include_str!("../assets/lyrics_themes.json");
	serde_json::from_str(JSON).unwrap_or_default()
}

/// Fallback order that mirrors SpotX's `-lyrics_stat` ValidateSet.
pub const LYRICS_ORDER: [&str; 27] = [
	"default",
	"spotify",
	"spotify#2",
	"blue",
	"blueberry",
	"discord",
	"drot",
	"forest",
	"fresh",
	"github",
	"lavender",
	"orange",
	"postlight",
	"pumpkin",
	"purple",
	"radium",
	"relish",
	"red",
	"sandbar",
	"strawberry",
	"turquoise",
	"yellow",
	"zing",
	"pinkle",
	"krux",
	"royal",
	"oceano",
];

/// Parse "#RRGGBB" into a u32, falling back to a neutral grey.
pub fn hex_u32(s: &str) -> u32 {
	u32::from_str_radix(s.trim().trim_start_matches('#'), 16).unwrap_or(0x808080)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn palette_by_id_known_and_fallback() {
		assert_eq!(palette_by_id("ember").id, "ember");
		assert_eq!(palette_by_id("arcade").id, "arcade");
		assert_eq!(palette_by_id("does-not-exist").id, "ember");
	}

	#[test]
	fn palette_index_in_range() {
		assert_eq!(palette_index("ember"), 0);
		assert!(palette_index("arcade") < 6);
		assert_eq!(palette_index("nope"), 0);
	}

	#[test]
	fn bundled_lyrics_themes_matches_order() {
		let themes = bundled_lyrics_themes();
		assert_eq!(themes.len(), LYRICS_ORDER.len());
		for id in LYRICS_ORDER {
			assert!(themes.contains_key(id), "missing theme for {id}");
		}
		// every theme has all 6 required colour fields
		for (id, c) in themes.iter() {
			for v in [
				&c.pasttext,
				&c.current,
				&c.next,
				&c.hover,
				&c.background,
				&c.maxmatch,
			] {
				assert!(!v.is_empty(), "{id} has an empty colour field");
			}
		}
	}

	#[test]
	fn hex_u32_handles_hash_and_fallback() {
		assert_eq!(hex_u32("#ff0000"), 0xff0000);
		assert_eq!(hex_u32("00ff00"), 0x00ff00);
		assert_eq!(hex_u32("#GGG"), 0x808080);
		assert_eq!(hex_u32(""), 0x808080);
	}
}
