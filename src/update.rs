//! Only trust the launcher's fixed public repository. No commands are taken from release metadata.
use crate::{
    app::confirm,
    design::{Theme, bold, caption, primary, section},
    platform,
    scan::{self, Worker},
};
use anyhow::{Context, Result, bail, ensure};
use reqwest::{blocking::Client, header::ACCEPT, redirect::Policy};
use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::TryRecvError,
    },
    time::{Duration, Instant},
};
use tempfile::NamedTempFile;

const API: &str = "https://api.github.com/repos/epicman482/EngineProjectLauncher/releases";
const PAGE: &str = "https://github.com/epicman482/EngineProjectLauncher/releases";
const FILE: &str = "EngineProjectLauncher.exe";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub static RESTART: AtomicBool = AtomicBool::new(false);

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}
#[derive(Deserialize, Debug, Clone)]
struct Asset {
    name: String,
    id: u64,
    size: u64,
    digest: Option<String>,
    state: String,
}
#[derive(Clone, Debug)]
pub struct Upgrade {
    version: Version,
    asset: Asset,
}
fn client() -> Result<Client> {
    Ok(Client::builder()
        .user_agent(concat!("EngineProjectLauncher/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(12))
        .timeout(Duration::from_secs(180))
        .https_only(true)
        .redirect(Policy::custom(|hop| {
            let host = hop.url().host_str().unwrap_or_default();
            if hop.previous().len() < 6
                && hop.url().scheme() == "https"
                && (host == "github.com"
                    || host == "api.github.com"
                    || host.ends_with(".githubusercontent.com"))
            {
                hop.follow()
            } else {
                hop.stop()
            }
        }))
        .build()?)
}
fn candidate(raw: &[u8]) -> Result<Option<Upgrade>> {
    let data: Release = serde_json::from_slice(raw)?;
    ensure!(
        !data.draft && !data.prerelease,
        "No stable release was found."
    );
    let version = Version::parse(data.tag_name.trim().trim_start_matches(['v', 'V']))
        .context("The latest tag must be a version such as v2.0.1.")?;
    if !version.pre.is_empty()
        || version.cmp_precedence(&Version::parse(VERSION)?) != std::cmp::Ordering::Greater
    {
        return Ok(None);
    }
    let asset = data
        .assets
        .into_iter()
        .find(|a| a.name.eq_ignore_ascii_case(FILE) && a.state == "uploaded")
        .context("The new release has no EngineProjectLauncher.exe attachment.")?;
    ensure!(
        asset.size > 0 && asset.size < 512 * 1024 * 1024,
        "Unexpected release asset size."
    );
    ensure!(
        asset
            .digest
            .as_deref()
            .and_then(|d| d.strip_prefix("sha256:"))
            .is_some_and(|s| s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit())),
        "The release lacks a valid GitHub SHA-256 digest."
    );
    Ok(Some(Upgrade { version, asset }))
}
pub fn latest() -> Result<Option<Upgrade>> {
    let response = client()?
        .get(format!("{API}/latest"))
        .header(ACCEPT, "application/vnd.github+json")
        .timeout(Duration::from_secs(20))
        .send()?
        .error_for_status()?;
    let mut json = Vec::new();
    response.take(2 * 1024 * 1024).read_to_end(&mut json)?;
    candidate(&json)
}
fn verify(size: u64, hash: Sha256, asset: &Asset) -> Result<()> {
    ensure!(size == asset.size, "Incomplete download.");
    let actual = format!("sha256:{:x}", hash.finalize());
    ensure!(
        asset.digest.as_deref() == Some(&actual),
        "SHA-256 mismatch. The download was discarded."
    );
    Ok(())
}
fn download(
    up: &Upgrade,
    flag: &AtomicBool,
    progress: &mut dyn FnMut(String),
) -> Result<NamedTempFile> {
    let exe = std::env::current_exe()?;
    let file = tempfile::Builder::new()
        .prefix(".epl-update-")
        .suffix(".exe")
        .tempfile_in(exe.parent().context("No installation folder")?)
        .context("The installation folder is not writable.")?;
    let bytes = client()?
        .get(format!("{API}/assets/{}", up.asset.id))
        .header(ACCEPT, "application/octet-stream")
        .send()?
        .error_for_status()?;
    stage_download(up, flag, progress, file, bytes)
}
fn stage_download(
    up: &Upgrade,
    flag: &AtomicBool,
    progress: &mut dyn FnMut(String),
    mut file: NamedTempFile,
    mut bytes: impl Read,
) -> Result<NamedTempFile> {
    let mut sum = Sha256::new();
    let mut size = 0u64;
    let mut buf = [0u8; 65536];
    let mut last = Instant::now();
    loop {
        ensure!(!flag.load(Ordering::Relaxed), "Download cancelled.");
        let n = bytes.read(&mut buf)?;
        if n == 0 {
            break;
        }
        size += n as u64;
        ensure!(size <= up.asset.size, "Unexpected download size.");
        sum.update(&buf[..n]);
        file.write_all(&buf[..n])?;
        if last.elapsed() >= Duration::from_millis(100) {
            progress(format!(
                "Downloading v{}   {}%",
                up.version,
                size * 100 / up.asset.size
            ));
            last = Instant::now()
        }
    }
    verify(size, sum, &up.asset)?;
    file.as_file().sync_all()?;
    // Windows needs the write handle closed to load the PE version resource.
    // Re-open without write sharing and recheck what is actually on disk.
    use std::os::windows::fs::OpenOptionsExt;
    use windows::Win32::Storage::FileSystem::{FILE_SHARE_DELETE, FILE_SHARE_READ};
    let path = file.into_temp_path();
    let mut reader = fs::File::options()
        .read(true)
        .share_mode((FILE_SHARE_READ | FILE_SHARE_DELETE).0)
        .open(&path)?;
    let mut disk_hash = Sha256::new();
    let length = std::io::copy(&mut reader, &mut disk_hash)?;
    verify(length, disk_hash, &up.asset)?;
    let file = NamedTempFile::from_parts(reader, path);
    ensure!(
        platform::file_version(file.path())
            == Some(format!(
                "{}.{}.{}.0",
                up.version.major, up.version.minor, up.version.patch
            )),
        "The executable version does not match the release tag."
    );
    Ok(file)
}
fn replace(current: &Path, stage: NamedTempFile) -> Result<PathBuf> {
    let backup = current.with_extension(format!("v{VERSION}.bak"));
    ensure!(
        !backup.try_exists()?,
        "A backup already exists at {}. Move it before updating.",
        backup.display()
    );
    fs::rename(current, &backup)
        .context("Could not back up the launcher. Check installation folder permissions.")?;
    if let Err(err) = stage.persist_noclobber(current) {
        if matches!(current.try_exists(), Ok(false)) && fs::rename(&backup, current).is_ok() {
            bail!("Installation failed. Your previous version was restored. {err}");
        }
        bail!(
            "Installation failed. Restore the previous executable from {}. {err}",
            backup.display()
        );
    }
    Ok(backup)
}
#[derive(Default)]
pub struct Updater {
    status: String,
    check: Option<Worker<Option<Upgrade>>>,
    offer: Option<Upgrade>,
    download: Option<Worker<NamedTempFile>>,
    ready: Option<NamedTempFile>,
}
impl Updater {
    pub fn poll(&mut self, ctx: &egui::Context) {
        if let Some(w) = &self.check {
            match w.rx.try_recv() {
                Err(TryRecvError::Empty) => return,
                Err(_) => self.status = "Update check stopped.".into(),
                Ok(Err(e)) => self.status = format!("Could not check releases. {e:#}"),
                Ok(Ok(None)) => self.status = format!("You're up to date. Installed v{VERSION}."),
                Ok(Ok(Some(up))) => {
                    self.status = format!(
                        "Version {} is available ({:.1} MB).",
                        up.version,
                        up.asset.size as f32 / 1e6
                    );
                    self.offer = Some(up);
                }
            }
            self.check = None;
            ctx.request_repaint();
        }
        if let Some(w) = &self.download {
            if let Some(msg) = w.status.try_iter().last() {
                self.status = msg
            }
            match w.rx.try_recv() {
                Err(TryRecvError::Empty) => return,
                Err(_) => self.status = "Download stopped.".into(),
                Ok(Err(e)) => self.status = format!("{e:#}"),
                Ok(Ok(_)) if w.cancelled() => self.status = "Download cancelled.".into(),
                Ok(Ok(file)) => {
                    self.status = "Download verified. Ready to restart.".into();
                    self.ready = Some(file)
                }
            }
            self.download = None;
            ctx.request_repaint();
        }
    }
    pub fn show(&mut self, ui: &mut egui::Ui, t: Theme, can_restart: bool) {
        section(ui, t, |ui| {
            ui.label(bold(format!("Engine Project Launcher  v{VERSION}"), 20.));
            ui.hyperlink_to("epicman482/EngineProjectLauncher releases", PAGE);
            caption(
                ui,
                t,
                "Check for stable Windows releases on GitHub. Your library stays in its current folder.",
            );
            if self.download.is_none()
                && self.check.is_none()
                && self.ready.is_none()
                && ui.add(primary("Check for updates", t.blue)).clicked()
            {
                self.status = "Checking GitHub…".into();
                self.offer = None;
                self.check = Some(scan::worker(ui.ctx(), |_, _| latest()));
            }
            if !self.status.is_empty() {
                ui.label(&self.status);
            }
            if let Some(w) = &self.download {
                if ui.button("Cancel download").clicked() {
                    w.stop()
                }
            } else if self.ready.is_some() {
                if !can_restart {
                    caption(ui, t, "Wait for the scan and library save to finish.")
                }
                if ui
                    .add_enabled(can_restart, primary("Install and restart", t.blue))
                    .clicked()
                    && confirm(
                        "Update the launcher?",
                        "Replace this Rust executable with the verified download and restart? The previous executable will be kept alongside it as a backup.",
                    )
                {
                    let stage = self.ready.take().unwrap();
                    let result = std::env::current_exe()
                        .map_err(anyhow::Error::from)
                        .and_then(|exe| replace(&exe, stage));
                    match result {
                        Ok(_) => {
                            RESTART.store(true, Ordering::SeqCst);
                            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                        Err(e) => self.status = format!("{e:#}"),
                    }
                }
                if ui.button("Discard download").clicked() {
                    self.ready = None;
                    self.status = "Download removed.".into()
                }
            } else if let Some(up) = self.offer.clone()
                && ui.button(format!("Download v{}", up.version)).clicked()
            {
                self.status = "Starting download…".into();
                self.download = Some(scan::worker(ui.ctx(), move |f, p| download(&up, f, p)));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn version_order_and_integrity() {
        let mut hash = Sha256::new();
        hash.update(b"test");
        let mut release =
            serde_json::json!({"tag_name":"V1.0.1","prerelease":false,"draft":false,"assets":[]});
        let parse = |r: &serde_json::Value| candidate(r.to_string().as_bytes());
        assert!(parse(&release).unwrap().is_none());
        release["tag_name"] = format!("v{VERSION}").into();
        assert!(parse(&release).unwrap().is_none());
        release["tag_name"] = "v2.0.10".into();
        assert!(parse(&release).is_err());
        release["assets"] = serde_json::json!([{"name":FILE,"state":"uploaded","id":23,"size":4,"digest":format!("sha256:{:x}",hash.clone().finalize())}]);
        let up = parse(&release).unwrap().unwrap();
        assert!(verify(4, hash.clone(), &up.asset).is_ok());
        assert!(verify(3, hash, &up.asset).is_err());
        assert!(verify(4, Sha256::new(), &up.asset).is_err());
    }
    #[test]
    fn replaces_only_the_test_binary() {
        let temp = tempfile::tempdir().unwrap();
        let current = temp.path().join("sample.exe");
        fs::write(&current, b"old").unwrap();
        let mut file = NamedTempFile::new_in(temp.path()).unwrap();
        file.write_all(b"new").unwrap();
        let backup = replace(&current, file).unwrap();
        assert_eq!(fs::read(&current).unwrap(), b"new");
        assert_eq!(fs::read(backup).unwrap(), b"old");
        assert!(replace(&current, NamedTempFile::new_in(temp.path()).unwrap()).is_err());
    }
    #[test]
    fn verify_real_windows_resource_and_download() {
        let source = fs::read(std::env::current_exe().unwrap()).unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let mut release = Upgrade {
            version: Version::parse(VERSION).unwrap(),
            asset: Asset {
                size: source.len() as u64,
                digest: Some(format!("sha256:{:x}", Sha256::digest(&source))),
                id: 1,
                name: FILE.into(),
                state: "uploaded".into(),
            },
        };
        let transfer = |up: &Upgrade, stop| {
            let file = tempfile::Builder::new()
                .suffix(".exe")
                .tempfile_in(tmp.path())
                .unwrap();
            stage_download(up, &AtomicBool::new(stop), &mut |_| {}, file, &source[..])
        };
        let verified = transfer(&release, false).unwrap();
        assert_eq!(
            fs::metadata(verified.path()).unwrap().len(),
            source.len() as u64
        );
        let destination = tmp.path().join("verified-test.exe");
        fs::write(&destination, b"previous").unwrap();
        let backup = replace(&destination, verified).unwrap();
        assert_eq!(fs::read(&backup).unwrap(), b"previous");
        assert_eq!(fs::read(&destination).unwrap(), source);
        assert!(transfer(&release, true).is_err());
        release.version.patch += 1;
        assert!(transfer(&release, false).is_err());
    }
    #[test]
    fn replace_a_running_copy() {
        // Run a second copy of this test binary in a disposable directory. Never rename
        // the actual test runner, launcher, or any file outside the fixture.
        let exe = std::env::current_exe().unwrap();
        if let Some(parent) = std::env::var_os("EPL_RUNNING_COPY_TEST") {
            let parent = PathBuf::from(parent);
            assert_eq!(exe.file_name().unwrap(), "running-copy-test.exe");
            assert_eq!(
                exe.parent().unwrap().canonicalize().unwrap(),
                parent.canonicalize().unwrap()
            );
            let mut file = NamedTempFile::new_in(&parent).unwrap();
            file.write_all(b"replacement fixture").unwrap();
            let backup = replace(&exe, file).unwrap();
            assert!(backup.is_file());
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let copy = tmp.path().join("running-copy-test.exe");
        fs::copy(&exe, &copy).unwrap();
        let output = std::process::Command::new(&copy)
            .args([
                "--exact",
                "update::tests::replace_a_running_copy",
                "--nocapture",
            ])
            .env("EPL_RUNNING_COPY_TEST", tmp.path())
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(fs::read(&copy).unwrap(), b"replacement fixture");
    }
    #[test]
    #[ignore = "Queries the public GitHub release API"]
    fn live_check() {
        println!("Latest upgrade: {:?}", latest().unwrap());
    }
}
