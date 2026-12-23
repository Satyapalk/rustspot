//! Local Spotify installation discovery and version helpers (Windows only).

use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct SpotifyInstall {
	pub dir: PathBuf,
	pub exe: PathBuf,
	pub dll: PathBuf,
	pub xpui: PathBuf,
	pub login: PathBuf,
	pub version_raw: String,
	/// major.minor.patch
	pub version3: (u64, u64, u64),
	pub patched: bool,
	pub backups: Vec<String>,
}

/// Default Spotify Desktop location on Windows: `%APPDATA%\Spotify`.
pub fn default_dir() -> PathBuf {
	dirs::data_dir()
		.map(|d| d.join("Spotify"))
		.unwrap_or_else(|| PathBuf::from(r"C:\Users\Public").join("Spotify"))
}

pub fn detect(custom_dir: Option<&str>) -> Option<SpotifyInstall> {
	let dir = match custom_dir {
		Some(p) if !p.trim().is_empty() => PathBuf::from(p.trim()),
		_ => default_dir(),
	};
	let exe = dir.join("Spotify.exe");
	if !exe.is_file() {
		return None;
	}
	let dll = dir.join("Spotify.dll");
	let xpui = dir.join("Apps").join("xpui.spa");
	let login = dir.join("Apps").join("login.spa");

	let version_raw = file_version(&exe)
		.or_else(|| file_version(&dll))
		.unwrap_or_else(|| "0.0.0".to_string());
	let version3 = version3_of(&version_raw);

	let mut backups = Vec::new();
	for name in ["xpui.bak", "Spotify.dll.bak", "Spotify.bak"] {
		let p = if name == "xpui.bak" {
			dir.join("Apps").join(name)
		} else {
			dir.join(name)
		};
		if p.is_file() {
			backups.push(name.to_string());
		}
	}

	let patched = xpui_is_patched(&xpui);

	Some(SpotifyInstall {
		dir,
		exe,
		dll,
		xpui,
		login,
		version_raw,
		version3,
		patched,
		backups,
	})
}

fn xpui_is_patched(xpui: &Path) -> bool {
	let Ok(file) = std::fs::File::open(xpui) else {
		return false;
	};
	let Ok(mut zip) = zip::ZipArchive::new(file) else {
		return false;
	};
	let Ok(mut entry) = zip.by_name("xpui.js") else {
		return false;
	};
	let mut buf = [0u8; 64 * 1024];
	use std::io::Read;
	let mut carry = Vec::new();
	loop {
		let Ok(n) = entry.read(&mut buf) else {
			break;
		};
		if n == 0 {
			break;
		}
		carry.extend_from_slice(&buf[..n]);
		let lower = String::from_utf8_lossy(&carry).to_ascii_lowercase();
		if lower.contains("patched by spotx") {
			return true;
		}
		if carry.len() > 4096 {
			let keep = carry.len() - 64;
			carry.drain(..keep);
		}
	}
	false
}

/// Parse a Spotify version string like `1.2.95.453.gab12cd` into major.minor.patch.
pub fn version3_of(raw: &str) -> (u64, u64, u64) {
	let core = raw.trim();
	let core = core.split(".g").next().unwrap_or(core);
	let mut it = core
		.split('.')
		.map(|p| p.trim().parse::<u64>().unwrap_or(0));
	(
		it.next().unwrap_or(0),
		it.next().unwrap_or(0),
		it.next().unwrap_or(0),
	)
}

/// Extract the X.Y.Z triple from an arbitrary version string. `None` when unparseable.
pub fn parse3(s: &str) -> Option<(u64, u64, u64)> {
	let mut it = s.trim().split('.').map(|p| p.parse::<u64>().ok());
	let a = it.next()??;
	let b = it.next()??;
	let c = it.next()??;
	Some((a, b, c))
}

pub fn v3_str(v: (u64, u64, u64)) -> String {
	format!("{}.{}.{}", v.0, v.1, v.2)
}

/// Mirrors `Test-PatchVersionMatch`: `fr <= v <= to`, where empty `to` means open-ended.
pub fn in_range(v: (u64, u64, u64), fr: Option<&str>, to: Option<&str>) -> bool {
	let ok_from = match fr.filter(|s| !s.trim().is_empty()) {
		Some(f) => parse3(f).map(|f| f <= v).unwrap_or(false),
		None => false,
	};
	let ok_to = match to.filter(|s| !s.trim().is_empty()) {
		Some(t) => parse3(t).map(|t| t >= v).unwrap_or(false),
		None => true,
	};
	ok_from && ok_to
}

/// True when a `Spotify.exe` process is currently running.
pub fn is_running() -> bool {
	use std::os::windows::process::CommandExt;
	const CREATE_NO_WINDOW: u32 = 0x0800_0000;
	match std::process::Command::new("tasklist")
		.args(["/FI", "IMAGENAME eq Spotify.exe", "/NH"])
		.creation_flags(CREATE_NO_WINDOW)
		.output()
	{
		Ok(out) => String::from_utf8_lossy(&out.stdout)
			.to_ascii_lowercase()
			.contains("spotify.exe"),
		Err(_) => false,
	}
}

/// Force-close all Spotify processes (mirrors SpotX's `Kill-Spotify`).
pub fn kill_running() {
	use std::os::windows::process::CommandExt;
	const CREATE_NO_WINDOW: u32 = 0x0800_0000;
	let _ = std::process::Command::new("taskkill")
		.args(["/IM", "Spotify.exe", "/F", "/T"])
		.creation_flags(CREATE_NO_WINDOW)
		.stdout(std::process::Stdio::null())
		.stderr(std::process::Stdio::null())
		.status();
}

/// Read `FileVersion` from a Windows PE's VERSIONINFO resource.
pub fn file_version(path: &Path) -> Option<String> {
	use std::ffi::c_void;
	use windows_sys::Win32::Storage::FileSystem::{
		GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
	};

	use std::os::windows::ffi::OsStrExt;
	let wide: Vec<u16> = path
		.as_os_str()
		.encode_wide()
		.chain(std::iter::once(0))
		.collect();

	unsafe {
		let mut handle = 0u32;
		let size = GetFileVersionInfoSizeW(wide.as_ptr(), &mut handle);
		if size == 0 {
			return None;
		}
		let mut data = vec![0u8; size as usize];
		if GetFileVersionInfoW(wide.as_ptr(), 0, size, data.as_mut_ptr() as *mut c_void) == 0 {
			return None;
		}
		// Discover the translation table so localized builds (e.g. 0407 German) work too.
		let mut translations: Vec<(u16, u16)> = Vec::new();
		let tr_sub: Vec<u16> = "\\VarFileInfo\\Translation"
			.encode_utf16()
			.chain(std::iter::once(0))
			.collect();
		let mut tr_ptr: *mut c_void = std::ptr::null_mut();
		let mut tr_len: u32 = 0;
		if VerQueryValueW(
			data.as_ptr() as *const c_void,
			tr_sub.as_ptr(),
			&mut tr_ptr,
			&mut tr_len,
		) != 0
			&& !tr_ptr.is_null()
			&& tr_len >= 4
		{
			let count = (tr_len as usize) / 4;
			let pairs = std::slice::from_raw_parts(tr_ptr as *const u16, count * 2);
			for pair in pairs.chunks_exact(2) {
				translations.push((pair[0], pair[1]));
			}
		}
		translations.push((0x0409, 0x04b0));
		translations.push((0x0409, 0x0000));
		for (lang, cp) in translations {
			let sub: Vec<u16> = format!("\\StringFileInfo\\{lang:04x}{cp:04x}\\FileVersion")
				.encode_utf16()
				.chain(std::iter::once(0))
				.collect();
			let mut ptr: *mut c_void = std::ptr::null_mut();
			let mut len: u32 = 0;
			if VerQueryValueW(
				data.as_ptr() as *const c_void,
				sub.as_ptr(),
				&mut ptr,
				&mut len,
			) == 0
				|| ptr.is_null()
				|| len == 0
			{
				continue;
			}
			let slice = std::slice::from_raw_parts(ptr as *const u16, len as usize);
			let end = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
			let s = String::from_utf16_lossy(&slice[..end]).trim().to_string();
			if !s.is_empty() {
				return Some(s);
			}
		}
		None
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn version3_of_strips_git_suffix() {
		assert_eq!(version3_of("1.2.95.453.gab12cd"), (1, 2, 95));
		assert_eq!(version3_of("1.3.14.3042.gfdd7fef95d9f"), (1, 3, 14));
		assert_eq!(version3_of("1.2.3"), (1, 2, 3));
		assert_eq!(version3_of("   9.8.7   "), (9, 8, 7));
	}

	#[test]
	fn parse3_valid_and_invalid() {
		assert_eq!(parse3("1.2.3"), Some((1, 2, 3)));
		assert_eq!(parse3("10.20.30"), Some((10, 20, 30)));
		assert_eq!(parse3("1.2"), None);
		assert_eq!(parse3("abc.def.ghi"), None);
		assert_eq!(parse3(""), None);
	}

	#[test]
	fn in_range_semantics() {
		let v = (1, 2, 3);
		// fr <= v <= to
		assert!(in_range(v, Some("1.0.0"), Some("2.0.0")));
		assert!(in_range(v, Some("1.2.3"), Some("1.2.3")));
		assert!(!in_range(v, Some("2.0.0"), Some("3.0.0"))); // below fr
		assert!(!in_range(v, Some("1.0.0"), Some("1.0.0"))); // above to
		// missing fr -> false
		assert!(!in_range(v, None, Some("9.0.0")));
		assert!(!in_range(v, Some(""), Some("9.0.0")));
		// missing to -> open-ended
		assert!(in_range(v, Some("1.0.0"), None));
		assert!(in_range(v, Some("1.0.0"), Some("")));
	}
}
