//! Enumerate bounded Windows application sources, without traversing a drive.
use super::shell::{self, known_folder};
use crate::search::{Application, Target};
use serde::Deserialize;
use std::{
    collections::{HashMap, HashSet},
    fs,
    os::windows::fs::MetadataExt,
    path::{Component, Path, PathBuf, Prefix},
};
use windows::{
    Win32::{
        Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT,
        System::{Environment::ExpandEnvironmentStringsW, Registry::KEY_WOW64_32KEY},
        UI::Shell::*,
    },
    core::{HSTRING, PWSTR},
};
use windows_registry::{CLASSES_ROOT, CURRENT_USER, Key, LOCAL_MACHINE};

#[derive(Deserialize, Default)]
#[serde(default)]
struct Config {
    indexed_directories: Vec<String>,
    excluded_directories: Vec<String>,
}

impl Config {
    fn read() -> Result<Self, String> {
        let Some(root) = known_folder(&FOLDERID_RoamingAppData) else {
            return Ok(Self::default());
        };
        match fs::read_to_string(root.join("Veltro/config.toml")) {
            Ok(text) => {
                toml::from_str(&text).map_err(|e| format!("Invalid Veltro config.toml. {e}"))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(format!("Could not read Veltro config.toml. {e}")),
        }
    }
}

fn expand(s: &str) -> PathBuf {
    let s = s.trim().trim_matches('"');
    if !s.contains('%') {
        return s.into();
    }
    let input = HSTRING::from(s);
    unsafe {
        let n = ExpandEnvironmentStringsW(&input, None);
        let mut buf = vec![0; n as usize];
        if n > 0 && ExpandEnvironmentStringsW(&input, Some(&mut buf)) == n {
            return PathBuf::from(String::from_utf16_lossy(&buf[..n as usize - 1]));
        }
    }
    s.into()
}

fn key(path: &Path) -> String {
    let value = path.to_string_lossy().to_lowercase();
    if value.contains('/') {
        value.replace('/', r"\")
    } else {
        value
    }
}
fn stem(path: &Path) -> String {
    path.file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}
fn has_extension(path: &Path, extension: &str) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case(extension))
}

fn missing_executable(path: &Path) -> bool {
    // Do not probe network targets. An access error does not prove the app
    // is missing, and Windows can also launch links without a filesystem path.
    matches!(path.components().next(),Some(Component::Prefix(prefix)) if matches!(prefix.kind(),Prefix::Disk(_)))
        && path.is_absolute()
        && has_extension(path, "exe")
        && matches!(path.try_exists(), Ok(false))
}

#[derive(Default)]
struct Catalog {
    apps: Vec<Application>,
    link_args: Vec<u16>,
    excluded: Vec<PathBuf>,
    files: HashSet<String>,
    links: HashSet<(String, shell::Shortcut)>,
    executables: HashMap<String, usize>,
    names: HashSet<String>,
}

impl Catalog {
    fn excluded(&self, path: &Path) -> bool {
        if self.excluded.is_empty() {
            return false;
        }
        let path = key(path);
        self.excluded
            .iter()
            .any(|dir| Path::new(&path).starts_with(dir))
    }

    fn scan(&mut self, root: PathBuf, recursive: bool) {
        if !root.is_absolute()
            || root.parent().is_none()
            || root.components().any(|c| c == Component::ParentDir)
        {
            return;
        }
        let mut dirs = vec![root];
        while let Some(dir) = dirs.pop() {
            if self.excluded(&dir) {
                continue;
            }
            let Ok(files) = fs::read_dir(dir) else {
                continue;
            };
            for file in files.flatten() {
                let Ok(meta) = file.metadata() else { continue };
                let path = file.path();
                if meta.is_dir() {
                    if recursive && meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0 {
                        dirs.push(path);
                    }
                    continue;
                }
                let Some(ext) = path.extension() else {
                    continue;
                };
                if ext.eq_ignore_ascii_case("exe") {
                    self.executable(path, None);
                } else if ["lnk", "appref-ms", "url"]
                    .iter()
                    .any(|name| ext.eq_ignore_ascii_case(name))
                {
                    self.shortcut(path);
                }
            }
        }
    }

    fn shortcut(&mut self, path: PathBuf) {
        if !self.files.insert(key(&path)) {
            return;
        }
        let name = stem(&path);
        let mut resolved = None;
        let mut aliases = Vec::new();
        if has_extension(&path, "lnk")
            && let Some(mut link) = shell::shortcut(&path, &mut self.link_args)
        {
            let dest = &link.destination;
            if self.excluded(dest) || missing_executable(dest) {
                self.names.insert(name.to_lowercase());
                return;
            }
            // Chrome records where a shortcut came from. Ignore that field
            // only for deduplication. The original .lnk is still launched.
            if link.arguments.starts_with("--source-shortcut-location=")
                && link.arguments.split_whitespace().count() == 1
            {
                link.arguments.clear();
            }
            // A profile or a launcher helper may use another app as its host.
            // Only plain shortcuts should inherit the host executable's aliases.
            if has_extension(dest, "exe") && link.arguments.is_empty() {
                aliases.push(stem(dest));
                self.executables.entry(key(dest)).or_insert(self.apps.len());
            }
            resolved = Some(dest.clone());
            if !self.links.insert((name.to_lowercase(), link)) {
                return;
            }
        }
        self.names.insert(name.to_lowercase());
        self.apps.push(Application {
            name,
            aliases,
            resolved,
            target: Target::File(path),
        });
    }

    fn executable(&mut self, path: PathBuf, alias: Option<String>) {
        if !path.is_absolute() || !has_extension(&path, "exe") || self.excluded(&path) {
            return;
        }
        let id = key(&path);
        // App Paths sometimes points into a versioned Store package. Windows
        // must activate the package via AppsFolder, not its implementation exe.
        if let Some((_, suffix)) = id.split_once(r"\windowsapps\") {
            let name = stem(&path).to_lowercase();
            if let Some((folder, _)) = suffix.split_once('\\') {
                if let Some((package, _)) = folder.split_once('_')
                    && let Some(app) = self.package(package)
                {
                    app.aliases.push(name);
                    if let Some(alias) = alias {
                        app.aliases.push(alias);
                    }
                    return;
                }
            } else if self.apps.iter().any(|app| {
                app.name.eq_ignore_ascii_case(&name)
                    || app.aliases.iter().any(|a| a.eq_ignore_ascii_case(&name))
            }) {
                return;
            }
        }
        if let Some(&i) = self.executables.get(&id) {
            if let Some(alias) = alias {
                self.apps[i].aliases.push(alias);
            }
            return;
        }
        if !path.is_file() {
            return;
        }
        let name = stem(&path);
        self.executables.insert(id, self.apps.len());
        self.names.insert(name.to_lowercase());
        self.apps.push(Application {
            name,
            aliases: alias.into_iter().collect(),
            resolved: None,
            target: Target::File(path),
        });
    }

    fn package(&mut self, package: &str) -> Option<&mut Application> {
        self.apps.iter_mut().find(|app| {
            let Target::AppsFolder(id) = &app.target else {
                return false;
            };
            id.split_once('_')
                .is_some_and(|(base, _)| base.eq_ignore_ascii_case(package))
        })
    }

    fn add_shell_apps(&mut self, items: Vec<(String, String)>) {
        let mut ids = HashSet::new();
        for (name, id) in items {
            if !ids.insert(id.to_lowercase()) {
                continue;
            }
            if !self.names.insert(name.to_lowercase()) && !id.contains('!') {
                continue;
            }
            self.apps.push(Application {
                name,
                target: Target::AppsFolder(id),
                aliases: Vec::new(),
                resolved: None,
            });
        }
    }

    fn registry(&mut self, root: &Key, view: u32) {
        let open = |path: &str| root.options().read().access(view).open(path);
        if let Ok(paths) = open(r"Software\Microsoft\Windows\CurrentVersion\App Paths")
            && let Ok(keys) = paths.keys()
        {
            for k in keys {
                if let Ok(path) = paths.open(&k).and_then(|k| k.get_string("")) {
                    self.executable(expand(&path), Some(stem(Path::new(&k))));
                }
            }
        }
        let Ok(registered) = open(r"Software\RegisteredApplications") else {
            return;
        };
        let Ok(values) = registered.values() else {
            return;
        };
        for (name, value) in values {
            let Ok(capabilities) = String::try_from(value) else {
                continue;
            };
            let Ok(caps) = open(&capabilities) else {
                continue;
            };
            // Resolve a registered ProgID through the shell. Never parse or
            // execute a registry command string.
            for group in ["FileAssociations", "URLAssociations"] {
                let Ok(associations) = caps.open(group) else {
                    continue;
                };
                let Ok(values) = associations.values() else {
                    continue;
                };
                if let Some(exe) = values
                    .filter_map(|(_, v)| String::try_from(v).ok())
                    .find_map(|prog| associated_exe(&prog, ASSOCF_INIT_FIXED_PROGID))
                {
                    self.executable(exe, Some(name.clone()));
                    break;
                }
            }
        }
    }

    fn registered_executables(&mut self) {
        let Ok(apps) = CLASSES_ROOT.open("Applications") else {
            return;
        };
        let Ok(keys) = apps.keys() else { return };
        for name in keys {
            if !has_extension(Path::new(&name), "exe") {
                continue;
            }
            let Ok(key) = apps.open(&name) else { continue };
            if key.get_type("NoOpenWith").is_ok()
                || key.get_type("NoStartPage").is_ok()
                || key.open(r"shell\open\command").is_err()
            {
                continue;
            }
            if let Some(path) = associated_exe(&name, ASSOCF_INIT_BYEXENAME)
                && path
                    .file_name()
                    .is_some_and(|file| file.eq_ignore_ascii_case(&name))
            {
                self.executable(path, None);
            }
        }
    }
}

fn associated_exe(prog: &str, flags: ASSOCF) -> Option<PathBuf> {
    if prog.starts_with("AppX") {
        return None;
    }
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    unsafe {
        AssocQueryStringW(
            flags,
            ASSOCSTR_EXECUTABLE,
            &HSTRING::from(prog),
            None,
            Some(PWSTR(buf.as_mut_ptr())),
            &mut len,
        )
        .ok()
        .ok()?;
    }
    let end = buf.iter().position(|&n| n == 0)?;
    let path = PathBuf::from(String::from_utf16_lossy(&buf[..end]));
    (path.is_absolute() && has_extension(&path, "exe")).then_some(path)
}

pub fn discover() -> Result<Vec<Application>, String> {
    let _com = shell::Apartment::enter().map_err(|e| e.to_string())?;
    let config = Config::read()?;
    let mut catalog = Catalog {
        excluded: config
            .excluded_directories
            .iter()
            .map(|s| PathBuf::from(key(&expand(s))))
            .filter(|p| p.is_absolute())
            .collect(),
        ..Default::default()
    };
    // Enumerate the Apps folder while scanning shortcuts. Keep Shell objects
    // on their own COM thread and merge only strings, after shortcut names win.
    let shell_apps = std::thread::scope(|scope| {
        let task = std::thread::Builder::new().spawn_scoped(scope, shell::apps_folder);
        for (folder, recursive) in [
            (FOLDERID_StartMenu, true),
            (FOLDERID_CommonStartMenu, true),
            (FOLDERID_Desktop, false),
            (FOLDERID_PublicDesktop, false),
        ] {
            if let Some(path) = known_folder(&folder) {
                catalog.scan(path, recursive);
            }
        }
        for path in config.indexed_directories {
            catalog.scan(expand(&path), true);
        }
        match task {
            Ok(handle) => handle.join().unwrap_or_default(),
            Err(_) => shell::apps_folder(),
        }
    });
    catalog.add_shell_apps(shell_apps);
    for (i, app) in catalog.apps.iter_mut().enumerate() {
        match app.name.as_str() {
            "Terminal" | "Windows Terminal" => {
                app.aliases.extend(["wt".into(), "Windows Terminal".into()])
            }
            "File Explorer" => {
                app.aliases.push("explorer".into());
                catalog
                    .executables
                    .insert(key(&expand(r"%WINDIR%\explorer.exe")), i);
            }
            "Calculator" => app.aliases.push("calc".into()),
            "Notepad" => app.aliases.push("np".into()),
            "Windows PowerShell" => app.aliases.push("ps".into()),
            _ => {}
        }
    }
    for root in [CURRENT_USER, LOCAL_MACHINE] {
        for view in [0, KEY_WOW64_32KEY.0] {
            catalog.registry(root, view);
        }
    }
    catalog.registered_executables();
    if let Some(root) = known_folder(&FOLDERID_LocalAppData) {
        catalog.scan(root.join(r"Microsoft\WindowsApps"), false);
    }
    Ok(catalog.apps)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shortcut_identity_includes_arguments_and_working_directory() {
        use windows::{
            Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistFile},
            core::Interface,
        };
        let _com = shell::Apartment::enter().unwrap();
        let root = std::env::temp_dir().join(format!("veltro-links-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let exe = std::env::current_exe().unwrap();
        let mut catalog = Catalog::default();
        for (n, arg) in ["profile-a", "profile-b", "profile-a", "profile-a"]
            .iter()
            .enumerate()
        {
            let folder = root.join(n.to_string());
            fs::create_dir(&folder).unwrap();
            let path = folder.join("Editor.lnk");
            let directory = if n == 3 { &folder } else { &root };
            unsafe {
                let link: IShellLinkW =
                    CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
                link.SetPath(&HSTRING::from(exe.as_os_str())).unwrap();
                link.SetArguments(&HSTRING::from(*arg)).unwrap();
                link.SetWorkingDirectory(&HSTRING::from(directory.as_os_str()))
                    .unwrap();
                link.cast::<IPersistFile>()
                    .unwrap()
                    .Save(&HSTRING::from(path.as_os_str()), true)
                    .unwrap();
            }
            catalog.shortcut(path);
        }
        fs::remove_dir_all(&root).unwrap();
        assert_eq!(catalog.apps.len(), 3);
        assert_eq!(
            catalog.apps[0].target,
            Target::File(root.join("0/Editor.lnk"))
        );
    }
    #[test]
    fn limits_scans_and_preserves_distinct_links() {
        let mut catalog = Catalog::default();
        catalog.scan(PathBuf::from(r"C:\"), true);
        assert!(catalog.apps.is_empty());
        catalog.shortcut(r"C:\Menu\Profile A.url".into());
        catalog.shortcut(r"c:\menu\profile a.url".into());
        catalog.shortcut(r"C:\Menu\Profile B.url".into());
        assert_eq!(catalog.apps.len(), 2);
        assert_eq!(catalog.apps[0].description(), r"C:\Menu\Profile A.url");
        assert!(has_extension(Path::new("Example.ExE"), "exe"));
        assert_eq!(key(Path::new("C:/Foo/EXAMPLE.lNk")), r"c:\foo\example.lnk");
    }

    #[test]
    fn exclusions_use_path_components() {
        let catalog = Catalog {
            excluded: vec![r"c:\tools".into()],
            ..Default::default()
        };
        assert!(catalog.excluded(Path::new("C:/Tools/Private")));
        assert!(!catalog.excluded(Path::new("C:/ToolsPlus")));
    }

    #[test]
    fn skip_only_known_missing_local_executables() {
        let missing =
            std::env::temp_dir().join(format!("veltro-missing-{}.exe", std::process::id()));
        assert!(missing_executable(&missing));
        assert!(!missing_executable(&std::env::current_exe().unwrap()));
        assert!(!missing_executable(Path::new(
            r"\\server\share\offline.exe"
        )));
        assert!(!missing_executable(Path::new("relative.exe")));
    }

    #[test]
    #[ignore = "requires an interactive Windows installation"]
    fn installed_apps() {
        use crate::search::Index;
        let start = std::time::Instant::now();
        let apps = discover().unwrap();
        let packaged = apps
            .iter()
            .filter(|a| matches!(&a.target, Target::AppsFolder(id) if id.contains('!')))
            .count();
        let shell = apps
            .iter()
            .filter(|a| matches!(a.target, Target::AppsFolder(_)))
            .count();
        let shortcuts = apps
            .iter()
            .filter(|a| matches!(&a.target,Target::File(p) if has_extension(p,"lnk")))
            .count();
        eprintln!(
            "{} apps, {shortcuts} links, {shell} shell apps ({packaged} packaged) in {:?}",
            apps.len(),
            start.elapsed()
        );
        assert!(!apps.is_empty());
        let mut index = Index::new(apps);
        let loader = super::super::IconLoader::new(32).unwrap();
        for q in [
            "vsc",
            "chr",
            "wt",
            "np",
            "ps",
            "notepad",
            "calc",
            "terminal",
            "explorer",
            "cmd",
            "chrome",
            "word",
            "settings",
            "Character Map",
            "Calculator",
        ] {
            index.search(q);
            let mut hits = Vec::new();
            index.page(0, 4, &mut hits);
            eprintln!(
                "{q}: {:?}",
                hits.iter()
                    .take(4)
                    .map(|h| &index.app(h.id).name)
                    .collect::<Vec<_>>()
            );
            if let Some(hit) = hits.first() {
                let a = index.app(hit.id);
                eprintln!(
                    "top {:?} icon {}",
                    a.target,
                    loader.load(&a.target).is_some()
                );
            }
        }
    }
}
