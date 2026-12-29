//! Self-update from GitHub: check, download, verify (SHA-256 + minisign), stage, then
//! swap the files when the app is idle and restart. The old process waits for the new one to
//! report a good start and puts the old files back if it does not.

use crate::app::sys::{self, data_dir, exe_dir, wide};
use crate::app::ui_queue::{post, Cmd};
use anyhow::{anyhow, bail, Context, Result};
use semver::Version;
use std::path::{Path, PathBuf};
use std::time::Duration;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
use windows::Win32::System::Threading::*;
use windowsill::core::problem::Problem;
use windowsill::core::update::{self, parse_version, Release, RELEASES_API, RELEASE_PUBLIC_KEY, ZIP_NAME};

#[derive(Debug, Clone)]
pub enum UpdateMsg {
    UpToDate,
    Available {
        version: String,
        notes: String,
    },
    /// Downloaded, verified and staged; can be installed.
    Ready {
        version: String,
        notes: String,
    },
    Failed(Problem),
}

pub fn current() -> Version {
    parse_version(windowsill::VERSION).expect("own version")
}

fn http() -> Result<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .use_preconfigured_tls(crate::app::tls::web_config())
        .user_agent(format!("Windowsill/{}", windowsill::VERSION))
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(300))
        .build()?)
}

async fn releases(c: &reqwest::Client, pre: bool) -> Result<Vec<Release>> {
    if !pre {
        let r = c.get(format!("{RELEASES_API}/latest")).send().await.context(Problem::Unreachable)?;
        if r.status().as_u16() == 404 {
            return Ok(vec![]);
        }
        if !r.status().is_success() {
            return Err(anyhow!("HTTP {}", r.status()).context(Problem::Unreachable));
        }
        return Ok(vec![r.json().await.context(Problem::Unreachable)?]);
    }
    let r = c.get(format!("{RELEASES_API}?per_page=20")).send().await.context(Problem::Unreachable)?;
    if !r.status().is_success() {
        return Err(anyhow!("HTTP {}", r.status()).context(Problem::Unreachable));
    }
    r.json().await.context(Problem::Unreachable)
}

pub fn staging_dir(v: &str) -> PathBuf {
    data_dir().join("update").join(v)
}

/// Checks; with `download`, also fetches, verifies and stages the update.
pub fn check(rt: &tokio::runtime::Runtime, pre: bool, bad: Vec<String>, download: bool) {
    rt.spawn(async move {
        let msg = match check_inner(pre, &bad, download).await {
            Ok(m) => m,
            Err(e) => {
                log::warn!("update check: {e:#}");
                UpdateMsg::Failed(Problem::of(&e))
            }
        };
        post(Cmd::Update(msg));
    });
}

async fn check_inner(pre: bool, bad: &[String], download: bool) -> Result<UpdateMsg> {
    let c = http()?;
    let rels = releases(&c, pre).await?;
    let Some(rel) = update::pick_update(&current(), &rels, pre, bad) else {
        if let Some(v) = update::unfinished(&current(), &rels, pre, bad) {
            return Err(anyhow!("release {v} lacks files").context(Problem::Incomplete));
        }
        return Ok(UpdateMsg::UpToDate);
    };
    let version = rel.version().unwrap();
    let vs = version.to_string();
    let notes = rel.body.clone().unwrap_or_default();
    if !download {
        return Ok(UpdateMsg::Available { version: vs, notes });
    }
    let dir = staging_dir(&vs);
    if dir.join("verified").exists() {
        return Ok(UpdateMsg::Ready { version: vs, notes });
    }
    let get = |name: String| {
        let c = c.clone();
        let url = rel.asset(&name).map(|a| a.browser_download_url.clone());
        async move {
            let url = url.ok_or_else(|| anyhow!("release lacks {name}").context(Problem::Incomplete))?;
            let r = c.get(&url).send().await.context(Problem::Unreachable)?;
            if !r.status().is_success() {
                let why = if r.status().as_u16() == 404 { Problem::Incomplete } else { Problem::Unreachable };
                return Err(anyhow!("{name}: HTTP {}", r.status()).context(why));
            }
            Ok::<Vec<u8>, anyhow::Error>(r.bytes().await.context(Problem::Unreachable)?.to_vec())
        }
    };
    let zip = get(ZIP_NAME.to_string()).await?;
    let sha = String::from_utf8(get(format!("{ZIP_NAME}.sha256")).await?).context(Problem::Rejected)?;
    let sig = String::from_utf8(get(format!("{ZIP_NAME}.minisig")).await?).context(Problem::Rejected)?;
    update::verify_package(&zip, &sha, &sig, RELEASE_PUBLIC_KEY, &version).context(Problem::Rejected)?;
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir)?;
    extract(&zip, &dir)?;
    if !dir.join(sys::EXE).exists() {
        bail!("the update has no Windowsill.exe");
    }
    std::fs::write(dir.join("verified"), &vs)?;
    log::info!("update {vs} staged in {}", dir.display());
    tidy(vec![], Some(vs.clone()));
    Ok(UpdateMsg::Ready { version: vs, notes })
}

fn extract(zip: &[u8], dir: &Path) -> Result<()> {
    let mut a = zip::ZipArchive::new(std::io::Cursor::new(zip))?;
    for i in 0..a.len() {
        let mut f = a.by_index(i)?;
        let Some(name) = f.enclosed_name() else { continue };
        let out = dir.join(name);
        if f.is_dir() {
            std::fs::create_dir_all(&out)?;
            continue;
        }
        if let Some(p) = out.parent() {
            std::fs::create_dir_all(p)?;
        }
        let mut w = std::fs::File::create(&out)?;
        std::io::copy(&mut f, &mut w)?;
    }
    Ok(())
}

fn files_in(dir: &Path) -> Vec<PathBuf> {
    let mut out = vec![];
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_file() && p.file_name().map(|n| n != "verified").unwrap_or(false) {
                out.push(p);
            }
        }
    }
    out
}

/// Licences that came as files of their own up to 1.0.2, and are in LICENSE now.
pub fn cleanup_licences() {
    for f in ["THIRD-PARTY.md", "mdi-license.txt"] {
        let _ = std::fs::remove_file(exe_dir().join(f));
    }
}

/// Removes files left by an earlier update (*.old next to the exe).
pub fn cleanup_old() {
    if let Ok(rd) = std::fs::read_dir(exe_dir()) {
        for e in rd.flatten() {
            let p = e.path();
            if p.extension().map(|x| x == "old").unwrap_or(false) {
                let _ = std::fs::remove_file(&p);
            }
        }
    }
}

/// Removes downloaded versions that are of no use any more. (On a thread of its own: each is large.)
/// `staged`: the one just downloaded, which stays, and only it.
pub fn tidy(bad: Vec<String>, staged: Option<String>) {
    std::thread::spawn(move || {
        let kept: Vec<String> = std::fs::read_dir(data_dir().join("update"))
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path().is_dir())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        let gone = match &staged {
            Some(s) => kept.into_iter().filter(|k| k != s && parse_version(k).is_some()).collect(),
            None => update::done_with(&current(), &kept, &bad),
        };
        for v in gone {
            match std::fs::remove_dir_all(staging_dir(&v)) {
                Ok(()) => log::info!("removed the downloaded files of {v}"),
                Err(e) => log::info!("cannot remove the downloaded files of {v}: {e}"),
            }
        }
    });
}

/// Swaps in the staged version and starts it. Returns Ok(true) when the new version reported a
/// good start (the caller then exits), Ok(false) when it was rolled back.
pub fn install(version: &str, extra_args: &[String]) -> Result<bool> {
    let dir = staging_dir(version);
    if !dir.join("verified").exists() {
        bail!("nothing staged for {version}");
    }
    let target = exe_dir();
    cleanup_old();
    let mut swapped: Vec<(PathBuf, Option<PathBuf>)> = vec![];
    let result = (|| -> Result<()> {
        for src in files_in(&dir) {
            let name = src.file_name().unwrap().to_owned();
            let dst = target.join(&name);
            let old = if dst.exists() {
                let mut o = dst.clone().into_os_string();
                o.push(".old");
                let o = PathBuf::from(o);
                std::fs::rename(&dst, &o).with_context(|| format!("cannot move {}", dst.display()))?;
                Some(o)
            } else {
                None
            };
            swapped.push((dst.clone(), old));
            std::fs::copy(&src, &dst).with_context(|| format!("cannot write {}", dst.display()))?;
        }
        Ok(())
    })();
    let rollback = |swapped: &[(PathBuf, Option<PathBuf>)]| {
        for (dst, old) in swapped.iter().rev() {
            let _ = std::fs::remove_file(dst);
            if let Some(o) = old {
                let _ = std::fs::rename(o, dst);
            }
        }
    };
    if let Err(e) = result {
        rollback(&swapped);
        return Err(e);
    }
    // start the new version and wait for its "started fine" signal
    let pid = std::process::id();
    let ev_name = wide(&format!("Local\\WindowsillUpdateOK-{pid}"));
    let ok = unsafe {
        let ev = CreateEventW(None, true, false, PCWSTR(ev_name.as_ptr()))?;
        let mut cmd = std::process::Command::new(target.join(sys::EXE));
        cmd.arg("--after-update").arg(pid.to_string());
        cmd.args(extra_args);
        let child = cmd.spawn();
        let ok = match child {
            Ok(mut child) => {
                let mut good = false;
                for _ in 0..300 {
                    if WaitForSingleObject(ev, 100) == WAIT_OBJECT_0 {
                        good = true;
                        break;
                    }
                    if let Ok(Some(_)) = child.try_wait() {
                        break;
                    }
                }
                if !good {
                    let _ = child.kill();
                }
                good
            }
            Err(e) => {
                log::warn!("cannot start the new version: {e}");
                false
            }
        };
        let _ = CloseHandle(ev);
        ok
    };
    if !ok {
        log::warn!("update to {version} did not start; rolling back");
        rollback(&swapped);
    }
    Ok(ok)
}

/// In the new process: tell the old one we started fine.
pub fn signal_started(old_pid: u32) {
    let name = wide(&format!("Local\\WindowsillUpdateOK-{old_pid}"));
    unsafe {
        if let Ok(ev) = OpenEventW(EVENT_MODIFY_STATE, false, PCWSTR(name.as_ptr())) {
            let _ = SetEvent(ev);
            let _ = CloseHandle(ev);
        }
    }
}
