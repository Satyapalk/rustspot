//! SpotX-compatible patch engine: `xpui.spa` (JS/CSS/helpers) + Spotify binary patches.
//!
//! The rules come from the same `patches.json` feed the SpotX script uses. The
//! engine mirrors `Helper`, `extract`, `injection` and the main pipeline of
//! `run.ps1`, including PowerShell's case-insensitive regex replacement syntax.

use crate::api::{self, HttpClient};
use crate::options::PatchOptions;
use crate::spotify::{self, SpotifyInstall};
use crate::theme::LyricsColors;
use fancy_regex::{Captures, Regex};
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

pub const LAST_X86_FULL: (u64, u64, u64) = (1, 2, 53);
pub const LAST_WIN7_FULL: (u64, u64, u64) = (1, 2, 5);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Level {
	Info,
	Ok,
	Warn,
	Err,
	Step,
	/// Pattern did not exist in this Spotify build (SpotX prints these in red).
	Miss,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StageId {
	Detect,
	Feed,
	Backup,
	Spa,
	Binary,
	Finish,
}

impl StageId {
	pub fn all() -> [StageId; 6] {
		[
			StageId::Detect,
			StageId::Feed,
			StageId::Backup,
			StageId::Spa,
			StageId::Binary,
			StageId::Finish,
		]
	}
	pub fn label(&self) -> &'static str {
		match self {
			StageId::Detect => "Detect",
			StageId::Feed => "Feed",
			StageId::Backup => "Backup",
			StageId::Spa => "xpui.spa",
			StageId::Binary => "Binary",
			StageId::Finish => "Done",
		}
	}
	pub fn index(&self) -> usize {
		match self {
			StageId::Detect => 0,
			StageId::Feed => 1,
			StageId::Backup => 2,
			StageId::Spa => 3,
			StageId::Binary => 4,
			StageId::Finish => 5,
		}
	}
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StageState {
	Pending,
	Active,
	Done,
	Skipped,
	Failed,
}

/// Sink for everything the engine wants to tell the user.
pub trait Reporter {
	fn log(&mut self, level: Level, text: &str);
	fn stage(&mut self, _stage: StageId, _state: StageState, _detail: &str) {}
	fn progress(&mut self, _done: u64, _total: Option<u64>) {}
}

/// Simple collector used by the headless self-test.
#[derive(Default)]
pub struct VecReporter {
	pub lines: Vec<(Level, String)>,
}

impl Reporter for VecReporter {
	fn log(&mut self, level: Level, text: &str) {
		self.lines.push((level, text.to_string()));
	}
}

#[derive(Default, Clone, Debug)]
pub struct Tally {
	pub applied: usize,
	pub missing: usize,
}

#[derive(Clone, Debug)]
pub struct PatchOutcome {
	pub version: String,
	pub dir: PathBuf,
	pub feed_source: &'static str,
	pub applied: usize,
	pub missing: usize,
	pub spa_rules: usize,
	pub binary_rules: usize,
	pub skipped_binary: bool,
	pub scripts_injected: usize,
}

// ---------------------------------------------------------------------------
// xpui.spa archive handling
// ---------------------------------------------------------------------------

pub struct SpaArchive {
	entries: Vec<(String, Vec<u8>)>,
	map: HashMap<String, usize>,
}

impl SpaArchive {
	pub fn read(path: &Path) -> Result<Self, String> {
		let file =
			std::fs::File::open(path).map_err(|e| format!("open {}: {e}", path.display()))?;
		let mut zip = zip::ZipArchive::new(file).map_err(|e| format!("not a valid zip: {e}"))?;
		let mut entries: Vec<(String, Vec<u8>)> = Vec::with_capacity(zip.len());
		let mut map = HashMap::new();
		for i in 0..zip.len() {
			let mut f = zip.by_index(i).map_err(|e| format!("entry {i}: {e}"))?;
			if f.is_dir() {
				continue;
			}
			let name = f.name().to_string();
			let mut data = Vec::with_capacity(f.size() as usize);
			f.read_to_end(&mut data)
				.map_err(|e| format!("read {name}: {e}"))?;
			map.insert(name.clone(), entries.len());
			entries.push((name, data));
		}
		Ok(Self { entries, map })
	}

	/// Write the archive atomically (temp file + replace).
	pub fn write(&self, path: &Path) -> Result<(), String> {
		let tmp = path.with_extension("spa.rustspot-tmp");
		{
			let file = std::fs::File::create(&tmp)
				.map_err(|e| format!("create {}: {e}", tmp.display()))?;
			let mut zw = zip::ZipWriter::new(file);
			let opts = zip::write::SimpleFileOptions::default()
				.compression_method(zip::CompressionMethod::Deflated);
			for (name, data) in &self.entries {
				zw.start_file(name.as_str(), opts)
					.map_err(|e| format!("zip start {name}: {e}"))?;
				zw.write_all(data)
					.map_err(|e| format!("zip write {name}: {e}"))?;
			}
			zw.finish().map_err(|e| format!("zip finish: {e}"))?;
		}
		if std::fs::rename(&tmp, path).is_err() {
			std::fs::copy(&tmp, path).map_err(|e| format!("replace {}: {e}", path.display()))?;
			let _ = std::fs::remove_file(&tmp);
		}
		Ok(())
	}

	pub fn has(&self, name: &str) -> bool {
		self.map.contains_key(name)
	}

	pub fn names(&self) -> Vec<String> {
		self.entries.iter().map(|(n, _)| n.clone()).collect()
	}

	pub fn get(&self, name: &str) -> Option<&[u8]> {
		self.map.get(name).map(|&i| self.entries[i].1.as_slice())
	}

	pub fn get_text(&self, name: &str) -> Option<String> {
		self.get(name)
			.map(|b| String::from_utf8_lossy(b).into_owned())
	}

	pub fn set(&mut self, name: &str, data: Vec<u8>) {
		if let Some(&i) = self.map.get(name) {
			self.entries[i].1 = data;
		} else {
			self.map.insert(name.to_string(), self.entries.len());
			self.entries.push((name.to_string(), data));
		}
	}

	pub fn set_text(&mut self, name: &str, text: String) {
		self.set(name, text.into_bytes());
	}

	/// `extract -counts 'one' ... -add $items`: append `\n<item>` lines.
	pub fn append_lines(&mut self, name: &str, items: &[String]) {
		if items.is_empty() {
			return;
		}
		let Some(mut current) = self.get_text(name) else {
			return;
		};
		for item in items {
			current.push_str("\r\n");
			current.push_str(item);
		}
		self.set_text(name, current);
	}

	/// `extract -counts 'more' -name '*.js'`: all entries matching a simple suffix/prefix glob,
	/// excluding anything under `spotx-helper`.
	pub fn matching(&self, pattern: &str) -> Vec<String> {
		let (prefix, suffix) = match pattern.split_once('*') {
			Some((a, b)) => (a, b),
			None => (pattern, ""),
		};
		self.entries
			.iter()
			.map(|(n, _)| n)
			.filter(|n| !n.split('/').any(|p| p == "spotx-helper"))
			.filter(|n| n.starts_with(prefix) && n.ends_with(suffix))
			.cloned()
			.collect()
	}
}

// ---------------------------------------------------------------------------
// PowerShell-compatible regex replacement
// ---------------------------------------------------------------------------

/// PowerShell `-replace` is case-insensitive; scoped inline flag keeps patterns intact.
fn compile(pattern: &str) -> Result<Regex, String> {
	Regex::new(&format!("(?i:{pattern})"))
		.or_else(|_| Regex::new(pattern))
		.map_err(|e| e.to_string())
}

/// Expand a .NET-style substitution string using the captures of one match.
fn expand_replacement(template: &str, caps: &Captures<'_, str>) -> String {
	let mut out = String::with_capacity(template.len() + 16);
	let chars: Vec<char> = template.chars().collect();
	let mut i = 0;
	while i < chars.len() {
		let c = chars[i];
		if c != '$' || i + 1 >= chars.len() {
			out.push(c);
			i += 1;
			continue;
		}
		let next = chars[i + 1];
		match next {
			'$' => {
				out.push('$');
				i += 2;
			}
			'&' => {
				if let Some(m) = caps.get(0) {
					out.push_str(m.as_str());
				}
				i += 2;
			}
			'+' => {
				let mut last: Option<String> = None;
				let mut g = 1;
				while let Some(m) = caps.get(g) {
					last = Some(m.as_str().to_string());
					g += 1;
				}
				if let Some(s) = last {
					out.push_str(&s);
				}
				i += 2;
			}
			'_' => {
				if let Some(m) = caps.get(0) {
					out.push_str(m.as_str());
				}
				i += 2;
			}
			'{' => {
				if let Some(end) = chars[i + 2..].iter().position(|&x| x == '}') {
					let name: String = chars[i + 2..i + 2 + end].iter().collect();
					if let Ok(n) = name.parse::<usize>() {
						if let Some(m) = caps.get(n) {
							out.push_str(m.as_str());
						}
					} else if let Some(m) = caps.name(&name) {
						out.push_str(m.as_str());
					}
					i += 3 + end;
				} else {
					out.push('$');
					i += 1;
				}
			}
			d if d.is_ascii_digit() => {
				// Greedy: parse the longest digit run that is a valid group,
				// then shorten if needed (.NET behaviour).
				let mut end = i + 1;
				while end < chars.len() && chars[end].is_ascii_digit() {
					end += 1;
				}
				let digits: String = chars[i + 1..end].iter().collect();
				let mut consumed = 0usize;
				let mut chosen: Option<String> = None;
				for take in (1..=digits.len()).rev() {
					if let Ok(n) = digits[..take].parse::<usize>() {
						if let Some(m) = caps.get(n) {
							chosen = Some(m.as_str().to_string());
							consumed = take;
							break;
						}
					}
				}
				if let Some(s) = chosen {
					out.push_str(&s);
					i += 1 + consumed;
				} else {
					out.push('$');
					i += 1;
				}
			}
			_ => {
				out.push('$');
				i += 1;
			}
		}
	}
	out
}

/// PowerShell `-f` style formatting for the `{0}`, `{1}` placeholders in patches.json.
pub fn dotnet_format(template: &str, args: &[&str]) -> String {
	let mut out = String::with_capacity(template.len() + 32);
	let chars: Vec<char> = template.chars().collect();
	let mut i = 0;
	while i < chars.len() {
		match chars[i] {
			'{' => {
				if i + 1 < chars.len() && chars[i + 1] == '{' {
					out.push('{');
					i += 2;
				} else if let Some(end) = chars[i + 1..].iter().position(|&x| x == '}') {
					let inner: String = chars[i + 1..i + 1 + end].iter().collect();
					if let Ok(n) = inner.parse::<usize>() {
						if let Some(a) = args.get(n) {
							out.push_str(a);
						} else {
							out.push('{');
							out.push_str(&inner);
							out.push('}');
						}
					} else {
						out.push('{');
						out.push_str(&inner);
						out.push('}');
					}
					i += end + 2;
				} else {
					out.push('{');
					i += 1;
				}
			}
			'}' => {
				if i + 1 < chars.len() && chars[i + 1] == '}' {
					out.push('}');
					i += 2;
				} else {
					out.push('}');
					i += 1;
				}
			}
			c => {
				out.push(c);
				i += 1;
			}
		}
	}
	out
}

fn as_strings(v: Option<&Value>) -> Vec<String> {
	match v {
		Some(Value::String(s)) => vec![s.clone()],
		Some(Value::Array(a)) => a
			.iter()
			.map(|x| x.as_str().map(|s| s.to_string()).unwrap_or_default())
			.collect(),
		_ => Vec::new(),
	}
}

fn is_disabled(patch: &Value) -> bool {
	patch
		.get("disable")
		.and_then(|d| d.as_bool())
		.unwrap_or(false)
}

fn version_of(patch: &Value) -> (Option<&str>, Option<&str>) {
	let ver = patch.get("version");
	(
		ver.and_then(|v| v.get("fr")).and_then(|x| x.as_str()),
		ver.and_then(|v| v.get("to")).and_then(|x| x.as_str()),
	)
}

/// `Test-PatchVersionMatch`: the patch is enabled and `fr <= version <= to`.
pub fn patch_active(patch: &Value, version3: (u64, u64, u64)) -> bool {
	if is_disabled(patch) {
		return false;
	}
	let (fr, to) = version_of(patch);
	spotify::in_range(version3, fr, to)
}

/// Apply one patch object (`match` + `replace`, each string or array) to `text`.
pub fn apply_patchset(
	text: &str,
	patch: &Value,
	label: &str,
	tally: &mut Tally,
	rep: &mut dyn Reporter,
) -> String {
	let matches = as_strings(patch.get("match"));
	let replaces = as_strings(patch.get("replace"));
	if matches.is_empty() || replaces.is_empty() {
		return text.to_string();
	}
	let multi = matches.len() > 1;
	let mut current = text.to_string();
	for (i, pattern) in matches.iter().enumerate() {
		let Some(replacement) = replaces.get(i) else {
			break;
		};
		if pattern.is_empty() {
			continue;
		}
		let re = match compile(pattern) {
			Ok(r) => r,
			Err(e) => {
				rep.log(Level::Warn, &format!("Regex error in {label}: {e}"));
				tally.missing += 1;
				continue;
			}
		};
		let mut count = 0usize;
		let replaced = {
			let result = re.replace_all(&current, |caps: &Captures<'_, str>| {
				count += 1;
				expand_replacement(replacement, caps)
			});
			result.into_owned()
		};
		if count > 0 {
			current = replaced;
			tally.applied += 1;
			rep.log(
				Level::Ok,
				&format!(
					"Patched {label}{} ({} match{})",
					if multi {
						format!(" [{}]", i + 1)
					} else {
						String::new()
					},
					count,
					if count == 1 { "" } else { "es" }
				),
			);
		} else {
			tally.missing += 1;
			rep.log(
				Level::Miss,
				&format!(
					"Not found in this build: {label}{}",
					if multi {
						format!(" [{}]", i + 1)
					} else {
						String::new()
					}
				),
			);
		}
	}
	current
}

/// Apply a named key of a JSON object to an entry of the archive.
fn patch_entry_key(
	spa: &mut SpaArchive,
	entry: &str,
	set: &Value,
	key: &str,
	label: &str,
	version3: (u64, u64, u64),
	tally: &mut Tally,
	rep: &mut dyn Reporter,
) {
	let Some(patch) = set.get(key) else {
		return;
	};
	if !patch_active(patch, version3) {
		return;
	}
	if patch.get("match").is_none() || patch.get("replace").is_none() {
		return;
	}
	let Some(current) = spa.get_text(entry) else {
		rep.log(Level::Warn, &format!("Archive entry not found: {entry}"));
		return;
	};
	let next = apply_patchset(&current, patch, label, tally, rep);
	if next != current {
		spa.set_text(entry, next);
	}
}

/// Apply every key of a JSON object (in order) to one archive entry.
fn patch_entry_set(
	spa: &mut SpaArchive,
	entry: &str,
	set: &Value,
	label_prefix: &str,
	version3: (u64, u64, u64),
	skip: &[&str],
	tally: &mut Tally,
	rep: &mut dyn Reporter,
) {
	let Some(obj) = set.as_object() else {
		return;
	};
	for key in obj.keys() {
		if skip.contains(&key.as_str()) {
			continue;
		}
		patch_entry_key(
			spa,
			entry,
			set,
			key,
			&format!("{label_prefix}{key}"),
			version3,
			tally,
			rep,
		);
	}
}

// ---------------------------------------------------------------------------
// Helper injection (index.html <script>/<link> wiring)
// ---------------------------------------------------------------------------

fn index_references(index: &str, resource: &str, is_script: bool) -> bool {
	let lower = index.to_ascii_lowercase();
	let res = resource.to_ascii_lowercase();
	let tag = if is_script { "script" } else { "link" };
	let attr = if is_script { "src" } else { "href" };
	// Walk every tag opening and check its attributes.
	let mut from = 0usize;
	while let Some(pos) = lower[from..].find(&format!("<{tag}")) {
		let start = from + pos;
		let Some(close) = lower[start..].find('>') else {
			break;
		};
		let tag_text = &lower[start..start + close];
		let needle_dq = format!("{attr}=\"{res}\"");
		let needle_sq = format!("{attr}='{res}'");
		if tag_text.contains(&needle_dq) || tag_text.contains(&needle_sq) {
			return true;
		}
		from = start + close;
	}
	false
}

/// Mirror of SpotX's `injection`: write helper files and wire them into `index.html`.
pub fn injection(
	spa: &mut SpaArchive,
	folder: &str,
	files: &[(&str, String)],
	only: Option<&[&str]>,
	rep: &mut dyn Reporter,
) -> bool {
	for (name, content) in files {
		spa.set_text(&format!("{folder}/{name}"), content.clone());
	}
	let Some(mut index) = spa.get_text("index.html") else {
		rep.log(
			Level::Warn,
			"index.html not found in xpui.spa; helpers were added but not linked",
		);
		return false;
	};
	let mut head_idx = index.find("</head>");
	let mut script_idx = index.find("<script");
	if head_idx.is_none() && script_idx.is_none() {
		rep.log(
			Level::Warn,
			"<script> or </head> tag was not found in index.html",
		);
		return false;
	}
	let inject_list: Vec<&str> = only
		.map(|v| v.to_vec())
		.unwrap_or_else(|| files.iter().map(|(n, _)| *n).collect());
	let mut added = 0usize;
	for file in inject_list {
		let resource = format!("/{folder}/{file}");
		let is_script = file.ends_with(".js");
		let is_css = file.ends_with(".css");
		if !is_script && !is_css {
			continue;
		}
		if index_references(&index, &resource, is_script) {
			continue;
		}
		let tag = if is_script {
			format!("<script defer=\"defer\" src=\"{resource}\"></script>")
		} else {
			format!("<link href=\"{resource}\" rel=\"stylesheet\">")
		};
		let insert_at = if is_script {
			match script_idx.or(head_idx) {
				Some(i) => i,
				None => continue,
			}
		} else {
			match head_idx.or(script_idx) {
				Some(i) => i,
				None => continue,
			}
		};
		index.insert_str(insert_at, &tag);
		let len = tag.len();
		if is_script {
			if let Some(h) = head_idx.as_mut() {
				if *h >= insert_at {
					*h += len;
				}
			}
		} else if let Some(s) = script_idx.as_mut() {
			if *s >= insert_at {
				*s += len;
			}
		}
		added += 1;
	}
	spa.set_text("index.html", index);
	rep.log(
		Level::Ok,
		&format!(
			"Injected {folder} helpers ({} link{} added)",
			added,
			if added == 1 { "" } else { "s" }
		),
	);
	true
}

// ---------------------------------------------------------------------------
// Remote resources (helpers + lyrics templates + login.spa)
// ---------------------------------------------------------------------------

pub struct Resources {
	pub check_version: String,
	pub section_block: String,
	pub goofy: String,
	pub lyrics_rules: String,
	pub lyrics_colors: String,
	pub login_spa: Option<Vec<u8>>,
	pub live: bool,
}

impl Resources {
	pub fn fetch(
		client: &HttpClient,
		mirror: bool,
		version3: (u64, u64, u64),
		opts: &PatchOptions,
		rep: &mut dyn Reporter,
	) -> Self {
		let mut any_live = false;
		let mut get_text =
			|path: &str, fallback: &str, name: &str, rep: &mut dyn Reporter| -> String {
				match api::fetch_repo_text(client, mirror, path) {
					Ok(t) if !t.trim().is_empty() => {
						any_live = true;
						rep.log(
							Level::Info,
							&format!(
								"Fetched {name} from {} repo feed",
								if mirror { "mirror" } else { "raw" }
							),
						);
						t
					}
					Ok(_) => {
						rep.log(
							Level::Warn,
							&format!("{name} feed was empty; using bundled snapshot"),
						);
						fallback.to_string()
					}
					Err(e) => {
						rep.log(
							Level::Warn,
							&format!("{name} feed unavailable ({e}); using bundled snapshot"),
						);
						fallback.to_string()
					}
				}
			};

		let check_version = get_text(
			api::RESOURCE_CHECK_VERSION,
			include_str!("../assets/checkVersion.js"),
			"checkVersion.js",
			rep,
		);
		let section_block = get_text(
			api::RESOURCE_SECTION_BLOCK,
			include_str!("../assets/sectionBlock.js"),
			"sectionBlock.js",
			rep,
		);
		let goofy = get_text(
			api::RESOURCE_GOOFY,
			include_str!("../assets/goofyHistory.js"),
			"goofyHistory.js",
			rep,
		);
		let lyrics_rules = get_text(
			api::RESOURCE_LYRICS_RULES,
			include_str!("../assets/lyrics_rules.css"),
			"lyrics rules.css",
			rep,
		);
		let lyrics_colors = get_text(
			api::RESOURCE_LYRICS_COLORS,
			include_str!("../assets/lyrics_colors.css"),
			"lyrics colors.css",
			rep,
		);

		let login_spa = if version3 >= (1, 1, 87) && version3 <= (1, 2, 5) && !opts.skip_binary {
			match api::fetch_repo_bytes(client, mirror, api::RESOURCE_LOGIN_SPA) {
				Ok(b) if !b.is_empty() => {
					any_live = true;
					Some(b)
				}
				_ => Some(include_bytes!("../assets/login.spa").to_vec()),
			}
		} else {
			None
		};

		Self {
			check_version,
			section_block,
			goofy,
			lyrics_rules,
			lyrics_colors,
			login_spa,
			live: any_live,
		}
	}
}

// ---------------------------------------------------------------------------
// ForcedExp: build enable/disable/custom lists for the installed version
// ---------------------------------------------------------------------------

fn exp_keep(entry: &Value, version3: (u64, u64, u64)) -> bool {
	let Some(ver) = entry.get("version") else {
		return true;
	};
	let to = ver.get("to").and_then(|x| x.as_str()).unwrap_or("");
	let fr = ver.get("fr").and_then(|x| x.as_str()).unwrap_or("");
	if to.is_empty() {
		return true;
	}
	let to_ok = spotify::parse3(to).map(|t| t >= version3).unwrap_or(false);
	let fr_ok = spotify::parse3(fr).map(|f| f <= version3).unwrap_or(false);
	fr_ok && to_ok
}

fn move_exp(enable: &mut Map<String, Value>, disable: &mut Map<String, Value>, key: &str) {
	if let Some(v) = enable.remove(key) {
		disable.insert(key.to_string(), v);
	}
}

fn build_forced_exp(others: &Value, opts: &PatchOptions, version3: (u64, u64, u64)) -> String {
	let mut enable = others
		.get("EnableExp")
		.and_then(|v| v.as_object())
		.cloned()
		.unwrap_or_default();
	let mut disable = others
		.get("DisableExp")
		.and_then(|v| v.as_object())
		.cloned()
		.unwrap_or_default();
	let mut custom = others
		.get("CustomExp")
		.and_then(|v| v.as_object())
		.cloned()
		.unwrap_or_default();

	// Disable noisy experiments (moved from Enable to Disable).
	if version3 <= (1, 2, 56) {
		move_exp(&mut enable, &mut disable, "HomeCarousels");
	}
	move_exp(&mut enable, &mut disable, "SearchSuggestions");
	move_exp(&mut enable, &mut disable, "NewOverlayScrollbars");
	move_exp(&mut enable, &mut disable, "PeekNpv");
	if opts.podcasts_off {
		move_exp(&mut enable, &mut disable, "HomePin");
	}
	if version3 == (1, 2, 37) || version3 == (1, 2, 38) {
		move_exp(&mut enable, &mut disable, "DevicePickerSidePanel");
	}
	enable.remove("RightSidebarLyrics");
	if let Some(v) = custom.get_mut("LyricsVariationsInNPV") {
		if let Some(obj) = v.as_object_mut() {
			obj.insert("value".into(), json!("CONTROL"));
		}
	}
	if version3 >= (1, 3, 1) {
		if let Some(v) = custom.get_mut("SkipNextTooltip") {
			if let Some(obj) = v.as_object_mut() {
				obj.insert("value".into(), json!("compact"));
			}
		}
	}
	if version3 == (1, 2, 30) {
		move_exp(&mut enable, &mut disable, "QueueOnRightPanel");
	}
	if version3 <= (1, 2, 50) {
		move_exp(&mut enable, &mut disable, "Plus");
		move_exp(&mut enable, &mut disable, "AlignedCurationSavedIn");
	}
	// No top search bar in this RustSpot build.
	move_exp(&mut enable, &mut disable, "GlobalNavBar");
	if let Some(v) = custom.get_mut("GlobalNavBar") {
		if let Some(obj) = v.as_object_mut() {
			obj.insert("value".into(), json!("control"));
		}
	}
	if version3 <= (1, 2, 45) {
		move_exp(&mut enable, &mut disable, "RecentSearchesDropdown");
	}
	if version3 <= (1, 2, 50) {
		move_exp(&mut enable, &mut disable, "HeBringsNpb");
	}
	if version3 <= (1, 2, 62) {
		move_exp(&mut enable, &mut disable, "ImprovedCinemaMode");
		move_exp(&mut enable, &mut disable, "ImprovedCinemaModeCanvas");
	}
	// New theme (versions above 1.2.13): do not enable RightSidebarColors unless requested.
	enable.remove("RightSidebarColors");

	if !opts.premium {
		for key in [
			"RemoteDownloads",
			"Magpie",
			"MagpiePrompting",
			"MagpieScheduling",
			"MagpieCuration",
			"MagpieAudiobookRows",
		] {
			enable.remove(key);
		}
	}

	// Drop experiments that do not target this Spotify version.
	enable.retain(|_, v| exp_keep(v, version3));
	disable.retain(|_, v| exp_keep(v, version3));
	custom.retain(|_, v| exp_keep(v, version3));

	let names = |m: &Map<String, Value>| -> Vec<String> {
		m.values()
			.filter_map(|v| v.get("name").and_then(|n| n.as_str()))
			.map(|s| s.to_string())
			.collect()
	};
	let enable_names = names(&enable);
	let disable_names = names(&disable);
	let custom_names: Vec<String> = custom
		.values()
		.filter_map(|v| {
			let name = v.get("name").and_then(|n| n.as_str())?;
			let value = v.get("value").and_then(|n| n.as_str()).unwrap_or("");
			Some(format!("{{name:'{name}',value:'{value}'}}"))
		})
		.collect();

	let enable_text = if enable_names.is_empty() {
		"[]".to_string()
	} else {
		format!("['{}']", enable_names.join("','"))
	};
	let disable_text = if disable_names.is_empty() {
		"[]".to_string()
	} else {
		format!("['{}']", disable_names.join("','"))
	};
	let custom_text = if custom_names.is_empty() {
		"[]".to_string()
	} else {
		format!("[{}]", custom_names.join(","))
	};

	let mut replace = others
		.get("ForcedExp")
		.and_then(|f| f.get("replace"))
		.and_then(|r| r.as_str())
		.unwrap_or("")
		.to_string();
	replace = replace.replace("enable:[]", &format!("enable:{enable_text}"));
	replace = replace.replace("disable:[]", &format!("disable:{disable_text}"));
	replace = replace.replace("custom:[]", &format!("custom:{custom_text}"));
	replace
}

// ---------------------------------------------------------------------------
// xpui.spa patching
// ---------------------------------------------------------------------------

struct SpaResult {
	tally: Tally,
	injected: usize,
}

fn patch_xpui(
	spa: &mut SpaArchive,
	patches: &Value,
	opts: &PatchOptions,
	version3: (u64, u64, u64),
	version_raw: &str,
	resources: &Resources,
	rep: &mut dyn Reporter,
) -> SpaResult {
	let mut tally = Tally::default();
	let mut injected = 0usize;
	let free = patches.get("free").cloned().unwrap_or(Value::Null);
	let others = patches.get("others").cloned().unwrap_or(Value::Null);
	let various = patches.get("VariousJs").cloned().unwrap_or(Value::Null);

	// --- OffadsonFullscreen: free-tier patches (fullscreen, ads, upgrade, sponsors) ---
	if !opts.premium {
		patch_entry_set(
			spa,
			"xpui.js",
			&free,
			"free.",
			version3,
			&[],
			&mut tally,
			rep,
		);
	} else {
		rep.log(Level::Info, "Premium mode: skipping free-tier patches");
	}

	// --- ForcedExp: rewrite the remote-config experiment table ---
	if let Some(forced) = others.get("ForcedExp") {
		if patch_active(forced, version3) {
			let mut forced = forced.clone();
			let replace = build_forced_exp(&others, opts, version3);
			if let Some(obj) = forced.as_object_mut() {
				obj.insert("replace".into(), json!(replace));
			}
			if let Some(current) = spa.get_text("xpui.js") {
				let mut next = apply_patchset(&current, &forced, "ForcedExp", &mut tally, rep);
				// SpotX's `extract -add` appends the marker unconditionally after the helper runs.
				if let Some(add) = others
					.get("byspotx")
					.and_then(|b| b.get("add"))
					.and_then(|a| a.as_str())
				{
					next.push_str("\r\n");
					next.push_str(add);
					rep.log(Level::Ok, &format!("Added marker: {add}"));
				}
				if next != current {
					spa.set_text("xpui.js", next);
				}
			} else {
				rep.log(Level::Warn, "Archive entry not found: xpui.js");
			}
		}
	}

	// --- checkVersion.js (update check + optional telemetry) ---
	if !opts.send_version_off {
		if injection(
			spa,
			"spotx-helper",
			&[("checkVersion.js", resources.check_version.clone())],
			None,
			rep,
		) {
			injected += 1;
		}
	} else {
		rep.log(Level::Info, "Telemetry off: checkVersion.js not injected");
	}

	// --- sectionBlock.js (hide podcasts / ad sections / canvases) ---
	if let Some(calltype) = opts.calltype() {
		if !(calltype == "'canvas'" && version3 <= (1, 2, 44)) {
			let section = resources.section_block.replace(
				"sectionBlock(data, '')",
				&format!("sectionBlock(data, {calltype})"),
			);
			if injection(
				spa,
				"spotx-helper",
				&[("sectionBlock.js", section)],
				None,
				rep,
			) {
				injected += 1;
				rep.log(Level::Ok, &format!("Home filter mode: {calltype}"));
			}
		}
	}

	// --- goofyHistory.js (opt-in history form) ---
	if opts.goofy_enabled() {
		if injection(
			spa,
			"spotx-helper",
			&[("goofyHistory.js", resources.goofy.clone())],
			None,
			rep,
		) {
			injected += 1;
		}
	}

	// --- lyrics color cards (static lyrics theme) ---
	let theme_name = opts.lyrics_stat.trim();
	if !theme_name.is_empty() && theme_name != "off" {
		let themes = crate::theme::bundled_lyrics_themes();
		if let Some(colors) = themes.get(theme_name) {
			let colors_css = resources
				.lyrics_colors
				.replace("{{past}}", &colors.pasttext)
				.replace("{{current}}", &colors.current)
				.replace("{{next}}", &colors.next)
				.replace("{{hover}}", &colors.hover)
				.replace("{{background}}", &colors.background)
				.replace("{{musixmatch}}", &colors.maxmatch);
			let files = [
				("rules.css", resources.lyrics_rules.clone()),
				("colors.css", colors_css),
			];
			if injection(
				spa,
				"spotx-helper/lyrics-color",
				&files,
				Some(&["rules.css"]),
				rep,
			) {
				injected += 1;
			}
		} else {
			rep.log(Level::Warn, &format!("Unknown lyrics theme: {theme_name}"));
		}
	}

	// --- Home v2 + mini player fixes ---
	patch_entry_key(
		spa,
		"home-v2.js",
		&others,
		"fixHomeV2EmptyResponseCheck",
		"others.fixHomeV2EmptyResponseCheck",
		version3,
		&mut tally,
		rep,
	);
	patch_entry_key(
		spa,
		"xpui-pip-mini-player.js",
		&others,
		"pipMiniPlayerRestore",
		"others.pipMiniPlayerRestore",
		version3,
		&mut tally,
		rep,
	);

	// --- VariousJs: product state mock, upgrade buttons, etc. ---
	let mut varjs = various.clone();
	if let Some(obj) = varjs.as_object_mut() {
		if opts.premium {
			for k in ["mock", "upgradeButton", "upgradeMenu"] {
				obj.remove(k);
			}
		}
		// fixTitlebarHeight only applies to the two specific 1.2.45 builds.
		let is_fix_titlebar_build =
			version_raw.starts_with("1.2.45.451") || version_raw.starts_with("1.2.45.454");
		if !is_fix_titlebar_build {
			obj.remove("fixTitlebarHeight");
		}
		obj.remove("lyrics-block"); // lyrics_block is off by default
		if !opts.devtools {
			obj.remove("dev-tools");
		}
		if !opts.goofy_enabled() {
			obj.remove("goofyhistory");
		}
		obj.remove("offrujs"); // ru translation is not part of RustSpot
		if opts.premium {
			obj.remove("product_state");
		}
	}
	if opts.devtools {
		// Keep only the xpui.js-side rule (index 1) here; the settings-route part
		// is applied to xpui-routes-desktop-settings.js below.
		if let Some(dev) = varjs.get_mut("dev-tools").and_then(|d| d.as_object_mut()) {
			let m = dev
				.get("match")
				.and_then(|v| v.as_array())
				.cloned()
				.unwrap_or_default();
			let r = dev
				.get("replace")
				.and_then(|v| v.as_array())
				.cloned()
				.unwrap_or_default();
			if m.len() >= 2 {
				dev.insert("match".into(), Value::Array(vec![m[1].clone()]));
				if r.len() >= 2 {
					dev.insert("replace".into(), Value::Array(vec![r[1].clone()]));
				}
			}
		}
	}
	if opts.goofy_enabled() {
		let formatted: Option<String> = varjs
			.get("goofyhistory")
			.and_then(|g| g.get("replace"))
			.and_then(|r| r.as_str())
			.map(|repl| {
				let url = format!("\"{}\"", opts.goofy_url.trim());
				let id = format!("\"{}\"", opts.goofy_id.trim());
				dotnet_format(repl, &[&url, &id])
			});
		if let Some(formatted) = formatted {
			if let Some(obj) = varjs
				.get_mut("goofyhistory")
				.and_then(|g| g.as_object_mut())
			{
				obj.insert("replace".into(), json!(formatted));
			}
		}
	}
	if !opts.premium {
		// Format the product_state replacement with the premium pairs.
		let formatted: Option<String> = {
			let patch = varjs.get("product_state");
			let repl = patch
				.and_then(|p| p.get("replace"))
				.and_then(|r| r.as_str())
				.map(|s| s.to_string());
			let adds = patch
				.and_then(|p| p.get("add"))
				.and_then(|a| a.as_str())
				.unwrap_or("");
			repl.map(|repl| {
				let pairs = format!("{{pairs:{{{adds}}}}}");
				dotnet_format(&repl, &[&pairs])
			})
		};
		if let Some(formatted) = formatted {
			if let Some(obj) = varjs
				.get_mut("product_state")
				.and_then(|p| p.as_object_mut())
			{
				obj.insert("replace".into(), json!(formatted));
			}
		}
	}
	patch_entry_set(
		spa,
		"xpui.js",
		&varjs,
		"VariousJs.",
		version3,
		&[],
		&mut tally,
		rep,
	);

	// --- Developer mode settings route (versions >= 1.2.35) ---
	if opts.devtools && version3 >= (1, 2, 35) {
		if let Some(dev) = various.get("dev-tools") {
			let m = dev
				.get("match")
				.and_then(|v| v.as_array())
				.cloned()
				.unwrap_or_default();
			let r = dev
				.get("replace")
				.and_then(|v| v.as_array())
				.cloned()
				.unwrap_or_default();
			if m.len() >= 3 && r.len() >= 3 {
				// SpotX copies dev-tools, keeps rules 0 and 2, lowers `fr` to 1.2.35
				// (the `to` bound stays 1.2.37) and applies it to the settings route.
				let mut copy = dev.clone();
				if let Some(obj) = copy.as_object_mut() {
					obj.insert(
						"match".into(),
						Value::Array(vec![m[0].clone(), m[2].clone()]),
					);
					obj.insert(
						"replace".into(),
						Value::Array(vec![r[0].clone(), r[2].clone()]),
					);
					let mut vc = dev.get("version").cloned().unwrap_or_else(|| json!({}));
					if let Some(vo) = vc.as_object_mut() {
						vo.insert("fr".into(), json!("1.2.35"));
					}
					obj.insert("version".into(), vc);
				}
				patch_entry_key(
					spa,
					"xpui-routes-desktop-settings.js",
					&json!({ "dev-tools": copy }),
					"dev-tools",
					"others.dev-tools",
					version3,
					&mut tally,
					rep,
				);
			}
		}
	}

	// --- Search fixes (1.1.85 – 1.2.57) ---
	if version3 >= (1, 1, 85) && version3 <= (1, 2, 57) {
		let file = if version3 >= (1, 2, 45) {
			"xpui.js"
		} else {
			"xpui-routes-search.js"
		};
		patch_entry_key(
			spa,
			file,
			&others,
			"searchFixes",
			"others.searchFixes",
			version3,
			&mut tally,
			rep,
		);
	}

	// --- Hide Collaborators icon (applied unless disabled or account is Premium) ---
	if !opts.premium && opts.hide_collab {
		patch_entry_key(
			spa,
			"xpui-routes-playlist.js",
			&others,
			"collaboration",
			"others.collaboration",
			version3,
			&mut tally,
			rep,
		);
	}

	// --- "More about SpotX" links in the About dialog ---
	if let Some(desc) = others.get("discriptions") {
		if patch_active(desc, version3) {
			let svg_tg = desc.get("svgtg").and_then(|v| v.as_str()).unwrap_or("");
			let svg_git = desc.get("svggit").and_then(|v| v.as_str()).unwrap_or("");
			let svg_faq = desc.get("svgfaq").and_then(|v| v.as_str()).unwrap_or("");
			if let Some(replace) = desc.get("replace").and_then(|v| v.as_str()) {
				let filled = dotnet_format(replace, &[svg_git, svg_tg, svg_faq]);
				let wrapped = format!("$1\"{filled}\"}})",);
				let mut copy = desc.clone();
				if let Some(obj) = copy.as_object_mut() {
					obj.insert("replace".into(), json!(wrapped));
				}
				patch_entry_key(
					spa,
					"xpui-desktop-modals.js",
					&json!({ "discriptions": copy }),
					"discriptions",
					"others.discriptions",
					version3,
					&mut tally,
					rep,
				);
			}
		}
	}

	// --- Disable Sentry ---
	let sentry_file = if version3 <= (1, 2, 56) {
		"vendor~xpui.js"
	} else {
		"xpui.js"
	};
	patch_entry_key(
		spa,
		sentry_file,
		&others,
		"disablesentry",
		"others.disablesentry",
		version3,
		&mut tally,
		rep,
	);

	// --- CSS additions ---
	let mut css_adds: Vec<String> = Vec::new();
	let add_if = |key: &str, version3: (u64, u64, u64), css_adds: &mut Vec<String>| {
		if let Some(patch) = others.get(key) {
			if patch_active(patch, version3) {
				if let Some(add) = patch.get("add").and_then(|a| a.as_str()) {
					css_adds.push(add.to_string());
				}
			}
		}
	};
	if !opts.premium {
		if version3 >= (1, 2, 30) {
			add_if("downloadquality", version3, &mut css_adds);
		}
		add_if("downloadicon", version3, &mut css_adds);
		add_if("submenudownload", version3, &mut css_adds);
		if version3 <= (1, 2, 29) {
			add_if("veryhighstream", version3, &mut css_adds);
		}
	}
	if opts.podcasts_off {
		add_if("block_subfeeds", version3, &mut css_adds);
	}
	add_if("fix-scrollbar", version3, &mut css_adds);
	if !css_adds.is_empty() {
		if spa.has("xpui.css") {
			let count = css_adds.len();
			spa.append_lines("xpui.css", &css_adds);
			rep.log(
				Level::Ok,
				&format!("Added {count} CSS rule block(s) to xpui.css"),
			);
		} else {
			rep.log(Level::Warn, "Archive entry not found: xpui.css");
		}
	}
	patch_entry_key(
		spa,
		"xpui.css",
		&others,
		"fix-old-theme",
		"others.fix-old-theme",
		version3,
		&mut tally,
		rep,
	);

	rep.log(
        Level::Info,
        "Minification passes (minjs/cssmin/htmlmin) are skipped by RustSpot; they are cosmetic and version-fragile",
    );

	SpaResult { tally, injected }
}

/// Allowed-value check for `themelyrics` keys (mirrors the draft ValidateSet).
pub fn lyrics_theme_ids() -> Vec<String> {
	crate::theme::LYRICS_ORDER
		.iter()
		.map(|s| s.to_string())
		.collect()
}

// ---------------------------------------------------------------------------
// Binary (Spotify.dll / Spotify.exe) patch engine
// ---------------------------------------------------------------------------

/// Bytes <-> "latin1" string: every byte maps to the char with the same value,
/// so regex patches can run on binary data and round-trip losslessly.
fn bytes_to_latin1(bytes: &[u8]) -> String {
	let mut s = String::with_capacity(bytes.len());
	for &b in bytes {
		s.push(b as char);
	}
	s
}

fn latin1_to_bytes(s: &str) -> Vec<u8> {
	s.chars().map(|c| c as u32 as u8).collect()
}

/// Mirror of `Test-BinaryBackupNeeded`: the binary is already patched when any
/// active patch's `add` verification regex matches it.
fn binary_looks_patched(text: &str, binary_patches: &Value, version3: (u64, u64, u64)) -> bool {
	let Some(obj) = binary_patches.as_object() else {
		return false;
	};
	for patch in obj.values() {
		if !patch_active(patch, version3) {
			continue;
		}
		let Some(add) = patch.get("add").and_then(|a| a.as_str()) else {
			continue;
		};
		if let Ok(re) = compile(add) {
			if matches!(re.is_match(text), Ok(true)) {
				return true;
			}
		}
	}
	false
}

fn build_binary_set(binary: &Value, opts: &PatchOptions, version3: (u64, u64, u64)) -> Value {
	let mut set = binary.clone();
	if let Some(obj) = set.as_object_mut() {
		if !opts.block_update {
			obj.remove("block_update");
		}
		if opts.premium {
			obj.remove("block_slots_2");
			obj.remove("block_slots_3");
		}
		let _ = version3;
	}
	set
}

/// Apply binary regex patches in memory. Returns (new_bytes, tally, changed).
fn patch_binary_bytes(
	bytes: &[u8],
	binary: &Value,
	opts: &PatchOptions,
	version3: (u64, u64, u64),
	rep: &mut dyn Reporter,
) -> (Vec<u8>, Tally, bool) {
	let mut tally = Tally::default();
	let set = build_binary_set(binary, opts, version3);
	let text = bytes_to_latin1(bytes);
	let mut current = text.clone();
	if let Some(obj) = set.as_object() {
		for key in obj.keys() {
			if let Some(patch) = set.get(key) {
				if patch_active(patch, version3) {
					current =
						apply_patchset(&current, patch, &format!("binary.{key}"), &mut tally, rep);
				}
			}
		}
	}
	let changed = current != text;
	if !changed {
		(bytes.to_vec(), tally, false)
	} else {
		(latin1_to_bytes(&current), tally, true)
	}
}

// ---------------------------------------------------------------------------
// High-level pipeline
// ---------------------------------------------------------------------------

fn write_file_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
	let tmp = path.with_extension("rustspot-tmp");
	std::fs::write(&tmp, bytes).map_err(|e| format!("write {}: {e}", tmp.display()))?;
	if std::fs::rename(&tmp, path).is_err() {
		std::fs::copy(&tmp, path).map_err(|e| format!("replace {}: {e}", path.display()))?;
		let _ = std::fs::remove_file(&tmp);
	}
	Ok(())
}

/// Full "Patch Spotify" flow: detect -> feed -> backups -> xpui.spa -> binary.
pub fn patch_installed(
	client: &HttpClient,
	opts: &PatchOptions,
	rep: &mut dyn Reporter,
) -> Result<PatchOutcome, String> {
	// ---- Detect ----
	rep.stage(
		StageId::Detect,
		StageState::Active,
		"Looking for Spotify Desktop",
	);
	let inst: SpotifyInstall = spotify::detect(Some(&opts.spotify_dir)).ok_or_else(|| {
		"Spotify Desktop was not found. Use \"Install latest Spotify\" first or check the folder."
			.to_string()
	})?;
	if inst.version3.0 == 0 {
		return Err(format!(
			"Could not read Spotify's version from {}. Reinstall Spotify.",
			inst.exe.display()
		));
	}
	rep.log(
		Level::Info,
		&format!(
			"Found Spotify {} at {} (binary engine: {})",
			inst.version_raw,
			inst.dir.display(),
			if inst.version3 >= (1, 2, 70) {
				"Spotify.dll"
			} else {
				"Spotify.exe"
			}
		),
	);
	rep.stage(
		StageId::Detect,
		StageState::Done,
		&format!("Spotify {} · {}", inst.version_raw, inst.dir.display()),
	);

	// ---- Feed ----
	rep.stage(
		StageId::Feed,
		StageState::Active,
		"Fetching patches.json and helpers",
	);
	let (patches, feed_source, feed_note) =
		match api::fetch_repo_text(client, opts.mirror, api::RESOURCE_PATCHES)
			.and_then(|t| serde_json::from_str::<Value>(&t).map_err(|e| e.to_string()))
		{
			Ok(v)
				if v.get("free").is_some()
					&& v.get("VariousJs").is_some()
					&& v.get("others").is_some() =>
			{
				rep.log(
					Level::Ok,
					"Loaded live patches.json from the SpotX repo feed",
				);
				(v, "live", String::from("live feed"))
			}
			Ok(_) => {
				rep.log(
					Level::Warn,
					"Live patches.json has an unexpected shape; using bundled snapshot",
				);
				(
					api::bundled_patches(),
					"bundled",
					String::from("bundled snapshot"),
				)
			}
			Err(e) => {
				rep.log(
					Level::Warn,
					&format!("Live patches.json unavailable ({e}); using bundled snapshot"),
				);
				(
					api::bundled_patches(),
					"bundled",
					String::from("bundled snapshot"),
				)
			}
		};
	if api::bundled_patches().is_null() {
		return Err("Bundled patches.json could not be parsed".to_string());
	}
	if opts.goofy_enabled() {
		rep.log(
            Level::Warn,
            "Goofy history is enabled: track URIs will be sent to the configured Google Form when Spotify plays",
        );
	}
	let resources = Resources::fetch(client, opts.mirror, inst.version3, opts, rep);
	rep.stage(
		StageId::Feed,
		StageState::Done,
		&format!("Patch feed ready ({feed_note})"),
	);

	// ---- Backup ----
	rep.stage(
		StageId::Backup,
		StageState::Active,
		"Closing Spotify and preparing backups",
	);
	if spotify::is_running() {
		rep.log(
			Level::Info,
			"Spotify is running; closing it so files can be replaced",
		);
		spotify::kill_running();
		std::thread::sleep(std::time::Duration::from_millis(1200));
	}

	if !inst.xpui.is_file() {
		if inst.dir.join("Apps").join("xpui").join("xpui.js").is_file() {
			return Err("A Spicetify-style Apps/xpui/xpui.js installation was found. RustSpot only patches xpui.spa; restore Spotify first.".to_string());
		}
		return Err(format!(
			"Apps/xpui.spa was not found in {}",
			inst.dir.display()
		));
	}

	let apps = inst.dir.join("Apps");
	let bak_spa = apps.join("xpui.bak");
	let exe_bak = inst.dir.join("Spotify.bak");
	let dll_bak = inst.dir.join("Spotify.dll.bak");
	let chrome_elf = inst.dir.join("chrome_elf.dll");
	let chrome_bak = inst.dir.join("chrome_elf.dll.bak");
	let use_dll = inst.version3 >= (1, 2, 70);
	let binary_path = if use_dll {
		inst.dll.clone()
	} else {
		inst.exe.clone()
	};
	let binary_bak = if use_dll {
		dll_bak.clone()
	} else {
		exe_bak.clone()
	};
	let binary_name = if use_dll {
		"Spotify.dll"
	} else {
		"Spotify.exe"
	};

	let mut spa =
		SpaArchive::read(&inst.xpui).map_err(|e| format!("Could not read Apps/xpui.spa: {e}"))?;
	if !spa.has("xpui.js") {
		if spa.has("xpui-snapshot.js") {
			return Err("This Spotify build stores its UI in xpui-snapshot.js (new snapshot format). RustSpot's zip patcher supports the classic xpui.js layout only.".to_string());
		}
		return Err("Archive entry not found: xpui.js".to_string());
	}

	let already_patched = xs_patched(&spa);
	if already_patched {
		rep.log(
			Level::Warn,
			"xpui.spa is already patched; restoring the clean backup first",
		);
		if !bak_spa.is_file() {
			return Err("xpui.spa is already patched but Apps/xpui.bak is missing. Reinstall Spotify and try again.".to_string());
		}
		std::fs::copy(&bak_spa, &inst.xpui).map_err(|e| format!("restore xpui.bak: {e}"))?;
		if binary_bak.is_file() {
			std::fs::copy(&binary_bak, &binary_path)
				.map_err(|e| format!("restore binary backup: {e}"))?;
		}
		if use_dll && chrome_bak.is_file() {
			std::fs::copy(&chrome_bak, &chrome_elf)
				.map_err(|e| format!("restore chrome_elf.dll: {e}"))?;
		}
		spa = SpaArchive::read(&inst.xpui)
			.map_err(|e| format!("Could not re-read restored xpui.spa: {e}"))?;
		rep.log(Level::Ok, "Clean Spotify files restored from backups");
	}

	// Back up the current xpui.spa (overwrites a stale backup, like SpotX does).
	std::fs::copy(&inst.xpui, &bak_spa).map_err(|e| format!("backup xpui.spa: {e}"))?;
	rep.log(Level::Ok, "Backed up Apps/xpui.spa -> Apps/xpui.bak");

	// Executable + chrome_elf backups for DLL-based builds.
	if use_dll {
		let exe = inst.exe.clone();
		if exe.is_file() {
			std::fs::copy(&exe, &exe_bak).map_err(|e| format!("backup Spotify.exe: {e}"))?;
		}
		if chrome_elf.is_file() {
			std::fs::copy(&chrome_elf, &chrome_bak)
				.map_err(|e| format!("backup chrome_elf.dll: {e}"))?;
		}
	}

	// Binary backup: only refresh when the current binary is unpatched.
	let binary_patches = patches
		.get("others")
		.and_then(|o| o.get("binary"))
		.cloned()
		.unwrap_or(Value::Null);
	let mut binary_bytes = std::fs::read(&binary_path).ok();
	let mut refresh_binary_bak = true;
	if let Some(bytes) = &binary_bytes {
		let text = bytes_to_latin1(bytes);
		let patched = binary_looks_patched(&text, &binary_patches, inst.version3);
		if patched {
			// Mirrors Test-BinaryBackupNeeded: never back up an already-patched binary.
			refresh_binary_bak = false;
			if binary_bak.is_file() {
				rep.log(
					Level::Info,
					&format!("Reusing existing clean backup {binary_name}.bak"),
				);
			} else {
				return Err(format!(
					"{binary_name} already contains patches but {binary_name}.bak is missing. Reinstall Spotify and try again."
				));
			}
		}
	}
	if refresh_binary_bak {
		if binary_bytes.is_some() {
			std::fs::copy(&binary_path, &binary_bak)
				.map_err(|e| format!("backup {binary_name}: {e}"))?;
			rep.log(
				Level::Ok,
				&format!("Backed up {binary_name} -> {binary_name}.bak"),
			);
		} else {
			rep.log(
				Level::Warn,
				&format!("{binary_name} not found; binary patches will be skipped"),
			);
		}
	}
	rep.stage(StageId::Backup, StageState::Done, "Backups ready");

	// ---- xpui.spa ----
	rep.stage(
		StageId::Spa,
		StageState::Active,
		"Patching xpui.spa (JS + CSS + helpers)",
	);
	let spa_result = patch_xpui(
		&mut spa,
		&patches,
		opts,
		inst.version3,
		&inst.version_raw,
		&resources,
		rep,
	);
	spa.write(&inst.xpui)
		.map_err(|e| format!("Could not write xpui.spa: {e}"))?;
	rep.stage(
		StageId::Spa,
		StageState::Done,
		&format!(
			"xpui.spa patched · {} rules applied, {} helpers injected",
			spa_result.tally.applied, spa_result.injected
		),
	);

	// ---- Binary ----
	let mut binary_rules = 0usize;
	let mut skipped_binary = opts.skip_binary;
	if opts.skip_binary {
		rep.log(
			Level::Warn,
			"Skip binary patches is enabled; Spotify.dll/exe left untouched",
		);
		rep.stage(
			StageId::Binary,
			StageState::Skipped,
			"Binary patches skipped by option",
		);
	} else if let Some(bytes) = binary_bytes.take() {
		rep.stage(
			StageId::Binary,
			StageState::Active,
			&format!("Patching {binary_name}"),
		);
		let (new_bytes, bin_tally, changed) =
			patch_binary_bytes(&bytes, &binary_patches, opts, inst.version3, rep);
		binary_rules = bin_tally.applied;
		if changed {
			write_file_atomic(&binary_path, &new_bytes)
				.map_err(|e| format!("Could not write {binary_name}: {e}"))?;
			rep.log(
				Level::Ok,
				&format!(
					"{binary_name} patched ({} binary rule(s) applied)",
					bin_tally.applied
				),
			);
		} else {
			rep.log(
				Level::Info,
				&format!("{binary_name}: no binary rules matched this version"),
			);
		}
		rep.stage(
			StageId::Binary,
			StageState::Done,
			&format!("{binary_name} · {} rules applied", bin_tally.applied),
		);
	} else {
		skipped_binary = true;
		rep.log(
			Level::Warn,
			&format!("{binary_name} not found; binary patches skipped"),
		);
		rep.stage(StageId::Binary, StageState::Skipped, "Binary file missing");
	}

	// Old-version login.spa fix (1.1.87.612 .. 1.2.5.1006)
	if inst.version3 >= (1, 1, 87) && inst.version3 <= (1, 2, 5) && inst.login.parent().is_some() {
		if let Some(login) = &resources.login_spa {
			if !opts.skip_binary {
				match std::fs::write(&inst.login, login) {
					Ok(_) => rep.log(
						Level::Ok,
						"Installed compatibility login.spa for this legacy version",
					),
					Err(e) => rep.log(Level::Warn, &format!("Could not write login.spa: {e}")),
				}
			}
		}
	}

	// ---- Finish ----
	rep.log(
        Level::Info,
        &format!(
            "Advanced native patches (reset_dll_sign, block_slots locator, crossfade_enabled) are SpotX-script-only and were not applied"
        ),
    );
	rep.stage(
		StageId::Finish,
		StageState::Done,
		"All done — start Spotify to see the changes",
	);

	Ok(PatchOutcome {
		version: inst.version_raw.clone(),
		dir: inst.dir.clone(),
		feed_source,
		applied: spa_result.tally.applied,
		missing: spa_result.tally.missing,
		spa_rules: spa_result.tally.applied,
		binary_rules,
		skipped_binary,
		scripts_injected: spa_result.injected,
	})
}

fn xs_patched(spa: &SpaArchive) -> bool {
	spa.get_text("xpui.js")
		.map(|t| t.to_ascii_lowercase().contains("patched by spotx"))
		.unwrap_or(false)
}

/// Download the latest Spotify installer (via the LoaderSpot table + worker CDN),
/// extract it with `/extract`, and replace the files in the target folder while
/// keeping `Users` and `prefs` intact — the same layout SpotX produces.
pub fn install_latest(
	client: &HttpClient,
	opts: &PatchOptions,
	rep: &mut dyn Reporter,
) -> Result<SpotifyInstall, String> {
	rep.stage(
		StageId::Detect,
		StageState::Active,
		"Resolving latest Spotify installer",
	);
	let (short, full) = api::fetch_latest(client)?;
	if full.is_empty() {
		return Err("latest.json did not contain a fullversion".to_string());
	}
	let version3 = spotify::version3_of(&full);
	let arch = api::installer_arch(api::system_arch(), version3, LAST_X86_FULL)?;
	let url = api::installer_url(&full, arch);
	rep.log(
		Level::Info,
		&format!(
			"Latest Spotify: {} ({full}, Windows {arch})",
			if short.is_empty() { &full } else { &short }
		),
	);
	rep.stage(
		StageId::Detect,
		StageState::Done,
		&format!("Latest Spotify is {full}"),
	);

	rep.stage(
		StageId::Feed,
		StageState::Active,
		"Downloading Spotify installer",
	);
	let work = std::env::temp_dir().join(format!("RustSpot_{}", std::process::id()));
	let _ = std::fs::remove_dir_all(&work);
	std::fs::create_dir_all(&work).map_err(|e| format!("create temp dir: {e}"))?;
	let setup = work.join("SpotifySetup.exe");
	rep.log(Level::Info, &format!("Downloading {url}"));
	let mut last_pct_logged = -1i64;
	let mut progress_err: Option<String> = None;
	let result = client.download_to(&url, &setup, |done, total| {
		rep.progress(done, total);
		if let Some(total) = total {
			if total > 0 {
				let pct = (done * 100 / total) as i64;
				if pct / 10 != last_pct_logged {
					last_pct_logged = pct / 10;
				}
			}
		}
	});
	let bytes = match result {
		Ok(n) => n,
		Err(e) => {
			progress_err = Some(e);
			0
		}
	};
	if let Some(e) = progress_err {
		return Err(format!("Installer download failed: {e}"));
	}
	rep.log(
		Level::Ok,
		&format!(
			"Downloaded SpotifySetup.exe ({:.1} MB)",
			bytes as f64 / 1_048_576.0
		),
	);
	rep.stage(StageId::Feed, StageState::Done, "Installer downloaded");

	rep.stage(StageId::Backup, StageState::Active, "Extracting installer");
	let client_dir = work.join("client");
	rep.log(
		Level::Info,
		"Running SpotifySetup.exe /extract (this can take a minute)",
	);
	let status = std::process::Command::new(&setup)
		.arg("/extract")
		.arg(&client_dir)
		.status()
		.map_err(|e| format!("could not start SpotifySetup.exe: {e}"))?;
	if !status.success() {
		return Err(format!("Spotify extraction failed with exit code {status}"));
	}
	if !client_dir.join("Spotify.exe").is_file() {
		return Err("Extracted client is missing Spotify.exe".to_string());
	}
	rep.stage(
		StageId::Backup,
		StageState::Done,
		"Installer extracted and verified",
	);

	rep.stage(StageId::Spa, StageState::Active, "Replacing Spotify files");
	if spotify::is_running() {
		spotify::kill_running();
		std::thread::sleep(std::time::Duration::from_millis(1200));
	}
	let dest = match opts.spotify_dir.trim() {
		"" => spotify::default_dir(),
		p => PathBuf::from(p),
	};
	std::fs::create_dir_all(&dest).map_err(|e| format!("create {}: {e}", dest.display()))?;
	// Clear old files except Users and prefs.
	if let Ok(rd) = std::fs::read_dir(&dest) {
		for entry in rd.flatten() {
			let name = entry.file_name();
			let name = name.to_string_lossy();
			if name.eq_ignore_ascii_case("Users") || name.eq_ignore_ascii_case("prefs") {
				continue;
			}
			let p = entry.path();
			if p.is_dir() {
				let _ = std::fs::remove_dir_all(&p);
			} else {
				let _ = std::fs::remove_file(&p);
			}
		}
	}
	// Move extracted files into place, preserving existing Users/prefs.
	copy_dir_merge(&client_dir, &dest)?;
	rep.log(
		Level::Ok,
		&format!("Spotify files installed to {}", dest.display()),
	);
	register_install(&dest);
	rep.log(Level::Info, "Registered Spotify in HKCU uninstall registry");
	let _ = std::fs::remove_dir_all(&work);
	rep.stage(StageId::Spa, StageState::Done, "Spotify installed");
	rep.progress(0, Some(0));

	rep.stage(
		StageId::Binary,
		StageState::Skipped,
		"No patches applied yet",
	);
	rep.stage(
		StageId::Finish,
		StageState::Done,
		"Installation finished — you can patch now",
	);

	spotify::detect(Some(&opts.spotify_dir)).ok_or_else(|| {
		format!(
			"Files were copied to {} but Spotify.exe could not be detected afterwards",
			dest.display()
		)
	})
}

fn copy_dir_merge(src: &Path, dst: &Path) -> Result<(), String> {
	std::fs::create_dir_all(dst).map_err(|e| format!("mkdir {}: {e}", dst.display()))?;
	let rd = std::fs::read_dir(src).map_err(|e| format!("read {}: {e}", src.display()))?;
	for entry in rd {
		let entry = entry.map_err(|e| format!("{e}"))?;
		let from = entry.path();
		let to = dst.join(entry.file_name());
		if from.is_dir() {
			copy_dir_merge(&from, &to)?;
		} else if from.is_file() {
			std::fs::copy(&from, &to).map_err(|e| format!("copy {}: {e}", from.display()))?;
		}
	}
	Ok(())
}

fn register_install(dir: &Path) {
	let exe = dir.join("Spotify.exe");
	let version = spotify::file_version(&exe).unwrap_or_default();
	let v3 = spotify::version3_of(&version);
	let uninstall = if v3 >= (1, 2, 84) {
		format!("\"{}\"", dir.join("uninstall.exe").display())
	} else {
		format!("\"{}\" /uninstall", exe.display())
	};
	let key = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\Spotify";
	let values = [
		("DisplayName", "Spotify".to_string()),
		("DisplayVersion", version),
		("DisplayIcon", format!("\"{}\",0", exe.display())),
		("Publisher", "Spotify AB".to_string()),
		("UninstallString", uninstall),
		("URLInfoAbout", "https://www.spotify.com".to_string()),
	];
	for (name, value) in values {
		let _ = std::process::Command::new("reg")
			.args(["add", key, "/v", name, "/t", "REG_SZ", "/d", &value, "/f"])
			.stdout(std::process::Stdio::null())
			.stderr(std::process::Stdio::null())
			.status();
	}
}

/// Start the installed Spotify in the background.
pub fn launch_spotify(opts: &PatchOptions) -> Result<(), String> {
	let inst = spotify::detect(Some(&opts.spotify_dir))
		.ok_or_else(|| "Spotify Desktop was not found".to_string())?;
	std::process::Command::new(&inst.exe)
		.current_dir(&inst.dir)
		.spawn()
		.map_err(|e| format!("could not launch Spotify: {e}"))?;
	Ok(())
}

/// Uninstall the installed Spotify Desktop, mirroring the HKCU uninstall entry
/// RustSpot registers during install. Kills running Spotify first, then invokes
/// the registered UninstallString.
pub fn uninstall_spotify(opts: &PatchOptions) -> Result<(), String> {
	let inst = spotify::detect(Some(&opts.spotify_dir))
		.ok_or_else(|| "Spotify Desktop was not found".to_string())?;

	// Close Spotify if it's running so the uninstaller can replace/remove files.
	if spotify::is_running() {
		spotify::kill_running();
	}

	let key = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\Spotify";
	let uninstall = match read_reg_string(key, "UninstallString") {
		Some(s) if !s.trim().is_empty() => s,
		_ => {
			// Fallback to the uninstaller next to Spotify.exe.
			let exe = inst.dir.join("uninstall.exe");
			if exe.is_file() {
				format!("\"{}\"", exe.display())
			} else {
				return Err(
					"no uninstall entry found for Spotify — uninstall manually via Settings > Apps"
						.to_string(),
				);
			}
		}
	};

	// Run the uninstall command via cmd so quoted paths and args parse correctly.
	let status = std::process::Command::new("cmd")
		.args(["/C", &uninstall])
		.current_dir(&inst.dir)
		.status()
		.map_err(|e| format!("could not run Spotify uninstaller: {e}"))?;

	if status.success() {
		Ok(())
	} else {
		Err(format!(
			"Spotify uninstaller exited with code {:?}",
			status.code()
		))
	}
}

/// Read a REG_SZ value from the registry via `reg query`.
fn read_reg_string(key: &str, value: &str) -> Option<String> {
	let out = std::process::Command::new("reg")
		.args(["query", key, "/v", value])
		.output()
		.ok()?;
	let text = String::from_utf8_lossy(&out.stdout).to_string();
	parse_reg_query(&text)
}

/// Parse `reg query` output: extract the value after `REG_SZ`.
fn parse_reg_query(text: &str) -> Option<String> {
	for line in text.lines() {
		if !line.contains("REG_SZ") {
			continue;
		}
		if let Some(rest) = line.split("REG_SZ").nth(1) {
			let s = rest.trim().trim_matches('"');
			if !s.is_empty() {
				return Some(s.to_string());
			}
		}
	}
	None
}

/// Headless validation helper: try compiling every regex in patches.json.
pub fn regex_selftest(patches: &Value) -> (usize, usize, Vec<String>) {
	fn walk(v: &Value, path: &str, ok: &mut usize, bad: &mut usize, errors: &mut Vec<String>) {
		match v {
			Value::Object(map) => {
				if let Some(m) = map.get("match") {
					let patterns = as_strings(Some(m));
					for (i, p) in patterns.iter().enumerate() {
						if p.is_empty() {
							continue;
						}
						match fancy_regex::Regex::new(&format!("(?i:{p})"))
							.or_else(|_| fancy_regex::Regex::new(p))
						{
							Ok(_) => *ok += 1,
							Err(e) => {
								*bad += 1;
								errors.push(format!("{path}[{i}]: {e}"));
							}
						}
					}
				}
				for (k, child) in map {
					if k == "theme" {
						continue;
					}
					walk(child, &format!("{path}.{k}"), ok, bad, errors);
				}
			}
			_ => {}
		}
	}
	let mut ok = 0;
	let mut bad = 0;
	let mut errors = Vec::new();
	walk(patches, "patches", &mut ok, &mut bad, &mut errors);
	(ok, bad, errors)
}

/// Encode helper for UI preview: the lyric colors of a theme.
pub fn lyrics_preview(theme: &LyricsColors) -> [String; 6] {
	[
		theme.pasttext.clone(),
		theme.current.clone(),
		theme.next.clone(),
		theme.hover.clone(),
		theme.background.clone(),
		theme.maxmatch.clone(),
	]
}

// Keep unused import warnings away for json! when compiled in some feature combos.
#[allow(dead_code)]
fn _unused(_: &Map<String, Value>) {}

#[cfg(test)]
mod tests {
	use super::*;
	use serde_json::json;

	fn obj() -> Map<String, Value> {
		Map::new()
	}

	fn patch(fr: &str, to: &str, disable: bool) -> Value {
		let mut ver = Map::new();
		ver.insert("fr".into(), json!(fr));
		ver.insert("to".into(), json!(to));
		let mut p = Map::new();
		p.insert("version".into(), Value::Object(ver));
		p.insert("disable".into(), json!(disable));
		Value::Object(p)
	}

	fn patch_no_fr(to: &str, disable: bool) -> Value {
		let mut ver = Map::new();
		ver.insert("to".into(), json!(to));
		let mut p = Map::new();
		p.insert("version".into(), Value::Object(ver));
		p.insert("disable".into(), json!(disable));
		Value::Object(p)
	}

	fn patch_no_to(fr: &str, disable: bool) -> Value {
		let mut ver = Map::new();
		ver.insert("fr".into(), json!(fr));
		let mut p = Map::new();
		p.insert("version".into(), Value::Object(ver));
		p.insert("disable".into(), json!(disable));
		Value::Object(p)
	}

	// dotnet_format ({0}/{1} placeholders, {{ }} escapes)
	#[test]
	fn dotnet_format_replaces_placeholders() {
		assert_eq!(dotnet_format("a {0} b {1}", &["x", "y"]), "a x b y");
		assert_eq!(dotnet_format("{0}{0}", &["z"]), "zz");
		assert_eq!(dotnet_format("{1}{0}", &["a", "b"]), "ba");
		assert_eq!(
			dotnet_format("{0} missing {9}", &["only"]),
			"only missing {9}"
		);
		assert_eq!(dotnet_format("escaped {{ {0} }}", &["v"]), "escaped { v }");
	}

	// expand_replacement ($& whole match, $1 group, $$ literal, $_ whole match)
	#[test]
	fn expand_replacement_dollar_substitutions() {
		let re = fancy_regex::Regex::new(r"(?i)(hello) (world)").unwrap();
		let text = "hello world";
		let caps = re.captures(text).unwrap().unwrap();
		assert_eq!(expand_replacement("$&", &caps), "hello world");
		assert_eq!(expand_replacement("$1", &caps), "hello");
		assert_eq!(expand_replacement("$2", &caps), "world");
		assert_eq!(expand_replacement("$$", &caps), "$");
		assert_eq!(expand_replacement("$_\r\n", &caps), "hello world\r\n");
		assert_eq!(expand_replacement("$+", &caps), "world");
		assert_eq!(expand_replacement("${1} ${2}", &caps), "hello world");
	}

	#[test]
	fn expand_replacement_greedy_digit_groups() {
		let re = fancy_regex::Regex::new(r"(?i)(a)(b)(c)").unwrap();
		let text = "abc";
		let caps = re.captures(text).unwrap().unwrap();
		// "$12" means group 12 if present else group 1 then "2" -> greedy longest valid group
		assert_eq!(expand_replacement("$12", &caps), "a2");
	}

	// patch_active: disabled -> false
	#[test]
	fn patch_active_disabled_is_false() {
		let p = patch("1.0.0", "2.0.0", true);
		assert!(!patch_active(&p, (1, 0, 0)));
	}

	// missing fr -> false (per Test-PatchVersionMatch)
	#[test]
	fn patch_active_missing_fr_is_false() {
		let p = patch_no_fr("2.0.0", false);
		assert!(!patch_active(&p, (1, 0, 0)));
	}

	// missing to -> true (open-ended) when fr matches
	#[test]
	fn patch_active_missing_to_is_true() {
		let p = patch_no_to("1.0.0", false);
		assert!(patch_active(&p, (9, 9, 9)));
		assert!(patch_active(&p, (1, 0, 0)));
	}

	// in-range true, out-of-range false
	#[test]
	fn patch_active_range() {
		let p = patch("1.0.0", "1.2.3", false);
		assert!(patch_active(&p, (1, 0, 0)));
		assert!(patch_active(&p, (1, 2, 3)));
		assert!(!patch_active(&p, (0, 9, 9)));
		assert!(!patch_active(&p, (1, 2, 4)));
	}

	// as_strings
	#[test]
	fn as_strings_handles_string_and_array() {
		assert_eq!(
			as_strings(Some(&json!("single"))),
			vec!["single".to_string()]
		);
		assert_eq!(
			as_strings(Some(&json!(["a", "b"]))),
			vec!["a".to_string(), "b".to_string()]
		);
		assert_eq!(as_strings(None), Vec::<String>::new());
		assert_eq!(as_strings(Some(&json!(42))), Vec::<String>::new());
	}

	// bytes_to_latin1 / latin1_to_bytes roundtrip
	#[test]
	fn latin1_roundtrip() {
		let bytes: Vec<u8> = vec![0, 1, 255, 42, 200];
		let s = bytes_to_latin1(&bytes);
		assert_eq!(latin1_to_bytes(&s), bytes);
	}

	// binary_looks_patched with empty patches -> false
	#[test]
	fn binary_looks_patched_empty_is_false() {
		let text = bytes_to_latin1(&[1, 2, 3]);
		assert!(!binary_looks_patched(&text, &json!({}), (1, 0, 0)));
	}

	// regex_selftest on a minimal valid patch set reports 0 failures
	#[test]
	fn regex_selftest_minimal_passes() {
		// walk() recurses into object children (not arrays), counting anything
		// with a "match" key as a patch.
		let patches = json!({
			"free": {
				"p1": {
					"match": ["foo"],
					"replace": ["bar"],
					"version": { "fr": "1.0.0", "to": "9.9.9" }
				}
			},
			"others": {}
		});
		let (ok, bad, _errors) = regex_selftest(&patches);
		assert_eq!(bad, 0);
		assert!(ok >= 1);
	}

	// build_binary_set removes block_update when opts.block_update is false
	#[test]
	fn build_binary_set_removes_block_update_when_off() {
		let binary = json!({ "block_update": { "match": ["x"], "replace": ["y"], "version": { "fr": "1.0.0", "to": "9.9.9" } } });
		let opts = PatchOptions {
			block_update: false,
			..Default::default()
		};
		let set = build_binary_set(&binary, &opts, (1, 0, 0));
		assert!(!set.as_object().unwrap().contains_key("block_update"));
	}

	// parse_reg_query extracts the value after REG_SZ, stripping quotes
	#[test]
	fn parse_reg_query_extracts_value() {
		let out = r#"    UninstallString    REG_SZ    "C:\Program Files\Spotify\uninstall.exe""#;
		assert_eq!(
			parse_reg_query(out),
			Some(r"C:\Program Files\Spotify\uninstall.exe".to_string())
		);
	}

	// parse_reg_query returns None when REG_SZ is absent
	#[test]
	fn parse_reg_query_missing_is_none() {
		assert_eq!(parse_reg_query("   (value not set)  "), None);
		assert_eq!(parse_reg_query(""), None);
	}
}
