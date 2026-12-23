//! RustSpot main view: state, workers bridge and all GPUI rendering.

use crate::api::{self, ApiCategory, Endpoint};
use crate::options::{self, AppConfig, PatchOptions};
use crate::patcher::{Level, StageId, StageState};
use crate::spotify::SpotifyInstall;
use crate::theme::{self, LyricsColors, PALETTES, Palette};
use crate::worker::{self, WorkerEvent};
use flume::Sender;
use gpui::{
	AnyElement, Context, Div, FontWeight, IntoElement, Rgba, SharedString, Stateful, Task, Window,
	div, linear_color_stop, linear_gradient, prelude::*, px, rgb, rgba,
};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tab {
	Patch,
	Cards,
	Lyrics,
	Apis,
	Log,
}

impl Tab {
	fn label(&self) -> &'static str {
		match self {
			Tab::Patch => "Patch",
			Tab::Cards => "Colour Cards",
			Tab::Lyrics => "Lyrics",
			Tab::Apis => "Endpoints",
			Tab::Log => "Activity Log",
		}
	}
	fn title(&self) -> &'static str {
		match self {
			Tab::Patch => "Patch Spotify",
			Tab::Cards => "Colour Cards",
			Tab::Lyrics => "Lyrics Colour Cards",
			Tab::Apis => "Endpoint Map",
			Tab::Log => "Activity Log",
		}
	}
	fn subtitle(&self) -> &'static str {
		match self {
			Tab::Patch => {
				"Detect, patch and launch your Spotify Desktop install — the SpotX way, in Rust."
			}
			Tab::Cards => {
				"Six original palettes. Pick one and every card in the app recolours instantly."
			}
			Tab::Lyrics => {
				"27 static colour cards for Spotify's lyrics view, injected as helper CSS."
			}
			Tab::Apis => {
				"The same 14 endpoints SpotX talks to: 10 author / third-party, 3 Spotify, 1 opt-in."
			}
			Tab::Log => "Everything the patch engine did, step by step.",
		}
	}
	fn glyph(&self) -> &'static str {
		match self {
			Tab::Patch => "◆",
			Tab::Cards => "■",
			Tab::Lyrics => "♪",
			Tab::Apis => "⇄",
			Tab::Log => "▤",
		}
	}
}

const TABS: [Tab; 5] = [Tab::Patch, Tab::Cards, Tab::Lyrics, Tab::Apis, Tab::Log];

#[derive(Clone, Copy, PartialEq, Eq)]
enum OptKind {
	Premium,
	BlockUpdate,
	Podcasts,
	AdSections,
	CanvasHome,
	DevTools,
	HideCollab,
	SendVersionOff,
	Mirror,
	SkipBinary,
}

impl OptKind {
	const ALL: [OptKind; 10] = [
		OptKind::Premium,
		OptKind::BlockUpdate,
		OptKind::Podcasts,
		OptKind::AdSections,
		OptKind::CanvasHome,
		OptKind::DevTools,
		OptKind::HideCollab,
		OptKind::SendVersionOff,
		OptKind::Mirror,
		OptKind::SkipBinary,
	];

	fn index(&self) -> usize {
		OptKind::ALL.iter().position(|k| k == self).unwrap_or(0)
	}
	fn title(&self) -> &'static str {
		match self {
			OptKind::Premium => "Premium account",
			OptKind::BlockUpdate => "Block Spotify updates",
			OptKind::Podcasts => "Hide podcasts & episodes",
			OptKind::AdSections => "Hide ad sections on Home",
			OptKind::CanvasHome => "Hide Canvas on Home",
			OptKind::DevTools => "Developer tools toggle",
			OptKind::HideCollab => "Hide collaborators icon",
			OptKind::SendVersionOff => "Don't send version check",
			OptKind::Mirror => "Use GitHub Pages mirror",
			OptKind::SkipBinary => "Skip binary patches",
		}
	}
	fn desc(&self) -> &'static str {
		match self {
			OptKind::Premium => {
				"Account is genuinely Premium: skip ad / upgrade spoofs and keep premium experiments enabled."
			}
			OptKind::BlockUpdate => {
				"Rewrite the desktop-update endpoint in Spotify.dll so the client stops auto-updating."
			}
			OptKind::Podcasts => {
				"Filter podcast shelves out of Home (sectionBlock.js) and disable HomePin."
			}
			OptKind::AdSections => "Remove sponsored and ad-like sections from the Home feed.",
			OptKind::CanvasHome => "Remove Canvas cards from the Home feed.",
			OptKind::DevTools => "Unlock the developer-mode switch in Spotify's desktop settings.",
			OptKind::HideCollab => {
				"Hide the invite-collaborators icon (non-Premium accounts only)."
			}
			OptKind::SendVersionOff => {
				"Skip checkVersion.js: no update check and no telemetry report to the ingest worker."
			}
			OptKind::Mirror => {
				"Fetch patches.json and helpers from spotx-official.github.io instead of raw.githubusercontent.com."
			}
			OptKind::SkipBinary => {
				"Only patch xpui.spa; leave Spotify.dll / Spotify.exe untouched."
			}
		}
	}
	fn get(&self, o: &PatchOptions) -> bool {
		match self {
			OptKind::Premium => o.premium,
			OptKind::BlockUpdate => o.block_update,
			OptKind::Podcasts => o.podcasts_off,
			OptKind::AdSections => o.adsections_off,
			OptKind::CanvasHome => o.canvashome_off,
			OptKind::DevTools => o.devtools,
			OptKind::HideCollab => o.hide_collab,
			OptKind::SendVersionOff => o.send_version_off,
			OptKind::Mirror => o.mirror,
			OptKind::SkipBinary => o.skip_binary,
		}
	}
	fn set(&self, o: &mut PatchOptions, v: bool) {
		match self {
			OptKind::Premium => o.premium = v,
			OptKind::BlockUpdate => o.block_update = v,
			OptKind::Podcasts => o.podcasts_off = v,
			OptKind::AdSections => o.adsections_off = v,
			OptKind::CanvasHome => o.canvashome_off = v,
			OptKind::DevTools => o.devtools = v,
			OptKind::HideCollab => o.hide_collab = v,
			OptKind::SendVersionOff => o.send_version_off = v,
			OptKind::Mirror => o.mirror = v,
			OptKind::SkipBinary => o.skip_binary = v,
		}
	}
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BtnKind {
	Primary,
	Secondary,
	Ghost,
}

#[derive(Clone)]
struct StageInfo {
	state: StageState,
	detail: String,
}

pub struct AppView {
	cfg: AppConfig,
	tx: Sender<WorkerEvent>,
	tab: Tab,
	install: Option<SpotifyInstall>,
	scanning: bool,
	busy: bool,
	logs: Vec<(Level, String)>,
	stages: Vec<StageInfo>,
	progress: Option<(u64, Option<u64>)>,
	latest: Option<Result<(String, String), String>>,
	latest_loading: bool,
	probes: HashMap<String, Result<String, String>>,
	probing: HashSet<String>,
	show_miss: bool,
	banner: Option<(bool, String)>,
	apis: Vec<Endpoint>,
	_sub: Task<()>,
}

// ---------------------------------------------------------------------------
// Small helpers
// ---------------------------------------------------------------------------

fn tint(color: u32, a: u8) -> Rgba {
	rgba((color << 8) | a as u32)
}

fn css_color(s: &str) -> Rgba {
	let h = s.trim().trim_start_matches('#');
	if h.len() == 8 {
		rgba(u32::from_str_radix(h, 16).unwrap_or(0x80_80_80_80))
	} else {
		rgb(u32::from_str_radix(h, 16).unwrap_or(0x80_80_80) & 0x00FF_FFFF)
	}
}

fn badge(text: impl Into<SharedString>, fg: Rgba, bg: Rgba) -> Div {
	div()
		.px_2()
		.py_1()
		.rounded_full()
		.bg(bg)
		.text_color(fg)
		.text_xs()
		.font_weight(FontWeight::SEMIBOLD)
		.child(text.into())
}

fn short_err(e: &str) -> String {
	if e.chars().count() > 46 {
		let s: String = e.chars().take(46).collect();
		format!("{s}…")
	} else {
		e.to_string()
	}
}

fn toggle_switch(on: bool, p: Palette) -> Div {
	div()
		.flex()
		.flex_shrink_0()
		.w(px(42.))
		.h(px(24.))
		.rounded_full()
		.flex()
		.items_center()
		.when(on, |el| el.justify_end().bg(p.accent()))
		.when(!on, |el| el.justify_start().bg(p.surface_hi()))
		.child(
			div()
				.size(px(18.))
				.rounded_full()
				.when(on, |el| el.bg(p.on_accent()))
				.when(!on, |el| el.bg(p.muted())),
		)
}

// ---------------------------------------------------------------------------
// State / actions
// ---------------------------------------------------------------------------

impl AppView {
	pub fn new(cx: &mut Context<Self>) -> Self {
		let cfg = options::load_config();
		let (tx, rx) = worker::channel();
		let apis = api::endpoints(cfg.options.mirror, &cfg.options.goofy_url);
		let stages = StageId::all()
			.iter()
			.map(|_| StageInfo {
				state: StageState::Pending,
				detail: String::new(),
			})
			.collect();
		let sub = cx.spawn(async move |this, cx| {
			while let Ok(ev) = rx.recv_async().await {
				let alive = this
					.update(cx, |this, cx| {
						this.on_event(ev);
						cx.notify();
					})
					.is_ok();
				if !alive {
					break;
				}
			}
		});
		worker::spawn_detect(tx.clone(), cfg.options.spotify_dir.clone());
		worker::spawn_latest(tx.clone());
		let mut this = Self {
			cfg,
			tx,
			tab: Tab::Patch,
			install: None,
			scanning: true,
			busy: false,
			logs: Vec::new(),
			stages,
			progress: None,
			latest: None,
			latest_loading: true,
			probes: HashMap::new(),
			probing: HashSet::new(),
			show_miss: false,
			banner: None,
			apis,
			_sub: sub,
		};
		this.logs.push((
			Level::Info,
			"RustSpot ready — patch feed from the SpotX repo, interface drawn with GPUI."
				.to_string(),
		));
		this
	}

	fn palette(&self) -> Palette {
		theme::palette_by_id(&self.cfg.palette)
	}

	fn rebuild_apis(&mut self) {
		self.apis = api::endpoints(self.cfg.options.mirror, &self.cfg.options.goofy_url);
	}

	fn on_event(&mut self, ev: WorkerEvent) {
		match ev {
			WorkerEvent::Log(level, text) => {
				self.logs.push((level, text));
				if self.logs.len() > 3000 {
					let drop = self.logs.len() - 2500;
					self.logs.drain(..drop);
				}
			}
			WorkerEvent::Stage(id, state, detail) => {
				if let Some(slot) = self.stages.get_mut(id.index()) {
					slot.state = state;
					slot.detail = detail;
				}
				if state == StageState::Active {
					self.progress = None;
				}
			}
			WorkerEvent::Progress { done, total } => {
				self.progress = Some((done, total));
			}
			WorkerEvent::Detected(inst) => {
				self.scanning = false;
				self.install = inst;
			}
			WorkerEvent::JobDone(msg) => {
				self.busy = false;
				self.banner = Some((true, msg));
			}
			WorkerEvent::JobFailed(msg) => {
				self.busy = false;
				self.banner = Some((false, msg));
			}
			WorkerEvent::Latest(res) => {
				self.latest_loading = false;
				match &res {
					Ok((short, full)) => {
						let shown = if short.is_empty() {
							full.as_str()
						} else {
							short.as_str()
						};
						self.logs.push((
							Level::Info,
							format!("Latest Spotify per LoaderSpot table: {shown} ({full})"),
						));
					}
					Err(e) => self
						.logs
						.push((Level::Warn, format!("Latest-version check failed: {e}"))),
				}
				self.latest = Some(res);
			}
			WorkerEvent::Probe { id, result } => {
				self.probing.remove(&id);
				self.probes.insert(id, result);
			}
			WorkerEvent::Busy(b) => {
				self.busy = b;
				if b {
					self.banner = None;
				}
			}
		}
	}

	fn reset_stages(&mut self) {
		for s in &mut self.stages {
			s.state = StageState::Pending;
			s.detail.clear();
		}
		self.progress = None;
	}

	fn select_tab(&mut self, tab: Tab, cx: &mut Context<Self>) {
		self.tab = tab;
		cx.notify();
	}

	fn set_palette(&mut self, id: &str, cx: &mut Context<Self>) {
		self.cfg.palette = id.to_string();
		options::save_config(&self.cfg);
		cx.notify();
	}

	fn set_lyrics(&mut self, id: &str, cx: &mut Context<Self>) {
		self.cfg.lyrics_card = id.to_string();
		self.cfg.options.lyrics_stat = id.to_string();
		options::save_config(&self.cfg);
		cx.notify();
	}

	fn toggle(&mut self, kind: OptKind, cx: &mut Context<Self>) {
		let cur = kind.get(&self.cfg.options);
		kind.set(&mut self.cfg.options, !cur);
		options::save_config(&self.cfg);
		if kind == OptKind::Mirror {
			self.rebuild_apis();
		}
		cx.notify();
	}

	fn rescan(&mut self, cx: &mut Context<Self>) {
		self.scanning = true;
		worker::spawn_detect(self.tx.clone(), self.cfg.options.spotify_dir.clone());
		cx.notify();
	}

	fn start_patch(&mut self, cx: &mut Context<Self>) {
		if self.busy {
			return;
		}
		if self.install.is_none() {
			self.banner = Some((
				false,
				"Spotify was not found. Install it first, then patch.".into(),
			));
			cx.notify();
			return;
		}
		self.busy = true;
		self.banner = None;
		self.reset_stages();
		self.logs.push((
			Level::Step,
			format!(
				"── Patch job started · feed: {} · lyrics: {} ──",
				if self.cfg.options.mirror {
					"GitHub Pages mirror"
				} else {
					"raw GitHub"
				},
				self.cfg.options.lyrics_stat
			),
		));
		worker::spawn_patch(self.tx.clone(), self.cfg.options.clone());
		cx.notify();
	}

	fn start_install(&mut self, cx: &mut Context<Self>) {
		if self.busy {
			return;
		}
		self.busy = true;
		self.banner = None;
		self.reset_stages();
		self.logs.push((
            Level::Step,
            "── Install job started: download latest installer, extract, replace files (Users + prefs kept) ──"
                .to_string(),
        ));
		worker::spawn_install(self.tx.clone(), self.cfg.options.clone());
		cx.notify();
	}

	fn launch(&mut self, cx: &mut Context<Self>) {
		if self.busy {
			return;
		}
		worker::spawn_launch(self.tx.clone(), self.cfg.options.clone());
		cx.notify();
	}

	fn uninstall(&mut self, cx: &mut Context<Self>) {
		if self.busy {
			return;
		}
		if self.install.is_none() {
			self.banner = Some((
				false,
				"Spotify was not found. Install it first, then uninstall.".into(),
			));
			cx.notify();
			return;
		}
		self.busy = true;
		self.banner = None;
		worker::spawn_uninstall(self.tx.clone(), self.cfg.options.clone());
		cx.notify();
	}

	fn probe(&mut self, id: &'static str, url: String, cx: &mut Context<Self>) {
		if self.probing.contains(id) {
			return;
		}
		self.probing.insert(id.to_string());
		worker::spawn_probe(self.tx.clone(), id.to_string(), url);
		cx.notify();
	}

	fn probe_all(&mut self, cx: &mut Context<Self>) {
		let jobs: Vec<(String, String)> = self
			.apis
			.iter()
			.filter(|e| !self.probing.contains(e.id))
			.map(|e| (e.id.to_string(), e.probe.clone()))
			.collect();
		for (id, url) in jobs {
			self.probing.insert(id.clone());
			worker::spawn_probe(self.tx.clone(), id, url);
		}
		cx.notify();
	}

	fn check_latest(&mut self, cx: &mut Context<Self>) {
		if self.latest_loading {
			return;
		}
		self.latest_loading = true;
		worker::spawn_latest(self.tx.clone());
		cx.notify();
	}

	// -----------------------------------------------------------------------
	// Shared widgets
	// -----------------------------------------------------------------------

	fn button<F>(
		&self,
		id: &'static str,
		label: String,
		kind: BtnKind,
		enabled: bool,
		cx: &mut Context<Self>,
		on_click: F,
	) -> AnyElement
	where
		F: Fn(&mut Self, &mut Context<Self>) + 'static,
	{
		let p = self.palette();
		let base = div()
			.id(id)
			.flex()
			.items_center()
			.justify_center()
			.gap_2()
			.px_4()
			.py_2()
			.rounded_lg()
			.flex_shrink_0()
			.text_sm()
			.font_weight(FontWeight::SEMIBOLD)
			.child(label);
		let styled = match kind {
			BtnKind::Primary => base
				.bg(linear_gradient(
					100.,
					linear_color_stop(p.accent(), 0.),
					linear_color_stop(p.accent2(), 1.),
				))
				.text_color(p.on_accent()),
			BtnKind::Secondary => base
				.bg(p.surface_hi())
				.text_color(p.text())
				.border_1()
				.border_color(p.line()),
			BtnKind::Ghost => base.text_color(p.muted()).bg(rgba(0x0000_0000)),
		};
		styled
			.when(enabled, |el| {
				let handler = on_click;
				el.cursor_pointer()
					.hover(move |s| s.opacity(0.85))
					.on_click(cx.listener(move |this, _, _, cx| handler(this, cx)))
			})
			.when(!enabled, |el| el.opacity(0.45))
			.into_any_element()
	}

	fn section_header(&self, title: &str, sub: &str) -> Div {
		let p = self.palette();
		div()
			.flex()
			.flex_col()
			.gap_1()
			.child(
				div()
					.text_base()
					.font_weight(FontWeight::BOLD)
					.child(title.to_string()),
			)
			.child(div().text_xs().text_color(p.muted()).child(sub.to_string()))
	}

	// -----------------------------------------------------------------------
	// Sidebar / top bar / status bar
	// -----------------------------------------------------------------------

	fn render_sidebar(&self, cx: &mut Context<Self>) -> Div {
		let p = self.palette();
		let mut root = div()
			.flex()
			.flex_col()
			.h_full()
			.w(px(252.))
			.flex_shrink_0()
			.bg(p.bg_alt())
			.border_r_1()
			.border_color(p.line())
			.px_4()
			.py_5()
			.gap_4();

		// Brand
		root = root.child(
			div()
				.flex()
				.items_center()
				.gap_3()
				.child(
					div()
						.size(px(42.))
						.rounded_xl()
						.flex()
						.items_center()
						.justify_center()
						.bg(linear_gradient(
							135.,
							linear_color_stop(p.accent(), 0.),
							linear_color_stop(p.accent2(), 1.),
						))
						.child(
							div()
								.text_base()
								.font_weight(FontWeight::BOLD)
								.text_color(p.on_accent())
								.child("RS"),
						),
				)
				.child(
					div()
						.flex()
						.flex_col()
						.child(
							div()
								.text_lg()
								.font_weight(FontWeight::BOLD)
								.child("RustSpot"),
						)
						.child(
							div()
								.text_xs()
								.text_color(p.muted())
								.child("SpotX, rebuilt in Rust + GPUI"),
						),
				),
		);

		// Navigation
		let mut nav = div().flex().flex_col().gap_1().w_full();
		for (i, tab) in TABS.iter().enumerate() {
			let t = *tab;
			let active = self.tab == t;
			let label = t.label();
			let glyph = t.glyph();
			let badge_count = match t {
				Tab::Apis => Some(self.apis.len().to_string()),
				Tab::Log => Some(
					self.logs
						.iter()
						.filter(|(l, _)| *l != Level::Miss)
						.count()
						.to_string(),
				),
				_ => None,
			};
			let item: Stateful<Div> = div()
				.id(format!("nav-{i}"))
				.flex()
				.items_center()
				.gap_3()
				.px_3()
				.py_2()
				.rounded_lg()
				.cursor_pointer()
				.when(active, |el| {
					el.bg(tint(p.accent, 0x26)).text_color(p.accent())
				})
				.when(!active, |el| el.text_color(p.muted()))
				.hover(move |s| s.bg(tint(p.surface_hi, 0x99)))
				.on_click(cx.listener(move |this, _, _, cx| this.select_tab(t, cx)))
				.child(div().w(px(20.)).text_center().child(glyph))
				.child(
					div()
						.flex_1()
						.text_sm()
						.when(active, |el| el.font_weight(FontWeight::SEMIBOLD))
						.child(label),
				)
				.when_some(badge_count, |el, count| {
					el.child(div().text_xs().text_color(p.muted()).child(count))
				});
			nav = nav.child(item.into_any_element());
		}
		root = root.child(nav);

		// Active colour card mini preview
		let name = p.name;
		let tagline = p.tagline;
		root = root.child(
			div()
				.id("side-palette")
				.flex()
				.flex_col()
				.gap_1()
				.p_3()
				.rounded_xl()
				.cursor_pointer()
				.bg(linear_gradient(
					135.,
					linear_color_stop(p.grad_a(), 0.),
					linear_color_stop(p.grad_b(), 1.),
				))
				.hover(|s| s.opacity(0.92))
				.on_click(cx.listener(|this, _, _, cx| this.select_tab(Tab::Cards, cx)))
				.child(
					div()
						.text_xs()
						.font_weight(FontWeight::BOLD)
						.text_color(tint(p.on_accent, 0xB0))
						.child("ACTIVE COLOUR CARD"),
				)
				.child(
					div()
						.text_base()
						.font_weight(FontWeight::BOLD)
						.text_color(p.on_accent())
						.child(name),
				)
				.child(
					div()
						.text_xs()
						.text_color(tint(p.on_accent, 0xCC))
						.child(tagline),
				),
		);

		root = root.child(div().flex_1());

		// Mini detection card
		let (dot_color, headline, subline) = match &self.install {
			Some(inst) => (
				p.success(),
				format!("Spotify {}", inst.version_raw),
				if inst.patched {
					"Patched · backups present".to_string()
				} else if inst.backups.is_empty() {
					"Clean install · ready".to_string()
				} else {
					"Clean · old backups kept".to_string()
				},
			),
			None if self.scanning => (
				p.warn(),
				"Scanning…".to_string(),
				"Looking for Spotify.exe".to_string(),
			),
			None => (
				p.muted(),
				"Spotify not found".to_string(),
				"%APPDATA%\\Spotify".to_string(),
			),
		};
		root = root.child(
			div()
				.flex()
				.flex_col()
				.gap_1()
				.p_3()
				.rounded_lg()
				.bg(p.surface())
				.border_1()
				.border_color(p.line())
				.child(
					div()
						.flex()
						.items_center()
						.gap_2()
						.child(div().size(px(8.)).rounded_full().bg(dot_color))
						.child(
							div()
								.text_sm()
								.font_weight(FontWeight::SEMIBOLD)
								.child(headline),
						),
				)
				.child(div().text_xs().text_color(p.muted()).child(subline)),
		);

		root = root.child(
			div()
				.text_xs()
				.text_color(p.muted())
				.child("v0.1.0 · GPUI 0.3 · Windows"),
		);
		root
	}

	fn render_topbar(&self, cx: &mut Context<Self>) -> Div {
		let p = self.palette();
		let mut dots = div().flex().items_center().gap_2();
		for (i, pal) in PALETTES.iter().enumerate() {
			let pal = *pal;
			let active = pal.id == p.id;
			dots = dots.child(
				div()
					.id(format!("topdot-{i}"))
					.size(px(16.))
					.rounded_full()
					.cursor_pointer()
					.bg(linear_gradient(
						135.,
						linear_color_stop(pal.accent(), 0.),
						linear_color_stop(pal.accent2(), 1.),
					))
					.when(active, |el| el.border_1().border_color(p.text()))
					.hover(|s| s.opacity(0.85))
					.on_click(cx.listener(move |this, _, _, cx| this.set_palette(pal.id, cx))),
			);
		}

		let latest_text = match &self.latest {
			Some(Ok((short, full))) => format!(
				"Latest Spotify {}",
				if short.is_empty() {
					full.as_str()
				} else {
					short.as_str()
				}
			),
			Some(Err(_)) => "Latest version unavailable".to_string(),
			None => "Checking latest version…".to_string(),
		};

		let status_text = if self.busy { "Working…" } else { "Idle" };
		let (status_fg, status_bg) = if self.busy {
			(p.accent(), tint(p.accent, 0x26))
		} else {
			(p.muted(), tint(p.surface_hi, 0x80))
		};

		div()
			.flex()
			.items_center()
			.justify_between()
			.h(px(78.))
			.flex_shrink_0()
			.px_6()
			.border_b_1()
			.border_color(p.line())
			.bg(p.bg())
			.child(
				div()
					.flex()
					.flex_col()
					.gap_1()
					.child(
						div()
							.text_2xl()
							.font_weight(FontWeight::BOLD)
							.child(self.tab.title()),
					)
					.child(
						div()
							.text_sm()
							.text_color(p.muted())
							.child(self.tab.subtitle()),
					),
			)
			.child(
				div()
					.flex()
					.items_center()
					.gap_3()
					.child(badge(latest_text, p.muted(), tint(p.surface_hi, 0x80)))
					.child(badge(status_text, status_fg, status_bg))
					.child(dots),
			)
	}

	fn render_status_bar(&self) -> Div {
		let p = self.palette();
		let (dot, text) = if self.busy {
			(p.accent(), "Working on Spotify…".to_string())
		} else if let Some(inst) = &self.install {
			if inst.patched {
				(p.warn(), format!("Spotify {} · patched", inst.version_raw))
			} else {
				(p.success(), format!("Spotify {} · clean", inst.version_raw))
			}
		} else {
			(p.muted(), "Spotify not detected".to_string())
		};
		let lyrics =
			if self.cfg.options.lyrics_stat == "off" || self.cfg.options.lyrics_stat.is_empty() {
				"off".to_string()
			} else {
				self.cfg.options.lyrics_stat.clone()
			};
		div()
			.flex()
			.items_center()
			.justify_between()
			.h(px(32.))
			.flex_shrink_0()
			.px_6()
			.bg(p.bg_alt())
			.border_t_1()
			.border_color(p.line())
			.text_xs()
			.text_color(p.muted())
			.child(
				div()
					.flex()
					.items_center()
					.gap_2()
					.child(div().size(px(7.)).rounded_full().bg(dot))
					.child(text),
			)
			.child(
				div()
					.flex()
					.items_center()
					.gap_4()
					.child(format!("Card: {}", p.name))
					.child(format!("Lyrics: {lyrics}"))
					.child("GPUI 0.3"),
			)
	}

	// -----------------------------------------------------------------------
	// Patch tab
	// -----------------------------------------------------------------------

	fn render_patch(&self, cx: &mut Context<Self>) -> Div {
		let p = self.palette();
		let mut root = div().flex().flex_col().gap_5().w_full();

		// Result banner
		if let Some((ok, msg)) = &self.banner {
			let (fg, bg, glyph) = if *ok {
				(p.success(), tint(p.success, 0x1F), "✓")
			} else {
				(p.danger(), tint(p.danger, 0x1F), "!")
			};
			let msg = msg.clone();
			root = root.child(
				div()
					.flex()
					.items_center()
					.gap_3()
					.p_4()
					.rounded_lg()
					.bg(bg)
					.border_1()
					.border_color(fg)
					.child(
						div()
							.flex()
							.items_center()
							.justify_center()
							.size(px(22.))
							.rounded_full()
							.bg(fg)
							.text_color(p.bg())
							.text_sm()
							.font_weight(FontWeight::BOLD)
							.child(glyph),
					)
					.child(
						div()
							.flex_1()
							.text_sm()
							.font_weight(FontWeight::SEMIBOLD)
							.text_color(p.text())
							.child(msg),
					),
			);
		}

		root = root.child(self.render_hero(cx));

		// Resulting stage strip
		root = root.child(self.render_stage_strip());

		// Colour card strip
		let mut pal_row = div().flex().flex_row().gap_3().w_full();
		for (i, pal) in PALETTES.iter().enumerate() {
			let pal = *pal;
			let active = pal.id == p.id;
			let name = pal.name;
			let tagline = pal.tagline;
			pal_row = pal_row.child(
				div()
					.id(format!("pal-mini-{i}"))
					.flex_1()
					.min_w(px(0.))
					.rounded_lg()
					.overflow_hidden()
					.cursor_pointer()
					.bg(p.surface())
					.border_1()
					.border_color(if active { p.accent() } else { p.line() })
					.hover(|s| s.opacity(0.94))
					.on_click(cx.listener(move |this, _, _, cx| this.set_palette(pal.id, cx)))
					.child(
						div()
							.h(px(44.))
							.w_full()
							.px_3()
							.flex()
							.items_center()
							.justify_between()
							.bg(linear_gradient(
								135.,
								linear_color_stop(pal.accent(), 0.),
								linear_color_stop(pal.accent2(), 1.),
							))
							.child(
								div()
									.text_sm()
									.font_weight(FontWeight::BOLD)
									.text_color(pal.on_accent())
									.child(name),
							)
							.when(active, |el| {
								el.child(
									div()
										.flex()
										.items_center()
										.justify_center()
										.size(px(16.))
										.rounded_full()
										.bg(pal.on_accent())
										.text_color(pal.accent())
										.text_xs()
										.font_weight(FontWeight::BOLD)
										.child("✓"),
								)
							}),
					)
					.child(
						div()
							.flex()
							.items_center()
							.justify_between()
							.gap_2()
							.px_3()
							.py_2()
							.child(
								div()
									.flex_1()
									.min_w(px(0.))
									.text_xs()
									.text_color(p.muted())
									.text_ellipsis()
									.child(tagline),
							)
							.child(
								div()
									.flex()
									.items_center()
									.gap_1()
									.child(div().size(px(8.)).rounded_full().bg(pal.accent()))
									.child(div().size(px(8.)).rounded_full().bg(pal.accent2()))
									.child(div().size(px(8.)).rounded_full().bg(pal.surface_hi())),
							),
					),
			);
		}
		root = root.child(
			div()
				.flex()
				.flex_col()
				.gap_3()
				.child(
					div()
						.flex()
						.items_end()
						.justify_between()
						.child(self.section_header(
							"Colour card",
							"Each card is a complete palette: background, surfaces, accents and status colours.",
						))
						.child(
							div()
								.id("open-cards")
								.text_xs()
								.font_weight(FontWeight::SEMIBOLD)
								.text_color(p.accent())
								.cursor_pointer()
								.hover(|s| s.opacity(0.8))
								.on_click(
									cx.listener(|this, _, _, cx| this.select_tab(Tab::Cards, cx)),
								)
								.child("Open colour cards →"),
						),
				)
				.child(pal_row),
		);

		// Patch options grid (2 columns)
		let mut grid = div().flex().flex_col().gap_3().w_full();
		for pair in OptKind::ALL.chunks(2) {
			let mut row = div().flex().flex_row().gap_3().w_full();
			for &kind in pair {
				let on = kind.get(&self.cfg.options);
				let title = kind.title();
				let desc = kind.desc();
				row = row.child(
					div()
						.id(format!("opt-{}", kind.index()))
						.flex_1()
						.min_w(px(0.))
						.flex()
						.items_center()
						.justify_between()
						.gap_4()
						.p_4()
						.rounded_lg()
						.cursor_pointer()
						.bg(p.surface())
						.border_1()
						.border_color(if on { tint(p.accent, 0x99) } else { p.line() })
						.hover(move |s| s.bg(p.surface_hi()))
						.on_click(cx.listener(move |this, _, _, cx| this.toggle(kind, cx)))
						.child(
							div()
								.flex()
								.flex_col()
								.gap_1()
								.flex_1()
								.min_w(px(0.))
								.child(
									div()
										.text_sm()
										.font_weight(FontWeight::SEMIBOLD)
										.child(title),
								)
								.child(div().text_xs().text_color(p.muted()).child(desc)),
						)
						.child(toggle_switch(on, p)),
				);
			}
			if pair.len() == 1 {
				row = row.child(div().flex_1());
			}
			grid = grid.child(row);
		}
		root = root.child(
			div()
				.flex()
				.flex_col()
				.gap_3()
				.child(self.section_header(
					"Patch options",
					"Saved to %APPDATA%\\RustSpot\\config.json and applied the next time you press Patch Spotify.",
				))
				.child(grid),
		);

		// Lyrics quick picker
		let selected = self.cfg.options.lyrics_stat.clone();
		let quick = [
			"off", "default", "spotify", "blue", "discord", "forest", "github", "lavender",
			"orange", "pinkle", "krux", "royal",
		];
		let themes = theme::bundled_lyrics_themes();
		let mut chips = div().flex().flex_wrap().gap_2().w_full();
		for (i, id) in quick.iter().enumerate() {
			let on = selected.as_str() == *id || (id == &"off" && selected.is_empty());
			let dot = if *id == "off" {
				p.muted()
			} else {
				themes
					.get(*id)
					.map(|c| css_color(&c.current))
					.unwrap_or(rgb(p.muted))
			};
			let id_owned = id.to_string();
			chips = chips.child(
				div()
					.id(format!("lyr-chip-{i}"))
					.flex()
					.items_center()
					.gap_2()
					.px_3()
					.py_1()
					.rounded_full()
					.cursor_pointer()
					.border_1()
					.border_color(if on { p.accent() } else { p.line() })
					.when(on, |el| el.bg(tint(p.accent, 0x26)).text_color(p.accent()))
					.when(!on, |el| el.bg(p.surface()).text_color(p.text()))
					.hover(|s| s.opacity(0.88))
					.on_click(cx.listener(move |this, _, _, cx| this.set_lyrics(&id_owned, cx)))
					.child(div().size(px(8.)).rounded_full().bg(dot))
					.child(div().text_xs().font_weight(FontWeight::SEMIBOLD).child(*id)),
			);
		}
		chips = chips.child(
			div()
				.id("all-lyrics")
				.flex()
				.items_center()
				.gap_2()
				.px_3()
				.py_1()
				.rounded_full()
				.cursor_pointer()
				.border_1()
				.border_color(p.line())
				.text_xs()
				.font_weight(FontWeight::SEMIBOLD)
				.text_color(p.accent())
				.hover(|s| s.opacity(0.85))
				.on_click(cx.listener(|this, _, _, cx| this.select_tab(Tab::Lyrics, cx)))
				.child("All 27 themes →"),
		);
		root = root.child(
            div()
                .flex()
                .flex_col()
                .gap_3()
                .child(self.section_header(
                    "Lyrics colour card",
                    "Static colours for Spotify's lyrics view. Pick a theme, then re-run Patch Spotify to inject it.",
                ))
                .child(chips),
        );

		root
	}

	fn render_stage_strip(&self) -> Div {
		let p = self.palette();
		let mut row = div()
			.flex()
			.flex_row()
			.items_center()
			.gap_2()
			.w_full()
			.p_3()
			.rounded_lg()
			.bg(p.bg_alt())
			.border_1()
			.border_color(p.line());
		for (i, stage) in self.stages.iter().enumerate() {
			let id = StageId::all()[i];
			let (fg, bg, mark) = match stage.state {
				StageState::Pending => (p.muted(), p.surface(), "○"),
				StageState::Active => (p.accent(), tint(p.accent, 0x26), "◐"),
				StageState::Done => (p.success(), tint(p.success, 0x22), "●"),
				StageState::Skipped => (p.muted(), tint(p.surface_hi, 0x80), "–"),
				StageState::Failed => (p.danger(), tint(p.danger, 0x22), "!"),
			};
			if i > 0 {
				row = row.child(div().flex_1().h(px(1.)).bg(p.line()));
			}
			row = row.child(
				div()
					.flex()
					.items_center()
					.gap_1()
					.flex_shrink_0()
					.child(
						div()
							.flex()
							.items_center()
							.justify_center()
							.size(px(18.))
							.rounded_full()
							.bg(bg)
							.text_xs()
							.text_color(fg)
							.child(mark),
					)
					.child(
						div()
							.text_xs()
							.font_weight(FontWeight::SEMIBOLD)
							.text_color(fg)
							.child(id.label()),
					),
			);
		}
		row
	}

	fn render_hero(&self, cx: &mut Context<Self>) -> Div {
		let p = self.palette();
		let busy = self.busy;
		let scanning = self.scanning;
		let has_install = self.install.is_some();

		let mut body = div()
			.flex()
			.items_center()
			.justify_between()
			.gap_5()
			.p_5()
			.w_full();

		match &self.install {
			Some(inst) => {
				let patched = inst.patched;
				let version = inst.version_raw.clone();
				let path = inst.dir.display().to_string();
				let backups = if inst.backups.is_empty() {
					"No backups yet — RustSpot creates xpui.bak + binary backups before patching."
						.to_string()
				} else {
					format!("Backups present: {}", inst.backups.join(" · "))
				};
				body = body.child(
					div()
						.flex()
						.flex_col()
						.gap_2()
						.flex_1()
						.min_w(px(0.))
						.child(
							div()
								.flex()
								.items_center()
								.gap_2()
								.child(
									div()
										.text_xs()
										.font_weight(FontWeight::BOLD)
										.text_color(p.muted())
										.child("SPOTIFY DESKTOP"),
								)
								.child(badge(version, p.accent(), tint(p.accent, 0x26)))
								.child(if patched {
									badge("PATCHED", p.warn(), tint(p.warn, 0x26))
								} else {
									badge("CLEAN", p.success(), tint(p.success, 0x26))
								}),
						)
						.child(
							div()
								.text_lg()
								.font_weight(FontWeight::BOLD)
								.text_ellipsis()
								.child(path),
						)
						.child(div().text_xs().text_color(p.muted()).child(backups)),
				);
			}
			None => {
				let (headline, sub) = if scanning {
					(
						"Scanning for Spotify…",
						"Looking for Spotify.exe in %APPDATA%\\Spotify",
					)
				} else {
					(
						"Spotify Desktop not found",
						"RustSpot looked in %APPDATA%\\Spotify. Install the latest Spotify below, or install it yourself and press Rescan.",
					)
				};
				body = body.child(
					div()
						.flex()
						.flex_col()
						.gap_2()
						.flex_1()
						.min_w(px(0.))
						.child(
							div()
								.text_xs()
								.font_weight(FontWeight::BOLD)
								.text_color(p.muted())
								.child("SPOTIFY DESKTOP"),
						)
						.child(
							div()
								.text_xl()
								.font_weight(FontWeight::BOLD)
								.child(headline),
						)
						.child(div().text_sm().text_color(p.muted()).child(sub)),
				);
			}
		}

		body = body.child(
			div()
				.flex()
				.flex_row()
				.items_center()
				.gap_2()
				.flex_shrink_0()
				.child(self.button(
					"hero-rescan",
					if scanning {
						"Scanning…".into()
					} else {
						"Rescan".into()
					},
					BtnKind::Secondary,
					!scanning && !busy,
					cx,
					|this, cx| this.rescan(cx),
				))
				.child(self.button(
					"hero-install",
					if busy {
						"Working…".into()
					} else {
						"Install latest Spotify".into()
					},
					BtnKind::Secondary,
					!busy,
					cx,
					|this, cx| this.start_install(cx),
				))
				.child(self.button(
					"hero-launch",
					"Launch Spotify".into(),
					BtnKind::Ghost,
					has_install && !busy,
					cx,
					|this, cx| this.launch(cx),
				)),
		);

		div()
			.flex()
			.flex_col()
			.w_full()
			.rounded_xl()
			.overflow_hidden()
			.bg(p.surface())
			.border_1()
			.border_color(p.line())
			.child(div().h(px(5.)).w_full().bg(linear_gradient(
				90.,
				linear_color_stop(p.accent(), 0.),
				linear_color_stop(p.accent2(), 1.),
			)))
			.child(body)
	}

	fn render_action_bar(&self, cx: &mut Context<Self>) -> Div {
		let p = self.palette();
		let busy = self.busy;
		let has_install = self.install.is_some();

		let progress_el: AnyElement =
			if busy {
				let (frac, label) = match self.progress {
					Some((done, total)) if total.unwrap_or(0) > 0 => {
						let total = total.unwrap_or(1);
						(
							(done as f32 / total as f32).clamp(0.03, 1.0),
							format!(
								"{:.0}% · {:.1} / {:.1} MB",
								100.0 * done as f32 / total as f32,
								done as f64 / 1_048_576.0,
								total as f64 / 1_048_576.0
							),
						)
					}
					_ => (0.06, "Working…".to_string()),
				};
				let bar_w = 220.0f32;
				let fill_w = (bar_w * frac).max(8.0);
				div()
					.flex()
					.items_center()
					.gap_3()
					.child(
						div()
							.w(px(bar_w))
							.h(px(6.))
							.rounded_full()
							.bg(p.surface_hi())
							.child(div().h(px(6.)).w(px(fill_w)).rounded_full().bg(
								linear_gradient(
									90.,
									linear_color_stop(p.accent(), 0.),
									linear_color_stop(p.accent2(), 1.),
								),
							)),
					)
					.child(div().text_xs().text_color(p.muted()).child(label))
					.into_any_element()
			} else {
				div()
					.text_xs()
					.text_color(p.muted())
					.child(
						"Re-patching restores clean backups first · Spotify is closed automatically while patching.",
					)
					.into_any_element()
			};

		div()
			.flex()
			.items_center()
			.justify_between()
			.gap_4()
			.px_6()
			.py_4()
			.flex_shrink_0()
			.bg(p.bg_alt())
			.border_t_1()
			.border_color(p.line())
			.child(
				div()
					.flex()
					.items_center()
					.gap_3()
					.child(self.button(
						"patch-primary",
						if busy {
							"Working…".into()
						} else {
							"Patch Spotify".into()
						},
						BtnKind::Primary,
						!busy && has_install,
						cx,
						|this, cx| this.start_patch(cx),
					))
					.child(self.button(
						"bar-install",
						"Install latest Spotify".into(),
						BtnKind::Secondary,
						!busy,
						cx,
						|this, cx| this.start_install(cx),
					))
					.child(self.button(
						"bar-launch",
						"Launch Spotify".into(),
						BtnKind::Ghost,
						has_install && !busy,
						cx,
						|this, cx| this.launch(cx),
					))
					.child(self.button(
						"bar-uninstall",
						"Uninstall Spotify".into(),
						BtnKind::Ghost,
						has_install && !busy,
						cx,
						|this, cx| this.uninstall(cx),
					)),
			)
			.child(progress_el)
	}

	// -----------------------------------------------------------------------
	// Colour cards tab
	// -----------------------------------------------------------------------

	fn render_cards(&self, cx: &mut Context<Self>) -> Div {
		let p = self.palette();
		let mut root = div().flex().flex_col().gap_5().w_full();
		root = root.child(self.section_header(
            "Six colour cards",
            "Each card defines the full workspace palette. Click any card to apply it immediately — the choice is saved to config.json.",
        ));

		for (row_idx, chunk) in PALETTES.chunks(3).enumerate() {
			let mut row = div().flex().flex_row().gap_4().w_full();
			for (col_idx, pal) in chunk.iter().enumerate() {
				let pal = *pal;
				let idx = row_idx * 3 + col_idx;
				let active = pal.id == p.id;
				let name = pal.name;
				let tagline = pal.tagline;
				let accent_hex = format!("#{:06X}", pal.accent);
				let accent2_hex = format!("#{:06X}", pal.accent2);

				let mut swatches = div().flex().items_center().gap_2().w_full();
				for (label, color) in [
					("bg", pal.bg),
					("surface", pal.surface),
					("raised", pal.surface_hi),
					("accent", pal.accent),
					("accent 2", pal.accent2),
					("text", pal.text),
				] {
					swatches = swatches.child(
						div()
							.flex()
							.flex_col()
							.gap_1()
							.flex_1()
							.min_w(px(0.))
							.child(
								div()
									.h(px(28.))
									.w_full()
									.rounded_md()
									.bg(rgb(color))
									.border_1()
									.border_color(rgb(pal.border)),
							)
							.child(
								div()
									.text_xs()
									.text_color(p.muted())
									.text_ellipsis()
									.child(label),
							),
					);
				}

				let mut card = div()
					.id(format!("pal-card-{idx}"))
					.flex()
					.flex_col()
					.flex_1()
					.min_w(px(0.))
					.rounded_xl()
					.overflow_hidden()
					.cursor_pointer()
					.bg(p.surface())
					.border_1()
					.border_color(if active { p.accent() } else { p.line() })
					.hover(|s| s.opacity(0.95))
					.on_click(cx.listener(move |this, _, _, cx| this.set_palette(pal.id, cx)));

				// Preview hero
				let mut hero = div()
					.h(px(164.))
					.w_full()
					.p_5()
					.flex()
					.flex_col()
					.justify_between()
					.bg(linear_gradient(
						135.,
						linear_color_stop(pal.accent(), 0.),
						linear_color_stop(pal.accent2(), 1.),
					))
					.child(
						div()
							.flex()
							.items_center()
							.justify_between()
							.child(
								div()
									.text_xs()
									.font_weight(FontWeight::BOLD)
									.text_color(pal.on_accent())
									.child("RUSTSPOT COLOUR CARD"),
							)
							.when(active, |el| {
								el.child(badge("ACTIVE", pal.accent(), tint(pal.on_accent, 0xCC)))
							}),
					)
					.child(
						div()
							.flex()
							.flex_col()
							.gap_1()
							.child(
								div()
									.text_2xl()
									.font_weight(FontWeight::BOLD)
									.text_color(pal.on_accent())
									.child(name),
							)
							.child(
								div()
									.text_sm()
									.text_color(tint(pal.on_accent, 0xCC))
									.child(tagline),
							),
					);
				// Mini fake-window accent bar
				hero = hero.child(
					div()
						.flex()
						.items_center()
						.gap_1()
						.child(
							div()
								.w(px(26.))
								.h(px(4.))
								.rounded_full()
								.bg(tint(pal.on_accent, 0xCC)),
						)
						.child(
							div()
								.w(px(12.))
								.h(px(4.))
								.rounded_full()
								.bg(tint(pal.on_accent, 0x66)),
						)
						.child(
							div()
								.w(px(12.))
								.h(px(4.))
								.rounded_full()
								.bg(tint(pal.on_accent, 0x66)),
						),
				);
				card = card.child(hero);

				card = card.child(
					div().p_5().flex().flex_col().gap_4().child(swatches).child(
						div()
							.flex()
							.items_center()
							.justify_between()
							.gap_2()
							.child(
								div()
									.text_xs()
									.font_family("Consolas")
									.text_color(p.muted())
									.child(format!("{accent_hex}  →  {accent2_hex}")),
							)
							.child(
								div()
									.text_xs()
									.font_weight(FontWeight::SEMIBOLD)
									.text_color(if active { p.accent() } else { p.muted() })
									.child(if active {
										"Current card"
									} else {
										"Click to apply"
									}),
							),
					),
				);
				row = row.child(card);
			}
			for _ in chunk.len()..3 {
				row = row.child(div().flex_1().min_w(px(0.)));
			}
			root = root.child(row);
		}

		// Preview strip: how a card looks on a small "app window"
		root = root.child(
			div()
				.flex()
				.flex_col()
				.gap_3()
				.child(self.section_header(
					"Colour roles",
					"Status colours and surfaces used across the app with the current card.",
				))
				.child(
					div()
						.flex()
						.flex_row()
						.gap_3()
						.w_full()
						.child(self.role_tile(
							"Accent",
							p.accent,
							"primary actions, active tabs",
							p.on_accent,
						))
						.child(self.role_tile(
							"Accent 2",
							p.accent2,
							"gradients, URLs, highlights",
							p.on_accent,
						))
						.child(self.role_tile(
							"Success",
							p.success,
							"detected, patched stages",
							p.bg,
						))
						.child(self.role_tile("Warning", p.warn, "already patched, notices", p.bg))
						.child(self.role_tile(
							"Danger",
							p.danger,
							"errors, telemetry endpoint",
							p.bg,
						)),
				),
		);

		root
	}

	fn role_tile(&self, title: &str, color: u32, note: &str, on_color: u32) -> Div {
		let p = self.palette();
		div()
			.flex()
			.flex_col()
			.gap_2()
			.flex_1()
			.min_w(px(0.))
			.p_4()
			.rounded_lg()
			.bg(p.surface())
			.border_1()
			.border_color(p.line())
			.child(
				div()
					.flex()
					.items_center()
					.justify_between()
					.gap_2()
					.child(
						div()
							.text_sm()
							.font_weight(FontWeight::SEMIBOLD)
							.child(title.to_string()),
					)
					.child(
						div()
							.px_2()
							.py_1()
							.rounded_md()
							.bg(rgb(color))
							.text_xs()
							.font_family("Consolas")
							.font_weight(FontWeight::BOLD)
							.text_color(rgb(on_color))
							.child(format!("#{:06X}", color)),
					),
			)
			.child(
				div()
					.text_xs()
					.text_color(p.muted())
					.child(note.to_string()),
			)
	}

	// -----------------------------------------------------------------------
	// Lyrics tab
	// -----------------------------------------------------------------------

	fn render_lyrics(&self, cx: &mut Context<Self>) -> Div {
		let p = self.palette();
		let themes = theme::bundled_lyrics_themes();
		let selected = self.cfg.options.lyrics_stat.clone();

		let mut root = div().flex().flex_col().gap_4().w_full();

		// Current selection card
		let mut current_note = format!("Lyrics colour: {selected}");
		if selected == "off" || selected.is_empty() {
			current_note = "Lyrics colour: off (Spotify default colours)".to_string();
		}
		root = root.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_4()
                .p_4()
                .rounded_xl()
                .bg(p.surface())
                .border_1()
                .border_color(p.line())
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .flex_1()
                        .min_w(px(0.))
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child("Static colours for Spotify's lyrics view"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(p.muted())
                                .child("The active theme is written to spotx-helper/lyrics-color/rules.css + colors.css when you run Patch Spotify."),
                        ),
                )
                .child(badge(current_note, p.accent(), tint(p.accent, 0x26))),
        );

		// Items: off + 27 themes, 4 per row
		let mut items: Vec<&str> = vec!["off"];
		items.extend(theme::LYRICS_ORDER.iter().copied());
		for (row_idx, chunk) in items.chunks(4).enumerate() {
			let mut row = div().flex().flex_row().gap_3().w_full();
			for (col_idx, id) in chunk.iter().enumerate() {
				let idx = row_idx * 4 + col_idx;
				let on = selected == *id || (*id == "off" && selected.is_empty());
				if *id == "off" {
					row = row.child(self.lyrics_card_off(idx, on, cx));
				} else if let Some(colors) = themes.get(*id) {
					row = row.child(self.lyrics_card(idx, id, colors, on, cx));
				}
			}
			for _ in chunk.len()..4 {
				row = row.child(div().flex_1().min_w(px(0.)));
			}
			root = root.child(row);
		}
		root
	}

	fn lyrics_card(
		&self,
		idx: usize,
		id: &str,
		c: &LyricsColors,
		on: bool,
		cx: &mut Context<Self>,
	) -> Stateful<Div> {
		let p = self.palette();
		let bg = css_color(&c.background);
		let past = css_color(&c.pasttext);
		let cur = css_color(&c.current);
		let next = css_color(&c.next);
		let hover = css_color(&c.hover);
		let mm = css_color(&c.maxmatch);
		let id_owned = id.to_string();
		let id_label = id.to_string();
		div()
			.id(format!("lyr-card-{idx}"))
			.flex()
			.flex_col()
			.flex_1()
			.min_w(px(0.))
			.rounded_lg()
			.overflow_hidden()
			.cursor_pointer()
			.bg(p.surface())
			.border_1()
			.border_color(if on { p.accent() } else { p.line() })
			.hover(|s| s.opacity(0.95))
			.on_click(cx.listener(move |this, _, _, cx| this.set_lyrics(&id_owned, cx)))
			.child(
				div()
					.h(px(98.))
					.w_full()
					.bg(bg)
					.px_4()
					.py_3()
					.flex()
					.flex_col()
					.justify_center()
					.gap_1()
					.child(
						div()
							.text_xs()
							.text_color(past)
							.text_ellipsis()
							.child("Yesterday, all my troubles seemed so far away"),
					)
					.child(
						div()
							.text_sm()
							.font_weight(FontWeight::BOLD)
							.text_color(cur)
							.text_ellipsis()
							.child("Now it looks as though they're here to stay"),
					)
					.child(
						div()
							.text_xs()
							.text_color(next)
							.text_ellipsis()
							.child("Oh, I believe in yesterday"),
					),
			)
			.child(
				div()
					.flex()
					.items_center()
					.justify_between()
					.gap_2()
					.px_3()
					.py_2()
					.child(
						div()
							.flex()
							.items_center()
							.gap_2()
							.min_w(px(0.))
							.child(div().size(px(8.)).rounded_full().bg(hover))
							.child(
								div()
									.text_xs()
									.font_weight(FontWeight::SEMIBOLD)
									.text_ellipsis()
									.child(id_label),
							),
					)
					.child(
						div()
							.flex()
							.items_center()
							.gap_1()
							.child(div().size(px(7.)).rounded_full().bg(cur))
							.child(div().size(px(7.)).rounded_full().bg(next))
							.child(div().size(px(7.)).rounded_full().bg(mm)),
					),
			)
			.when(on, |el| {
				el.child(
					div()
						.px_3()
						.py_1()
						.bg(tint(p.accent, 0x26))
						.text_xs()
						.font_weight(FontWeight::SEMIBOLD)
						.text_color(p.accent())
						.child("ACTIVE — re-run Patch Spotify to inject"),
				)
			})
	}

	fn lyrics_card_off(&self, idx: usize, on: bool, cx: &mut Context<Self>) -> Stateful<Div> {
		let p = self.palette();
		div()
			.id(format!("lyr-off-{idx}"))
			.flex()
			.flex_col()
			.flex_1()
			.min_w(px(0.))
			.rounded_lg()
			.overflow_hidden()
			.cursor_pointer()
			.bg(p.surface())
			.border_1()
			.border_color(if on { p.accent() } else { p.line() })
			.hover(|s| s.opacity(0.95))
			.on_click(cx.listener(|this, _, _, cx| this.set_lyrics("off", cx)))
			.child(
				div()
					.h(px(98.))
					.w_full()
					.bg(p.bg_alt())
					.px_4()
					.py_3()
					.flex()
					.flex_col()
					.justify_center()
					.gap_1()
					.child(
						div()
							.text_xs()
							.text_color(p.muted())
							.child("Yesterday, all my troubles seemed so far away"),
					)
					.child(
						div()
							.text_sm()
							.font_weight(FontWeight::SEMIBOLD)
							.text_color(p.text())
							.child("Now it looks as though they're here to stay"),
					)
					.child(
						div()
							.text_xs()
							.text_color(p.muted())
							.child("Oh, I believe in yesterday"),
					),
			)
			.child(
				div()
					.flex()
					.items_center()
					.justify_between()
					.px_3()
					.py_2()
					.child(
						div()
							.flex()
							.items_center()
							.gap_2()
							.child(div().size(px(8.)).rounded_full().bg(p.muted()))
							.child(
								div()
									.text_xs()
									.font_weight(FontWeight::SEMIBOLD)
									.child("off"),
							),
					)
					.child(
						div()
							.text_xs()
							.text_color(p.muted())
							.child("Spotify defaults"),
					),
			)
			.when(on, |el| {
				el.child(
					div()
						.px_3()
						.py_1()
						.bg(tint(p.accent, 0x26))
						.text_xs()
						.font_weight(FontWeight::SEMIBOLD)
						.text_color(p.accent())
						.child("ACTIVE — no lyric CSS injected"),
				)
			})
	}

	// -----------------------------------------------------------------------
	// Endpoints tab
	// -----------------------------------------------------------------------

	fn render_apis(&self, cx: &mut Context<Self>) -> Div {
		let p = self.palette();
		let mut root = div().flex().flex_col().gap_4().w_full();

		root = root.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_4()
                .p_4()
                .rounded_xl()
                .bg(p.surface())
                .border_1()
                .border_color(p.line())
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .flex_1()
                        .min_w(px(0.))
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child("Same endpoints as SpotX: 10 author / third-party + 3 Spotify + 1 opt-in form"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(p.muted())
                                .child("RustSpot keeps every URL identical to SpotX (raw GitHub feed, GitHub Pages mirror, LoaderSpot manifest, installer worker, ingest worker and the endpoints checkVersion.js / sectionBlock.js hook)."),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .flex_shrink_0()
                        .child(self.button(
                            "probe-all",
                            "Probe all".into(),
                            BtnKind::Secondary,
                            self.probing.is_empty(),
                            cx,
                            |this, cx| this.probe_all(cx),
                        ))
                        .child(self.button(
                            "check-latest",
                            if self.latest_loading { "Checking…".into() } else { "Check latest version".into() },
                            BtnKind::Secondary,
                            !self.latest_loading,
                            cx,
                            |this, cx| this.check_latest(cx),
                        )),
                ),
        );

		if let Some(Ok((short, full))) = &self.latest {
			root = root.child(
				div()
					.flex()
					.items_center()
					.justify_between()
					.gap_3()
					.p_4()
					.rounded_lg()
					.bg(tint(p.success, 0x1A))
					.border_1()
					.border_color(tint(p.success, 0x66))
					.child(
						div()
							.flex()
							.items_center()
							.gap_2()
							.child(div().size(px(8.)).rounded_full().bg(p.success()))
							.child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(
								format!(
									"Latest Spotify: {} — full version {full}",
									if short.is_empty() {
										full.as_str()
									} else {
										short.as_str()
									}
								),
							)),
					)
					.child(
						div()
							.text_xs()
							.font_family("Consolas")
							.text_color(p.muted())
							.child(api::installer_url(full, api::system_arch())),
					),
			);
		}

		for ep in &self.apis {
			root = root.child(self.render_endpoint(ep, cx));
		}
		root
	}

	fn category_color(&self, cat: ApiCategory) -> u32 {
		let p = self.palette();
		match cat {
			ApiCategory::Source => p.accent,
			ApiCategory::Mirror => p.accent2,
			ApiCategory::Manifest => p.warn,
			ApiCategory::Latest => p.success,
			ApiCategory::Installer => p.accent,
			ApiCategory::Telemetry => p.danger,
			ApiCategory::Spotify => p.accent2,
			ApiCategory::OptIn => p.muted,
		}
	}

	fn render_endpoint(&self, ep: &Endpoint, cx: &mut Context<Self>) -> Div {
		let p = self.palette();
		let cat_color = self.category_color(ep.category);
		let cat_label = ep.category.label();
		let name = ep.name;
		let detail = ep.detail;
		let url = ep.url.clone();
		let id = ep.id;
		let probe_url = ep.probe.clone();
		let probing = self.probing.contains(id);

		let result_el: AnyElement = if probing {
			badge("probing…", p.muted(), tint(p.muted, 0x22)).into_any_element()
		} else if let Some(res) = self.probes.get(id) {
			match res {
				Ok(s) => badge(s.clone(), p.success(), tint(p.success, 0x22)).into_any_element(),
				Err(e) => badge(short_err(e), p.danger(), tint(p.danger, 0x22)).into_any_element(),
			}
		} else {
			div().into_any_element()
		};

		let probe_btn = div()
			.id(format!("probe-{id}"))
			.flex()
			.items_center()
			.justify_center()
			.px_3()
			.py_1()
			.rounded_md()
			.flex_shrink_0()
			.text_xs()
			.font_weight(FontWeight::SEMIBOLD)
			.when(probing, |el| el.bg(p.surface_hi()).text_color(p.muted()))
			.when(!probing, |el| {
				el.bg(p.surface_hi()).text_color(p.text()).cursor_pointer()
			})
			.hover(move |s| s.bg(tint(p.accent, 0x33)))
			.when(!probing, |el| {
				let url = probe_url.clone();
				el.on_click(cx.listener(move |this, _, _, cx| this.probe(id, url.clone(), cx)))
			})
			.child(if probing { "…" } else { "Probe" });

		div()
			.flex()
			.flex_col()
			.gap_2()
			.w_full()
			.p_4()
			.rounded_lg()
			.bg(p.surface())
			.border_1()
			.border_color(p.line())
			.child(
				div()
					.flex()
					.items_center()
					.gap_3()
					.child(badge(cat_label, rgb(cat_color), tint(cat_color, 0x26)))
					.child(
						div()
							.text_sm()
							.font_weight(FontWeight::SEMIBOLD)
							.child(name),
					)
					.child(div().flex_1())
					.child(result_el)
					.child(probe_btn),
			)
			.child(
				div()
					.text_sm()
					.font_family("Consolas")
					.text_color(p.accent2())
					.child(url),
			)
			.child(div().text_xs().text_color(p.muted()).child(detail))
	}

	// -----------------------------------------------------------------------
	// Log tab
	// -----------------------------------------------------------------------

	fn render_log(&self, cx: &mut Context<Self>) -> Div {
		let p = self.palette();
		let misses = self.logs.iter().filter(|(l, _)| *l == Level::Miss).count();
		let visible = self.logs.len() - if self.show_miss { 0 } else { misses };

		let mut controls = div()
			.flex()
			.items_center()
			.gap_3()
			.child(
				div()
					.id("toggle-miss")
					.flex()
					.items_center()
					.gap_2()
					.px_3()
					.py_1()
					.rounded_full()
					.cursor_pointer()
					.border_1()
					.border_color(if self.show_miss { p.accent() } else { p.line() })
					.when(self.show_miss, |el| {
						el.bg(tint(p.accent, 0x26)).text_color(p.accent())
					})
					.when(!self.show_miss, |el| {
						el.bg(p.surface()).text_color(p.muted())
					})
					.hover(|s| s.opacity(0.88))
					.on_click(cx.listener(|this, _, _, cx| {
						this.show_miss = !this.show_miss;
						cx.notify();
					}))
					.child(div().size(px(8.)).rounded_full().bg(if self.show_miss {
						p.accent()
					} else {
						p.muted()
					}))
					.child(
						div()
							.text_xs()
							.font_weight(FontWeight::SEMIBOLD)
							.child(format!("Show skipped patterns ({misses})")),
					),
			)
			.child(
				div()
					.text_xs()
					.text_color(p.muted())
					.child(format!("{visible} visible · {} total", self.logs.len())),
			);

		controls = controls.child(self.button(
			"clear-log",
			"Clear log".into(),
			BtnKind::Ghost,
			!self.logs.is_empty(),
			cx,
			|this, cx| {
				this.logs.clear();
				cx.notify();
			},
		));

		let mut panel = div()
			.id("log-panel")
			.flex()
			.flex_col()
			.gap_1()
			.w_full()
			.p_4()
			.rounded_xl()
			.bg(p.bg_alt())
			.border_1()
			.border_color(p.line());

		let mut shown = 0usize;
		for (level, text) in self.logs.iter() {
			if *level == Level::Miss && !self.show_miss {
				continue;
			}
			shown += 1;
			let (tag, color) = match level {
				Level::Info => ("INFO", p.muted()),
				Level::Ok => ("OK", p.success()),
				Level::Warn => ("WARN", p.warn()),
				Level::Err => ("ERR", p.danger()),
				Level::Step => ("STEP", p.accent()),
				Level::Miss => ("MISS", rgb(p.muted).into()),
			};
			panel = panel.child(
				div()
					.flex()
					.items_start()
					.gap_3()
					.w_full()
					.child(
						div()
							.w(px(42.))
							.flex_shrink_0()
							.text_xs()
							.font_family("Consolas")
							.font_weight(FontWeight::BOLD)
							.text_color(color)
							.child(tag),
					)
					.child(
						div()
							.flex_1()
							.min_w(px(0.))
							.text_xs()
							.font_family("Consolas")
							.when(*level == Level::Miss, |el| el.text_color(p.muted()))
							.when(*level != Level::Miss, |el| {
								el.text_color(match level {
									Level::Step => p.accent(),
									Level::Err => p.danger(),
									Level::Warn => p.warn(),
									_ => p.text(),
								})
							})
							.child(text.clone()),
					),
			);
		}
		if shown == 0 {
			panel = panel.child(
				div()
					.text_xs()
					.text_color(p.muted())
					.child("No log lines to show yet."),
			);
		}

		let mut root = div().flex().flex_col().gap_4().w_full();
		root = root.child(controls);
		root = root.child(panel);
		root
	}

	// -----------------------------------------------------------------------
	// Root
	// -----------------------------------------------------------------------

	fn render_content(&self, cx: &mut Context<Self>) -> AnyElement {
		match self.tab {
			Tab::Patch => self.render_patch(cx).into_any_element(),
			Tab::Cards => self.render_cards(cx).into_any_element(),
			Tab::Lyrics => self.render_lyrics(cx).into_any_element(),
			Tab::Apis => self.render_apis(cx).into_any_element(),
			Tab::Log => self.render_log(cx).into_any_element(),
		}
	}
}

impl Render for AppView {
	fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let p = self.palette();
		let content = self.render_content(cx);
		let action_bar = if self.tab == Tab::Patch {
			Some(self.render_action_bar(cx))
		} else {
			None
		};

		div()
			.flex()
			.flex_row()
			.size_full()
			.bg(p.bg())
			.text_color(p.text())
			.font_family("Segoe UI")
			.child(self.render_sidebar(cx))
			.child(
				div()
					.flex()
					.flex_col()
					.flex_1()
					.min_w(px(0.))
					.h_full()
					.child(self.render_topbar(cx))
					.child(
						div()
							.id("content-scroll")
							.flex()
							.flex_col()
							.flex_1()
							.min_h(px(0.))
							.w_full()
							.overflow_y_scroll()
							.px_6()
							.py_5()
							.child(content),
					)
					.when_some(action_bar, |el, bar| el.child(bar))
					.child(self.render_status_bar()),
			)
	}
}
