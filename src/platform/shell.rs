//! Windows Shell operations run to completion on background threads. No COM
//! object or native image handle crosses a thread boundary.
use std::{
    path::{Path, PathBuf},
    ptr::null_mut,
};

use crate::search::{Application, Target};
use windows::{
    Win32::{
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
            CoTaskMemFree, CoUninitialize, IPersistFile, STGM_READ,
        },
        UI::{Shell::*, WindowsAndMessaging::SW_SHOWNORMAL},
    },
    core::{GUID, HSTRING, Interface, PCWSTR, PWSTR, Result, w},
};

pub(super) struct Apartment;
impl Apartment {
    pub fn enter() -> Result<Self> {
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        }
        Ok(Self)
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}

// Shell name and known-folder APIs return caller-owned CoTaskMem strings.
unsafe fn take_string(text: PWSTR) -> String {
    unsafe {
        let result = String::from_utf16_lossy(text.as_wide());
        CoTaskMemFree(Some(text.0.cast()));
        result
    }
}

pub(super) fn known_folder(id: &GUID) -> Option<PathBuf> {
    unsafe { Some(take_string(SHGetKnownFolderPath(id, KF_FLAG_DONT_VERIFY, None).ok()?).into()) }
}

#[derive(Hash, PartialEq, Eq)]
pub(super) struct Shortcut {
    pub destination: PathBuf,
    pub arguments: String,
    pub directory: PathBuf,
}

pub(super) fn shortcut(path: &Path, args: &mut Vec<u16>) -> Option<Shortcut> {
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        link.cast::<IPersistFile>()
            .ok()?
            .Load(&HSTRING::from(path.as_os_str()), STGM_READ)
            .ok()?;
        let mut buffer = [0u16; 1024];
        // Never call Resolve: indexing must not repair a link or prompt the user.
        link.GetPath(&mut buffer, null_mut(), 0).ok()?;
        let end = buffer.iter().position(|&c| c == 0)?;
        if end == 0 {
            return None;
        }
        let destination = PathBuf::from(String::from_utf16_lossy(&buffer[..end]));
        // Reuse the full command-line buffer across the directory scan.
        args.resize(32768, 0);
        args[0] = 0;
        link.GetArguments(args).ok()?;
        let arguments = String::from_utf16_lossy(&args[..args.iter().position(|&c| c == 0)?]);
        buffer.fill(0);
        link.GetWorkingDirectory(&mut buffer).ok()?;
        let directory = PathBuf::from(String::from_utf16_lossy(
            &buffer[..buffer.iter().position(|&c| c == 0)?],
        ));
        Some(Shortcut {
            destination,
            arguments,
            directory,
        })
    }
}

pub(super) fn apps_folder() -> Vec<(String, String)> {
    let mut apps = Vec::new();
    // Preserve entries already returned if a Shell extension fails partway.
    let _ = enumerate_apps(&mut apps);
    apps
}

fn enumerate_apps(apps: &mut Vec<(String, String)>) -> Result<()> {
    let _com = Apartment::enter()?;
    unsafe {
        let folder: IShellItem = SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)?;
        let items: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
        loop {
            let mut next = [None];
            items.Next(&mut next, None)?;
            let Some(item) = next[0].take() else { break };
            let Ok(name) = item.GetDisplayName(SIGDN_NORMALDISPLAY) else {
                continue;
            };
            let name = take_string(name);
            let Ok(id) = item.GetDisplayName(SIGDN_PARENTRELATIVEPARSING) else {
                continue;
            };
            let id = take_string(id);
            if !name.is_empty() && !id.is_empty() {
                apps.push((name, id));
            }
        }
    }
    Ok(())
}

pub(super) fn parsing_name(target: &Target) -> HSTRING {
    match target {
        Target::File(path) => HSTRING::from(path.as_os_str()),
        Target::AppsFolder(id) => HSTRING::from(format!(r"shell:AppsFolder\{id}")),
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Action {
    Open,
    Reveal,
    Elevate,
}

pub fn launch(app: &Application, action: Action) -> std::result::Result<(), String> {
    let _com = Apartment::enter().map_err(|e| e.to_string())?;
    let mut target = parsing_name(&app.target);
    if action == Action::Reveal {
        if let Some(file) = &app.resolved {
            target = HSTRING::from(file.as_os_str());
        } else if matches!(app.target, Target::AppsFolder(_)) {
            target = HSTRING::from("shell:AppsFolder");
        }
    }
    if action == Action::Elevate
        && !matches!(&app.target,Target::File(path) if path.extension().is_some_and(|e|e.eq_ignore_ascii_case("lnk") || e.eq_ignore_ascii_case("exe")))
    {
        return Err("This application does not support running as administrator.".into());
    }
    // The original file or app ID comes exclusively from the index. Never
    // construct command lines or pass arbitrary query text to the shell.
    unsafe {
        let mut info = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_FLAG_NO_UI | SEE_MASK_NOASYNC,
            lpVerb: if action == Action::Elevate {
                w!("runas")
            } else {
                PCWSTR::null()
            },
            lpFile: PCWSTR(target.as_ptr()),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        let mut pidl = null_mut();
        let result = if matches!(app.target, Target::AppsFolder(_)) || action == Action::Reveal {
            SHParseDisplayName(&target, None, &mut pidl, 0, None).map_err(|e| e.to_string())?;
            if action == Action::Reveal && matches!(app.target, Target::File(_)) {
                SHOpenFolderAndSelectItems(pidl, None, 0)
            } else {
                info.fMask |= SEE_MASK_IDLIST;
                info.lpIDList = pidl.cast();
                info.lpFile = PCWSTR::null();
                ShellExecuteExW(&mut info)
            }
        } else {
            ShellExecuteExW(&mut info)
        };
        CoTaskMemFree(Some(pidl.cast()));
        result.map_err(|e| format!("Could not open {}. {}", app.name, e.message()))
    }
}
