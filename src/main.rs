//! RustSpot — SpotX reimagined as a native Rust + GPUI desktop app.
//!
//! Run with no arguments to open the GUI, or use one of the headless helpers:
//!   rustspot --selftest     detect Spotify, check the feeds and validate every regex
//!   rustspot --patch-now    run the full patch pipeline in the terminal (no GUI)

#![windows_subsystem = "windows"]

mod api;
mod app;
mod options;
mod patcher;
mod spotify;
mod theme;
mod worker;

use gpui::{
	App, AppContext, Bounds, TaskExt, TitlebarOptions, WindowBounds, WindowOptions, px, size,
};
use gpui_platform::application;
use windows_sys::Win32::System::Console::AllocConsole;

/// Allocate a console window so headless CLI helpers (--selftest, --patch-now, --help)
/// can print output even though the binary is built as a GUI application.
fn ensure_console() {
	let _ = unsafe { AllocConsole() };
}

fn print_selftest() -> i32 {
	println!("RustSpot self-test");
	println!("==================");
	let cfg = options::load_config();
	println!(
		"config: {} | palette: {} | lyrics: {}",
		options::config_path().display(),
		cfg.palette,
		cfg.options.lyrics_stat
	);

	// Themes
	let themes = theme::bundled_lyrics_themes();
	let missing: Vec<&str> = theme::LYRICS_ORDER
		.iter()
		.filter(|id| !themes.contains_key(**id))
		.copied()
		.collect();
	println!(
		"lyrics themes: {} bundled, order list {} ids, missing: {:?}",
		themes.len(),
		theme::LYRICS_ORDER.len(),
		missing
	);
	let odd: Vec<(&String, &str)> = themes
		.iter()
		.flat_map(|(name, c)| {
			[
				&c.pasttext,
				&c.current,
				&c.next,
				&c.hover,
				&c.background,
				&c.maxmatch,
			]
			.into_iter()
			.filter(|v| v.trim_start_matches('#').len() != 6)
			.map(move |v| (name, v.as_str()))
		})
		.collect();
	println!("non #RRGGBB lyric values (8-digit = with alpha, supported): {odd:?}");

	// Regex validation (bundled + live)
	let client = api::HttpClient::new();
	let mut patches_sources: Vec<(&str, serde_json::Value)> =
		vec![("bundled", api::bundled_patches())];
	match api::fetch_repo_text(&client, cfg.options.mirror, api::RESOURCE_PATCHES)
		.and_then(|t| serde_json::from_str::<serde_json::Value>(&t).map_err(|e| e.to_string()))
	{
		Ok(v) => {
			println!(
				"live patches.json: OK ({} top-level keys)",
				v.as_object().map(|o| o.len()).unwrap_or(0)
			);
			patches_sources.push(("live", v));
		}
		Err(e) => println!("live patches.json: FAILED ({e})"),
	}
	for (name, v) in &patches_sources {
		let (ok, bad, errors) = patcher::regex_selftest(v);
		println!("regex [{name}]: {ok} compiled, {bad} failed");
		for e in errors.iter().take(15) {
			println!("   ! {e}");
		}
	}

	// Spotify detection
	match spotify::detect(Some(&cfg.options.spotify_dir)) {
		Some(inst) => println!(
			"spotify: {} at {} (version3 {:?}, xpui.spa: {}, binary: {})",
			inst.version_raw,
			inst.dir.display(),
			inst.version3,
			inst.xpui.is_file(),
			if inst.version3 >= (1, 2, 70) {
				"Spotify.dll"
			} else {
				"Spotify.exe"
			}
		),
		None => println!(
			"spotify: not found (looked in {})",
			if cfg.options.spotify_dir.trim().is_empty() {
				spotify::default_dir().display().to_string()
			} else {
				cfg.options.spotify_dir.clone()
			}
		),
	}
	println!(
		"system arch: {} -> installer arch for latest x64: {:.2?}",
		api::system_arch(),
		api::system_arch()
	);

	// Latest version
	match api::fetch_latest(&client) {
		Ok((short, full)) => {
			println!("latest.json: version={short} fullversion={full}");
			let v3 = spotify::version3_of(&full);
			match api::installer_arch(api::system_arch(), v3, patcher::LAST_X86_FULL) {
				Ok(arch) => println!("installer: {}", api::installer_url(&full, arch)),
				Err(e) => println!("installer: {e}"),
			}
		}
		Err(e) => println!("latest.json: FAILED ({e})"),
	}

	// Endpoint map count
	let eps = api::endpoints(cfg.options.mirror, &cfg.options.goofy_url);
	println!(
		"endpoints: {} ({} probeable)",
		eps.len(),
		eps.iter().filter(|e| !e.probe.is_empty()).count()
	);
	println!("self-test finished");
	0
}

struct TermReporter;

impl patcher::Reporter for TermReporter {
	fn log(&mut self, level: patcher::Level, text: &str) {
		println!("[{level:?}] {text}");
	}
	fn stage(&mut self, stage: patcher::StageId, state: patcher::StageState, detail: &str) {
		println!("== {} · {state:?}: {detail}", stage.label());
	}
	fn progress(&mut self, done: u64, total: Option<u64>) {
		if let Some(total) = total {
			if total > 0 && (done == total || done % (8 * 1024 * 1024) < 64 * 1024) {
				println!("   download {:>5.1}%", 100.0 * done as f64 / total as f64);
			}
		}
	}
}

fn run_cli_patch() -> i32 {
	let cfg = options::load_config();
	let client = api::HttpClient::new();
	let mut rep = TermReporter;
	match patcher::patch_installed(&client, &cfg.options, &mut rep) {
		Ok(out) => {
			println!(
				"DONE: Spotify {} patched — {} rules applied, {} skipped ({} feed), {} helper(s) injected, {} binary rule(s)",
				out.version,
				out.applied,
				out.missing,
				out.feed_source,
				out.scripts_injected,
				out.binary_rules
			);
			0
		}
		Err(e) => {
			eprintln!("FAILED: {e}");
			1
		}
	}
}

fn main() {
	let args: Vec<String> = std::env::args().skip(1).collect();

	// Allocate a console so headless CLI helpers can print output even though
	// the binary is built as a GUI application (no terminal on plain launch).
	let is_cli = args.iter().any(|a| a == "--selftest" || a == "--patch-now" || a == "--help" || a == "-h");
	if is_cli {
		ensure_console();
	}

	if args.iter().any(|a| a == "--selftest") {
		std::process::exit(print_selftest());
	}
	if args.iter().any(|a| a == "--patch-now") {
		std::process::exit(run_cli_patch());
	}
	if args.iter().any(|a| a == "--help" || a == "-h") {
		println!(
			"RustSpot — SpotX for Rust + GPUI\n\n  rustspot              open the app\n  rustspot --selftest   headless diagnostics\n  rustspot --patch-now  patch Spotify from the terminal\n\nConfig: {}",
			options::config_path().display()
		);
		return;
	}

	application().run(|cx: &mut App| {
		let bounds = Bounds::centered(None, size(px(1280.0), px(820.0)), cx);
		cx.open_window(
			WindowOptions {
				window_bounds: Some(WindowBounds::Windowed(bounds)),
				titlebar: Some(TitlebarOptions {
					title: Some("RustSpot".into()),
					..Default::default()
				}),
				..Default::default()
			},
			|_, cx| cx.new(app::AppView::new),
		)
		.detach_and_log_err(cx);
		cx.activate(true);
	});
}
