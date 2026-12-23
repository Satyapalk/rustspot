//! Background workers: blocking network/disk work runs on OS threads and reports
//! progress to the GPUI foreground task through a flume channel.

use crate::api::{self, HttpClient};
use crate::options::PatchOptions;
use crate::patcher::{self, Level, Reporter, StageId, StageState};
use crate::spotify::{self, SpotifyInstall};
use flume::{Receiver, Sender};

#[derive(Clone, Debug)]
pub enum WorkerEvent {
	Log(Level, String),
	Stage(StageId, StageState, String),
	Progress {
		done: u64,
		total: Option<u64>,
	},
	Detected(Option<SpotifyInstall>),
	JobDone(String),
	JobFailed(String),
	Latest(Result<(String, String), String>),
	Probe {
		id: String,
		result: Result<String, String>,
	},
	Busy(bool),
}

pub fn channel() -> (Sender<WorkerEvent>, Receiver<WorkerEvent>) {
	flume::unbounded()
}

struct ChanReporter {
	tx: Sender<WorkerEvent>,
}

impl Reporter for ChanReporter {
	fn log(&mut self, level: Level, text: &str) {
		let _ = self.tx.send(WorkerEvent::Log(level, text.to_string()));
	}
	fn stage(&mut self, stage: StageId, state: StageState, detail: &str) {
		let _ = self
			.tx
			.send(WorkerEvent::Stage(stage, state, detail.to_string()));
	}
	fn progress(&mut self, done: u64, total: Option<u64>) {
		let _ = self.tx.send(WorkerEvent::Progress { done, total });
	}
}

pub fn spawn_detect(tx: Sender<WorkerEvent>, dir: String) {
	std::thread::spawn(move || {
		let inst = spotify::detect(Some(&dir));
		let _ = tx.send(WorkerEvent::Detected(inst));
	});
}

pub fn spawn_patch(tx: Sender<WorkerEvent>, opts: PatchOptions) {
	std::thread::spawn(move || {
		let _ = tx.send(WorkerEvent::Busy(true));
		let mut rep = ChanReporter { tx: tx.clone() };
		let client = HttpClient::new();
		match patcher::patch_installed(&client, &opts, &mut rep) {
			Ok(out) => {
				rep.log(
                    Level::Ok,
                    &format!(
                        "Finished: {} rules applied to xpui.spa ({} version-specific rules skipped), {} injected helper(s), {} binary rule(s) on Spotify {}",
                        out.applied, out.missing, out.scripts_injected, out.binary_rules, out.version
                    ),
                );
				rep.log(
                    Level::Info,
                    "Restart Spotify (or launch it from RustSpot) to load the patched UI. Run RustSpot again any time to re-patch; backups are restored automatically.",
                );
				let _ = tx.send(WorkerEvent::JobDone(format!(
					"Patched Spotify {} — {} rules applied",
					out.version, out.applied
				)));
				let inst = spotify::detect(Some(&opts.spotify_dir));
				let _ = tx.send(WorkerEvent::Detected(inst));
			}
			Err(e) => {
				rep.log(Level::Err, &format!("Patch failed: {e}"));
				let _ = tx.send(WorkerEvent::JobFailed(e));
			}
		}
		let _ = tx.send(WorkerEvent::Busy(false));
	});
}

pub fn spawn_install(tx: Sender<WorkerEvent>, opts: PatchOptions) {
	std::thread::spawn(move || {
		let _ = tx.send(WorkerEvent::Busy(true));
		let mut rep = ChanReporter { tx: tx.clone() };
		let client = HttpClient::new();
		match patcher::install_latest(&client, &opts, &mut rep) {
			Ok(inst) => {
				rep.log(
					Level::Ok,
					&format!(
						"Spotify {} is ready at {}",
						inst.version_raw,
						inst.dir.display()
					),
				);
				let _ = tx.send(WorkerEvent::JobDone(format!(
					"Installed Spotify {}",
					inst.version_raw
				)));
				let detected = spotify::detect(Some(&opts.spotify_dir));
				let _ = tx.send(WorkerEvent::Detected(detected));
			}
			Err(e) => {
				rep.log(Level::Err, &format!("Install failed: {e}"));
				let _ = tx.send(WorkerEvent::JobFailed(e));
			}
		}
		let _ = tx.send(WorkerEvent::Busy(false));
	});
}

pub fn spawn_latest(tx: Sender<WorkerEvent>) {
	std::thread::spawn(move || {
		let client = HttpClient::new();
		let res = api::fetch_latest(&client);
		let _ = tx.send(WorkerEvent::Latest(res));
	});
}

pub fn spawn_probe(tx: Sender<WorkerEvent>, id: String, url: String) {
	std::thread::spawn(move || {
		let client = HttpClient::new();
		let result = match client.status(&url) {
			Ok(code) => Ok(format!("HTTP {code}")),
			Err(e) => Err(e),
		};
		let _ = tx.send(WorkerEvent::Probe { id, result });
	});
}

pub fn spawn_launch(tx: Sender<WorkerEvent>, opts: PatchOptions) {
	std::thread::spawn(move || match patcher::launch_spotify(&opts) {
		Ok(_) => {
			let _ = tx.send(WorkerEvent::JobDone("Spotify launched".to_string()));
		}
		Err(e) => {
			let _ = tx.send(WorkerEvent::JobFailed(e));
		}
	});
}

pub fn spawn_uninstall(tx: Sender<WorkerEvent>, opts: PatchOptions) {
	std::thread::spawn(move || match patcher::uninstall_spotify(&opts) {
		Ok(_) => {
			let _ = tx.send(WorkerEvent::JobDone("Spotify uninstalled".to_string()));
			let inst = spotify::detect(Some(&opts.spotify_dir));
			let _ = tx.send(WorkerEvent::Detected(inst));
		}
		Err(e) => {
			let _ = tx.send(WorkerEvent::JobFailed(e));
		}
	});
}
