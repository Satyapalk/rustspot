//! The same infrastructure endpoints SpotX uses, plus the Spotify APIs it hooks.
//! RustSpot deliberately keeps these URLs identical so it stays compatible with
//! the upstream patch feed, version table and installer mirror.

use serde_json::Value;
use std::io::{Read, Write};
use std::path::Path;
use std::time::Duration;

pub const RAW_BASE: &str = "https://raw.githubusercontent.com/SpotX-Official/SpotX/main";
pub const MIRROR_BASE: &str = "https://spotx-official.github.io/SpotX";
pub const VERSIONS_MANIFEST_URL: &str =
	"https://raw.githubusercontent.com/LoaderSpot/table/refs/heads/main/table/versions.json";
pub const LATEST_URLS: [&str; 3] = [
	"https://raw.githubusercontent.com/LoaderSpot/table/refs/heads/main/latest.json",
	"https://raw.githack.com/LoaderSpot/table/main/latest.json",
	"https://spotify-ingest-admin.amd64fox1.workers.dev/api/client/latest",
];
pub const DOWNLOAD_BASE: &str = "https://loadspot.amd64fox1.workers.dev/download";
pub const TEMP_DOWNLOAD_BASE: &str = "https://loadspot.amd64fox1.workers.dev/temporary-download";
pub const TEMP_DOWNLOAD_VERSION: &str = "1.2.86.502.g8cd7fb22";
pub const INGEST_BASE: &str = "https://spotify-ingest-admin.amd64fox1.workers.dev";
pub const SPOTIFY_UPDATE_URL: &str = "https://spclient.wg.spotify.com/desktop-update/v2/update";
pub const GOOGLE_FORM_STUB: &str = "https://docs.google.com/forms/formResponse";

/// Files fetched from the SpotX repo (mirrors `Get-SpotXResources` + `CallLang` + `Get-PatchesJson`).
pub const RESOURCE_PATCHES: &str = "/patches/patches.json";
/// Russian-translation resource — not part of RustSpot's patch set (RU/offrujs intentionally skipped),
/// but kept here as documentation of the SpotX-compatible resource surface.
#[allow(dead_code)]
pub const RESOURCE_RU: &str = "/patches/Augmented%20translation/ru.json";
pub const RESOURCE_CHECK_VERSION: &str = "/js-helper/checkVersion.js";
pub const RESOURCE_SECTION_BLOCK: &str = "/js-helper/sectionBlock.js";
pub const RESOURCE_GOOFY: &str = "/js-helper/goofyHistory.js";
pub const RESOURCE_LYRICS_RULES: &str = "/css-helper/lyrics-color/rules.css";
pub const RESOURCE_LYRICS_COLORS: &str = "/css-helper/lyrics-color/colors.css";
pub const RESOURCE_LOGIN_SPA: &str = "/res/login.spa";

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ApiCategory {
	Source,
	Mirror,
	Manifest,
	Latest,
	Installer,
	Telemetry,
	Spotify,
	OptIn,
}

impl ApiCategory {
	pub fn label(&self) -> &'static str {
		match self {
			ApiCategory::Source => "source",
			ApiCategory::Mirror => "mirror",
			ApiCategory::Manifest => "manifest",
			ApiCategory::Latest => "latest",
			ApiCategory::Installer => "installer",
			ApiCategory::Telemetry => "telemetry",
			ApiCategory::Spotify => "spotify",
			ApiCategory::OptIn => "opt-in",
		}
	}
}

#[derive(Clone)]
pub struct Endpoint {
	pub id: &'static str,
	pub name: &'static str,
	pub url: String,
	pub category: ApiCategory,
	pub detail: &'static str,
	/// Concrete URL used by the "check" button.
	pub probe: String,
}

/// The full endpoint map: 10 author/third-party + 3 Spotify + 1 opt-in form.
pub fn endpoints(mirror: bool, goofy_url: &str) -> Vec<Endpoint> {
	let source = if mirror { MIRROR_BASE } else { RAW_BASE };
	let other = if mirror { RAW_BASE } else { MIRROR_BASE };
	vec![
		Endpoint {
			id: "raw",
			name: "SpotX repo (raw GitHub)",
			url: format!("{source}/<path>"),
			category: ApiCategory::Source,
			detail: "run.ps1, lang ps1, patches.json, js/css helpers, login.spa",
			probe: format!("{source}{RESOURCE_PATCHES}"),
		},
		Endpoint {
			id: "mirror",
			name: "SpotX mirror (GitHub Pages)",
			url: format!("{other}/<path>"),
			category: ApiCategory::Mirror,
			detail: "used with -m / mirror mode; identical files",
			probe: format!("{other}{RESOURCE_PATCHES}"),
		},
		Endpoint {
			id: "versions",
			name: "LoaderSpot versions manifest",
			url: VERSIONS_MANIFEST_URL.to_string(),
			category: ApiCategory::Manifest,
			detail: "resolves 3-part version -> fullversion + checks asset name",
			probe: VERSIONS_MANIFEST_URL.to_string(),
		},
		Endpoint {
			id: "latest-raw",
			name: "Latest version (raw)",
			url: LATEST_URLS[0].to_string(),
			category: ApiCategory::Latest,
			detail: "checkVersion.js version source #1",
			probe: LATEST_URLS[0].to_string(),
		},
		Endpoint {
			id: "latest-githack",
			name: "Latest version (githack)",
			url: LATEST_URLS[1].to_string(),
			category: ApiCategory::Latest,
			detail: "checkVersion.js fallback #2",
			probe: LATEST_URLS[1].to_string(),
		},
		Endpoint {
			id: "download",
			name: "Installer CDN (download)",
			url: format!("{DOWNLOAD_BASE}/spotify_installer-<full>-<arch>.exe"),
			category: ApiCategory::Installer,
			detail: "Spotify installer fetch (worker)",
			probe: format!("{DOWNLOAD_BASE}/"),
		},
		Endpoint {
			id: "tempdownload",
			name: "Installer CDN (temporary)",
			url: format!("{TEMP_DOWNLOAD_BASE}/spotify_installer-<full>-x64.exe"),
			category: ApiCategory::Installer,
			detail: "legacy fallback for 1.2.86.502.g8cd7fb22 x64",
			probe: format!("{TEMP_DOWNLOAD_BASE}/"),
		},
		Endpoint {
			id: "ingest-latest",
			name: "Ingest worker (latest)",
			url: format!("{INGEST_BASE}/api/client/latest"),
			category: ApiCategory::Latest,
			detail: "checkVersion.js version source #3",
			probe: format!("{INGEST_BASE}/api/client/latest"),
		},
		Endpoint {
			id: "ingest-report",
			name: "Ingest worker (report)",
			url: format!("{INGEST_BASE}/api/client/report"),
			category: ApiCategory::Telemetry,
			detail: "version/diagnostic report, hasAuthorization bool only",
			probe: format!("{INGEST_BASE}/api/client/report"),
		},
		Endpoint {
			id: "ingest-error",
			name: "Ingest worker (error)",
			url: format!("{INGEST_BASE}/api/client/error"),
			category: ApiCategory::Telemetry,
			detail: "error diagnostics beacon",
			probe: format!("{INGEST_BASE}/api/client/error"),
		},
		Endpoint {
			id: "spotify-update",
			name: "Spotify desktop-update",
			url: SPOTIFY_UPDATE_URL.to_string(),
			category: ApiCategory::Spotify,
			detail: "hooked by checkVersion.js; block_update rewrites /2/update -> /7/update",
			probe: SPOTIFY_UPDATE_URL.to_string(),
		},
		Endpoint {
			id: "spotify-pathfinder",
			name: "Spotify Pathfinder",
			url: "https://api-partner.spotify.com/pathfinder".to_string(),
			category: ApiCategory::Spotify,
			detail: "sectionBlock.js intercepts window.fetch and filters home sections",
			probe: "https://api-partner.spotify.com/".to_string(),
		},
		Endpoint {
			id: "spotify-recs",
			name: "Spotify personalized views",
			url: "https://api.spotify.com/v1/views/personalized-recommendations".to_string(),
			category: ApiCategory::Spotify,
			detail: "same fetch interception for recommendations",
			probe: "https://api.spotify.com/".to_string(),
		},
		Endpoint {
			id: "goofy",
			name: "Goofy history form (opt-in)",
			url: if goofy_url.trim().is_empty() {
				GOOGLE_FORM_STUB.to_string()
			} else {
				goofy_url.trim().to_string()
			},
			category: ApiCategory::OptIn,
			detail: "only used when urlform_goofy + idbox_goofy are both set",
			probe: if goofy_url.trim().is_empty() {
				GOOGLE_FORM_STUB.to_string()
			} else {
				goofy_url.trim().to_string()
			},
		},
	]
}

pub fn url_for(mirror: bool, path: &str) -> String {
	let base = if mirror { MIRROR_BASE } else { RAW_BASE };
	format!("{base}{path}")
}

#[derive(Clone)]
pub struct HttpClient {
	inner: reqwest::blocking::Client,
}

impl HttpClient {
	pub fn new() -> Self {
		let inner = reqwest::blocking::Client::builder()
			.user_agent("RustSpot/0.1 (gpui; SpotX-compatible)")
			.connect_timeout(Duration::from_secs(8))
			.timeout(Duration::from_secs(30))
			.build()
			.unwrap_or_else(|_| reqwest::blocking::Client::new());
		Self { inner }
	}

	pub fn get_text(&self, url: &str) -> Result<String, String> {
		let resp = self
			.inner
			.get(url)
			.header("Accept", "*/*")
			.send()
			.map_err(|e| format!("{e}"))?;
		let status = resp.status();
		if !status.is_success() {
			return Err(format!("HTTP {status}"));
		}
		resp.text().map_err(|e| format!("{e}"))
	}

	pub fn get_bytes(&self, url: &str) -> Result<Vec<u8>, String> {
		let resp = self
			.inner
			.get(url)
			.header("Accept", "*/*")
			.send()
			.map_err(|e| format!("{e}"))?;
		let status = resp.status();
		if !status.is_success() {
			return Err(format!("HTTP {status}"));
		}
		let bytes = resp.bytes().map_err(|e| format!("{e}"))?;
		Ok(bytes.to_vec())
	}

	/// Lightweight probe for the API map: returns the HTTP status code.
	pub fn status(&self, url: &str) -> Result<u16, String> {
		let resp = self
			.inner
			.get(url)
			.header("Range", "bytes=0-0")
			.timeout(Duration::from_secs(10))
			.send()
			.map_err(|e| format!("{e}"))?;
		Ok(resp.status().as_u16())
	}

	/// Stream a download to disk, reporting (downloaded, total) chunks.
	pub fn download_to(
		&self,
		url: &str,
		dest: &Path,
		mut progress: impl FnMut(u64, Option<u64>),
	) -> Result<u64, String> {
		let resp = self
			.inner
			.get(url)
			.header("Accept", "*/*")
			.timeout(Duration::from_secs(600))
			.send()
			.map_err(|e| format!("{e}"))?;
		let status = resp.status();
		if !status.is_success() {
			return Err(format!("HTTP {status}"));
		}
		let total = resp.content_length();
		if let Some(parent) = dest.parent() {
			std::fs::create_dir_all(parent).map_err(|e| format!("{e}"))?;
		}
		let mut file = std::fs::File::create(dest).map_err(|e| format!("{e}"))?;
		let mut resp = resp;
		let mut buf = [0u8; 64 * 1024];
		let mut done: u64 = 0;
		loop {
			let n = resp.read(&mut buf).map_err(|e| format!("{e}"))?;
			if n == 0 {
				break;
			}
			file.write_all(&buf[..n]).map_err(|e| format!("{e}"))?;
			done += n as u64;
			progress(done, total);
		}
		Ok(done)
	}
}

/// Fetch a repo resource: primary source first, then the mirror, then the caller's fallback.
pub fn fetch_repo_text(client: &HttpClient, mirror: bool, path: &str) -> Result<String, String> {
	let first = url_for(mirror, path);
	match client.get_text(&first) {
		Ok(t) => Ok(t),
		Err(e1) => {
			let second = url_for(!mirror, path);
			client
				.get_text(&second)
				.map_err(|e2| format!("primary: {e1}; fallback: {e2}"))
		}
	}
}

pub fn fetch_repo_bytes(client: &HttpClient, mirror: bool, path: &str) -> Result<Vec<u8>, String> {
	let first = url_for(mirror, path);
	match client.get_bytes(&first) {
		Ok(b) => Ok(b),
		Err(e1) => {
			let second = url_for(!mirror, path);
			client
				.get_bytes(&second)
				.map_err(|e2| format!("primary: {e1}; fallback: {e2}"))
		}
	}
}

pub fn bundled_patches() -> Value {
	serde_json::from_str(include_str!("../assets/patches.json")).unwrap_or(Value::Null)
}

/// System architecture in SpotX's naming (`x64`, `arm64`, `x86`).
pub fn system_arch() -> &'static str {
	match std::env::consts::ARCH {
		"aarch64" => "arm64",
		"x86" => "x86",
		_ => "x64",
	}
}

pub fn installer_arch(
	system: &str,
	version3: (u64, u64, u64),
	last_x86: (u64, u64, u64),
) -> Result<&'static str, String> {
	match system {
		"arm64" => Ok("arm64"),
		"x64" => {
			if version3 <= last_x86 {
				Ok("x86")
			} else {
				Ok("x64")
			}
		}
		"x86" => {
			if version3 <= last_x86 {
				Ok("x86")
			} else {
				Err(format!(
					"Version {}.{}.{} is not supported on x86 systems",
					version3.0, version3.1, version3.2
				))
			}
		}
		_ => Ok("x64"),
	}
}

/// Mirrors `Test-SpotifyVersionRequiresResolution`: a version without git hash needs the manifest.
pub fn requires_resolution(requested: &str) -> bool {
	let parts: Vec<&str> = requested.trim().split('.').collect();
	(parts.len() == 3 || parts.len() == 4)
		&& parts
			.iter()
			.all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
}

fn version_sort_key(name: &str) -> (u64, u64, u64, u64) {
	let mut it = name.split('.').map(|p| p.parse::<u64>().unwrap_or(0));
	(
		it.next().unwrap_or(0),
		it.next().unwrap_or(0),
		it.next().unwrap_or(0),
		it.next().unwrap_or(0),
	)
}

/// Mirrors `Resolve-SpotifyInstallerVersionFromManifest`.
pub fn resolve_installer_version(
	manifest: &Value,
	requested: &str,
	arch: &str,
) -> Result<String, String> {
	let map = manifest
		.as_object()
		.ok_or_else(|| "versions manifest is not a JSON object".to_string())?;

	let requested = requested.trim();
	let mut candidates: Vec<(&String, &Value)> = if requested.matches('.').count() == 2 {
		let prefix = format!("{requested}.");
		map.iter().filter(|(k, _)| k.starts_with(&prefix)).collect()
	} else {
		map.iter()
			.filter(|(k, _)| k.as_str() == requested)
			.collect()
	};

	if candidates.is_empty() {
		return Err(format!(
			"Spotify version {requested} was not found in versions manifest"
		));
	}
	candidates.sort_by_key(|(k, _)| std::cmp::Reverse(version_sort_key(k)));
	let (_, entry) = candidates[0];

	let full = entry
		.get("fullversion")
		.and_then(|v| v.as_str())
		.unwrap_or("");
	if !looks_like_full_version(full) {
		return Err(format!(
			"version has invalid fullversion in versions manifest: {full}"
		));
	}

	let url = entry
		.get("win")
		.and_then(|w| w.get(arch))
		.and_then(|a| a.get("url"))
		.and_then(|u| u.as_str())
		.ok_or_else(|| {
			format!("Spotify version has no Windows {arch} asset in versions manifest")
		})?;

	let expected = format!("spotify_installer-{full}-{arch}.exe");
	let filename = url.rsplit('/').next().unwrap_or("");
	if filename != expected {
		return Err(format!(
			"versions manifest has unexpected Windows {arch} asset: {filename}"
		));
	}
	Ok(full.to_string())
}

fn looks_like_full_version(s: &str) -> bool {
	// ^\d+\.\d+\.\d+\.\d+\.g[0-9a-f]+$
	let Some((core, hash)) = s.split_once(".g") else {
		return false;
	};
	let parts: Vec<&str> = core.split('.').collect();
	parts.len() == 4
		&& parts
			.iter()
			.all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
		&& !hash.is_empty()
		&& hash.chars().all(|c| c.is_ascii_hexdigit())
}

/// Build the installer URL exactly like `downloadSp`.
pub fn installer_url(full_version: &str, arch: &str) -> String {
	let base = if full_version == TEMP_DOWNLOAD_VERSION && arch == "x64" {
		TEMP_DOWNLOAD_BASE
	} else {
		DOWNLOAD_BASE
	};
	format!("{base}/spotify_installer-{full_version}-{arch}.exe")
}

/// Fetch latest.json (raw -> githack -> worker). Returns (short version, full version).
pub fn fetch_latest(client: &HttpClient) -> Result<(String, String), String> {
	let mut errors = Vec::new();
	for url in LATEST_URLS {
		match client.get_text(url) {
			Ok(text) => match serde_json::from_str::<Value>(&text) {
				Ok(v) => {
					let short = v
						.get("version")
						.and_then(|x| x.as_str())
						.unwrap_or("")
						.to_string();
					let full = v
						.get("fullversion")
						.and_then(|x| x.as_str())
						.or_else(|| {
							v.get("data")
								.and_then(|d| d.get("fullversion"))
								.and_then(|x| x.as_str())
						})
						.unwrap_or("")
						.to_string();
					if !short.is_empty() || !full.is_empty() {
						return Ok((short, full));
					}
					errors.push(format!("{url}: unexpected JSON shape"));
				}
				Err(e) => errors.push(format!("{url}: {e}")),
			},
			Err(e) => errors.push(format!("{url}: {e}")),
		}
	}
	Err(errors.join(" | "))
}
