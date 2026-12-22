use crate::{model::*, scan::reparse};
use anyhow::{Context, Result, ensure};
use std::{
    collections::HashMap,
    fs,
    path::{Component, Path, PathBuf, Prefix},
    process::Command,
};
use windows::{
    Win32::{
        Storage::FileSystem::*,
        System::Com::*,
        UI::{Shell::*, WindowsAndMessaging::SW_SHOWNORMAL},
    },
    core::{HSTRING, PCWSTR, w},
};
use winreg::{HKCU, enums::KEY_SET_VALUE};
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const VALUE: &str = "EngineProjectLauncherRust";

pub fn animations_enabled() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{
        SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
    };
    let mut enabled = windows::Win32::Foundation::BOOL(1);
    // SPI_GETCLIENTAREAANIMATION writes a single BOOL. Honour Windows' Animation effects setting.
    unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some(std::ptr::from_mut(&mut enabled).cast()),
            Default::default(),
        )
        .is_err()
            || enabled.as_bool()
    }
}

pub fn startup() -> bool {
    HKCU.open_subkey(RUN)
        .and_then(|k| k.get_value::<String, _>(VALUE))
        .is_ok()
}
pub fn set_startup(on: bool) -> Result<()> {
    if on {
        let (k, _) = HKCU.create_subkey(RUN)?;
        k.set_value(
            VALUE,
            &format!("\"{}\"", std::env::current_exe()?.display()),
        )?;
    } else if startup() {
        HKCU.open_subkey_with_flags(RUN, KEY_SET_VALUE)?
            .delete_value(VALUE)?
    }
    Ok(())
}
pub fn drives() -> Vec<PathBuf> {
    // GetLogicalDrives returns one bit for each drive letter.
    let bits = unsafe { GetLogicalDrives() };
    (0..26)
        .filter(|i| bits & (1 << i) != 0)
        .map(|i| PathBuf::from(format!("{}:\\", (b'A' + i) as char)))
        .collect()
}
pub fn unreal_builds() -> HashMap<String, String> {
    let mut aliases = HashMap::new();
    if let Ok(k) = HKCU.open_subkey(r"Software\Epic Games\Unreal Engine\Builds") {
        for (id, _) in k.enum_values().flatten() {
            if let Ok(path) = k.get_value::<String, _>(&id) {
                aliases.insert(key(&path), id);
            }
        }
    }
    aliases
}
pub fn file_version(path: &Path) -> Option<String> {
    let wide = HSTRING::from(path.as_os_str());
    // VerQueryValue returns a pointer into the caller-owned version block.
    unsafe {
        let len = GetFileVersionInfoSizeW(&wide, None);
        if len == 0 || len > 16 * 1024 * 1024 {
            return None;
        }
        let mut buf = vec![0u32; (len as usize).div_ceil(4)];
        GetFileVersionInfoW(&wide, 0, len, buf.as_mut_ptr().cast()).ok()?;
        let mut ptr = std::ptr::null_mut();
        let mut size = 0;
        if !VerQueryValueW(buf.as_ptr().cast(), w!("\\"), &mut ptr, &mut size).as_bool()
            || ptr.is_null()
            || (size as usize) < size_of::<VS_FIXEDFILEINFO>()
        {
            return None;
        }
        let v = ptr.cast::<VS_FIXEDFILEINFO>().read_unaligned();
        let (a, b) = if v.dwProductVersionMS != 0 {
            (v.dwProductVersionMS, v.dwProductVersionLS)
        } else {
            (v.dwFileVersionMS, v.dwFileVersionLS)
        };
        Some(format!(
            "{}.{}.{}.{}",
            a >> 16,
            a & 65535,
            b >> 16,
            b & 65535
        ))
    }
}
fn open(path: &Path) -> Result<()> {
    ensure!(
        path.is_absolute() && path.exists(),
        "This path is missing. Reconnect the drive or rescan."
    );
    let target = HSTRING::from(path.as_os_str());
    let outcome = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            &target,
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    ensure!(
        outcome.0 as isize > 32,
        "Windows could not open {}. Check the default application.",
        path.display()
    );
    Ok(())
}
pub fn browse(path: &Path) -> Result<()> {
    ensure!(path.is_dir(), "Folder unavailable");
    open(path)
}
fn valid_document(lib: &Catalog, p: &Item) -> Result<()> {
    ensure!(
        p.path().is_absolute() && !p.full_path.contains('\0'),
        "Invalid project path."
    );
    if p.owning_plugin_id == UNITY {
        ensure!(
            p.path()
                .join("ProjectSettings/ProjectVersion.txt")
                .is_file(),
            "Unity project metadata is missing."
        );
        return Ok(());
    }
    let ext = if p.owning_plugin_id == UE {
        "uproject"
    } else {
        let plugin = lib
            .plugins
            .iter()
            .find(|t| t.plugin_id == p.owning_plugin_id)
            .context("Plugin missing")?;
        plugin.validate()?;
        plugin.target_extension.trim_start_matches('.')
    };
    ensure!(
        p.path().is_file()
            && p.path()
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case(ext)),
        "The project is missing or has changed type."
    );
    Ok(())
}
pub fn launch(lib: &Catalog, item: &Item, engine: bool) -> Result<()> {
    if !engine {
        valid_document(lib, item)?;
    }
    let editor = if engine {
        Some(item)
    } else {
        item.linked.and_then(|i| lib.engines.get(i))
    };
    if let Some(e) = editor {
        let exe =
            exe_path(lib, e).context("No matching editor found. Rescan your installation.")?;
        ensure!(
            exe.is_absolute() && exe.is_file(),
            "Editor unavailable at {}",
            exe.display()
        );
        let mut cmd = Command::new(exe);
        if !engine {
            if item.owning_plugin_id == UNITY {
                cmd.arg("-projectPath");
            }
            cmd.arg(item.path());
        }
        cmd.spawn()?;
        Ok(())
    } else {
        ensure!(
            item.owning_plugin_id != UNITY && item.editor_choice.is_empty(),
            "Link an installed editor before launching."
        );
        open(item.path())
    }
}
pub fn recycle_target(lib: &Catalog, index: usize, cache: &Path) -> Result<PathBuf> {
    let p = lib
        .projects
        .get(index)
        .context("Project no longer in library")?;
    valid_document(lib, p)?;
    let path = match p.owning_plugin_id.as_str() {
        UE => {
            let dir = p.path().parent().context("Missing project folder")?;
            ensure!(
                dir == p.folder()
                    && (dir.join("Config").is_dir()
                        || dir.join("Content").is_dir()
                        || dir.join("Source").is_dir()),
                "Cannot verify a dedicated Unreal project folder."
            );
            for f in fs::read_dir(dir)? {
                let other = f?.path();
                ensure!(
                    !other
                        .extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case("uproject"))
                        || key(&text(&other)) == key(&p.full_path),
                    "Multiple projects share this folder."
                );
            }
            dir
        }
        UNITY => {
            ensure!(
                p.path() == p.folder() && p.path().join("Assets").is_dir(),
                "Cannot verify this Unity folder."
            );
            p.path()
        }
        _ => p.path(),
    };
    ensure!(
        matches!(path.components().next(),Some(Component::Prefix(v)) if matches!(v.kind(),Prefix::Disk(_)))
            && path.components().count() >= 4
            && !path.components().any(|c| c == Component::ParentDir),
        "Only project paths below a local parent folder can be recycled."
    );
    let root = path.ancestors().last().unwrap();
    ensure!(
        unsafe { GetDriveTypeW(&HSTRING::from(root.as_os_str())) } == 3,
        "Only fixed local drives are supported for recycling."
    );
    for ancestor in path.ancestors() {
        ensure!(
            !reparse(&ancestor.symlink_metadata()?),
            "Recycling through links or junctions is disabled."
        );
    }
    let target = text(path);
    let app = std::env::current_exe()?;
    ensure!(
        !inside(&text(cache), &target) && !inside(&text(&app), &target),
        "The launcher or library is inside this folder."
    );
    for k in [
        "SystemRoot",
        "ProgramFiles",
        "ProgramFiles(x86)",
        "ProgramData",
        "APPDATA",
        "LOCALAPPDATA",
        "USERPROFILE",
    ] {
        if let Ok(v) = std::env::var(k) {
            ensure!(
                !inside(&v, &target) && (k == "USERPROFILE" || !inside(&target, &v)),
                "Protected system or user folder."
            );
            if k == "USERPROFILE" && path.is_dir() {
                ensure!(
                    path.parent() != Some(Path::new(&v)),
                    "Cannot recycle a top-level profile folder."
                );
            }
        }
    }
    ensure!(
        !lib.projects
            .iter()
            .enumerate()
            .any(|(i, o)| i != index && inside(&o.full_path, &target))
            && !lib.engines.iter().any(|e| inside(&e.full_path, &target)),
        "Another project or engine shares this location."
    );
    Ok(path.to_owned())
}
pub fn recycle(path: &Path) -> Result<()> {
    // Ask the Windows shell to recycle, retaining its warning if recycling isn't possible.
    // No permanent deletion fallback. COM interfaces are dropped before uninitialization.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let result = (|| -> Result<()> {
            let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_INPROC_SERVER)?;
            op.SetOperationFlags(FOFX_RECYCLEONDELETE | FOFX_ADDUNDORECORD | FOF_WANTNUKEWARNING)?;
            let item: IShellItem =
                SHCreateItemFromParsingName(&HSTRING::from(path.as_os_str()), None)?;
            op.DeleteItem(&item, None)?;
            op.PerformOperations()?;
            ensure!(
                !op.GetAnyOperationsAborted()?.as_bool() && !path.try_exists()?,
                "Windows cancelled or could not recycle the project."
            );
            Ok(())
        })();
        CoUninitialize();
        result
    }
}
