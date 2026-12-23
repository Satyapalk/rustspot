//! Persisted user options (same switches as SpotX's installer parameters).

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct PatchOptions {
	/// Account is genuinely Premium: skip all free-tier spoofs.
	pub premium: bool,
	/// Block Spotify auto-updates (binary `block_update`).
	pub block_update: bool,
	/// Hide podcasts / episodes / audiobooks from Home.
	pub podcasts_off: bool,
	/// Hide ad-like sections from Home.
	pub adsections_off: bool,
	/// Hide canvas sections from Home.
	pub canvashome_off: bool,
	/// Enable developer mode toggle.
	pub devtools: bool,
	/// Hide the playlist Collaborators icon.
	pub hide_collab: bool,
	/// Do not inject checkVersion.js (no telemetry to ingest worker).
	pub send_version_off: bool,
	/// Static lyrics color theme name, or "off".
	pub lyrics_stat: String,
	/// Installer language code.
	pub language: String,
	/// Optional goofy history Google Form URL + entry id.
	pub goofy_url: String,
	pub goofy_id: String,
	/// Skip text-level binary patches in Spotify.dll / Spotify.exe.
	pub skip_binary: bool,
	/// Use github.io mirror for repo resources.
	pub mirror: bool,
	/// Optional custom Spotify directory (empty = %APPDATA%\Spotify).
	pub spotify_dir: String,
	/// Target version for installer download: "latest" or a version like "1.3.14".
	pub target_version: String,
}

impl Default for PatchOptions {
	fn default() -> Self {
		Self {
			premium: false,
			block_update: true,
			podcasts_off: false,
			adsections_off: false,
			canvashome_off: false,
			devtools: false,
			hide_collab: true,
			send_version_off: false,
			lyrics_stat: "off".to_string(),
			language: "en".to_string(),
			goofy_url: String::new(),
			goofy_id: String::new(),
			skip_binary: false,
			mirror: false,
			spotify_dir: String::new(),
			target_version: "latest".to_string(),
		}
	}
}

impl PatchOptions {
	pub fn calltype(&self) -> Option<&'static str> {
		let p = self.podcasts_off;
		let s = self.adsections_off;
		let c = self.canvashome_off;
		match (p, s, c) {
			(true, true, true) => Some("'all'"),
			(true, true, false) => Some("['podcast', 'section']"),
			(true, false, true) => Some("['podcast', 'canvas']"),
			(false, true, true) => Some("['section', 'canvas']"),
			(true, false, false) => Some("'podcast'"),
			(false, true, false) => Some("'section'"),
			(false, false, true) => Some("'canvas'"),
			_ => None,
		}
	}

	pub fn goofy_enabled(&self) -> bool {
		!self.goofy_url.trim().is_empty() && !self.goofy_id.trim().is_empty()
	}
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
	pub palette: String,
	pub lyrics_card: String,
	pub options: PatchOptions,
}

impl Default for AppConfig {
	fn default() -> Self {
		Self {
			palette: "ember".to_string(),
			lyrics_card: "default".to_string(),
			options: PatchOptions::default(),
		}
	}
}

pub fn config_path() -> PathBuf {
	dirs::config_dir()
		.unwrap_or_else(|| PathBuf::from("."))
		.join("RustSpot")
		.join("config.json")
}

pub fn load_config() -> AppConfig {
	let path = config_path();
	std::fs::read_to_string(&path)
		.ok()
		.and_then(|s| serde_json::from_str(&s).ok())
		.unwrap_or_default()
}

pub fn save_config(cfg: &AppConfig) {
	let path = config_path();
	if let Some(parent) = path.parent() {
		let _ = std::fs::create_dir_all(parent);
	}
	if let Ok(text) = serde_json::to_string_pretty(cfg) {
		let _ = std::fs::write(path, text);
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn default_options_expected_values() {
		let o = PatchOptions::default();
		assert!(!o.premium);
		assert!(o.block_update);
		assert!(o.hide_collab);
		assert_eq!(o.lyrics_stat, "off");
		assert_eq!(o.language, "en");
		assert_eq!(o.target_version, "latest");
		assert!(!o.mirror);
		assert!(!o.skip_binary);
	}

	#[test]
	fn goofy_enabled_requires_both() {
		let mut o = PatchOptions::default();
		assert!(!o.goofy_enabled());
		o.goofy_url = "https://example.com/form".to_string();
		assert!(!o.goofy_enabled());
		o.goofy_id = "entry.123".to_string();
		assert!(o.goofy_enabled());
	}

	#[test]
	fn calltype_combinations() {
		let mut o = PatchOptions::default();
		assert_eq!(o.calltype(), None);

		o.podcasts_off = true;
		assert_eq!(o.calltype(), Some("'podcast'"));
		o.adsections_off = true;
		assert_eq!(o.calltype(), Some("['podcast', 'section']"));
		o.canvashome_off = true;
		assert_eq!(o.calltype(), Some("'all'"));
	}

	#[test]
	fn default_config_has_defaults() {
		let cfg = AppConfig::default();
		assert_eq!(cfg.palette, "ember");
		assert_eq!(cfg.lyrics_card, "default");
	}
}
