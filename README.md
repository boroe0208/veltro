# WinLaunch

Open Windows apps from the keyboard. Press **Alt+Space**, type a few letters like `vsc` for Visual Studio Code, and press **Enter**.

![WinLaunch on Windows showing Terminal selected after typing “terminal”, with the Alt and Space shortcut above the search box](assets/winlaunch.png)

**[Build for Windows](#get-started)** · [Compare with Flow Launcher](#winlaunch-vs-flow-launcher) · [Keyboard shortcuts](#keyboard-shortcuts) · [Source on GitHub](https://github.com/boroe0208/winlaunch)

WinLaunch searches desktop apps, Microsoft Store apps, and portable tools in one window. It builds a local index in the background and matches names, initials, and executable aliases in memory. Queries stay on your PC. There’s no telemetry, and typing into the search bar never runs a shell command.

## WinLaunch vs Flow Launcher

Choose **WinLaunch** if you want a dedicated app picker and are comfortable building it from source. Choose **Flow Launcher** if you also want to find documents, search the web, or add plugins from the same search bar.

| Feature | WinLaunch | Flow Launcher |
| --- | --- | --- |
| Open the launcher | Alt+Space, with Ctrl+Alt+Space as a fallback | Alt+Space by default, customizable |
| Find applications | Fuzzy search by name, initials or alias | Application search with fuzzy matching |
| Find files and folders | Searches app entries in indexed folders only | File and content search via Windows Search or Everything |
| Other lookups | Application launching only | Calculator, web search, bookmarks and system commands |
| Customization | Four themes, compact rows, visible result limit and folder rules | Settings UI, themes and a plugin store |
| Windows interface | Rust, GPUI and Direct3D 11 | C#, .NET and WPF |
| Getting started | Build from source | Installer, portable ZIP or package manager |

Flow Launcher features are based on its [official feature overview](https://www.flowlauncher.com/), [installation guide](https://github.com/Flow-Launcher/Flow.Launcher/blob/v2.1.4/README.md) and [Windows project file](https://github.com/Flow-Launcher/Flow.Launcher/blob/v2.1.4/Flow.Launcher/Flow.Launcher.csproj).

**Trying both?** Start Flow Launcher first if you want it to keep Alt+Space. WinLaunch will show a notice and use **Ctrl+Alt+Space** for that session. If both shortcuts are taken, WinLaunch reports the conflict and exits. Restart WinLaunch to try Alt+Space again.

## Get started

WinLaunch targets **Windows 10 and 11 x64**. This early version builds from source. You’ll need stable Rust with the `x86_64-pc-windows-msvc` toolchain, Visual Studio C++ Build Tools and a Windows SDK.

[Download the source ZIP](https://github.com/boroe0208/winlaunch/archive/refs/heads/main.zip) and extract it, or clone the repository. In a Developer PowerShell window, open the folder containing `Cargo.toml` and run the following commands.

```powershell
cargo build --release --locked
.\target\release\winlaunch.exe
```

WinLaunch starts hidden. Press **Alt+Space** and try `wt` for Windows Terminal, `np` for Notepad or `chr` for Chrome if installed. Use the arrow keys to move through the matches. By default the window shows up to seven at a time. Press **Enter** to open an app or **Esc** to dismiss the window.

## Keyboard shortcuts

| Key | Action |
| --- | --- |
| Alt+Space | Show or hide WinLaunch |
| Ctrl+Comma | Open appearance settings |
| Esc | Clear the query and hide the window |
| ↑ / ↓ | Select the previous or next match |
| Tab | Complete the selected name |
| Enter or click | Open the selected app |
| Ctrl+Enter | Reveal the file in Explorer or open the Windows Apps folder for a Shell entry |
| Ctrl+Shift+Enter | Request administrator privileges for a desktop shortcut or executable |
| Ctrl+R | Reload folder settings and refresh the index |
| Ctrl+A / C / X / V | Select all, copy, cut or paste |
| Ctrl+Left / Right / Backspace | Move or delete by word |
| Ctrl+Q | Quit WinLaunch while the window is open |

## Appearance

Open WinLaunch and press **Ctrl+,** to reveal Settings. Choose Graphite, Midnight, Forest or Daylight to preview its colors. You can show 3–8 results at a time and turn on compact rows to hide paths and descriptions.

**Launcher width** adjusts the centered popup from 520 to 1,000 logical pixels in steps of 20. The default is 680. Use the − and + buttons or the left and right arrow keys to preview the width. If the popup would be too wide for the current monitor, WinLaunch fits it to the available space and keeps your preferred width for larger displays.

Click a control or use **↑ / ↓** to move between settings and **← / →** to change them. **Enter** saves your choices. **Esc** cancels and returns to your search. Appearance settings live in `%APPDATA%\WinLaunch\appearance.toml`, separate from your indexed folders.

## Finding your apps

WinLaunch reads both Start menus, the top level of the personal and public desktops, the Windows Apps folder, App Paths, registered applications and local Windows execution aliases. It opens original shortcuts through the Windows Shell to preserve their arguments and working directories. Native icons load as results become visible.

To include portable apps, create the folder `%APPDATA%\WinLaunch` and save a file named `config.toml` there. For example, these settings include two folders and skip an archive inside one of them.

```toml
indexed_directories = ['C:\Tools', '%USERPROFILE%\Portable Apps']
excluded_directories = ['C:\Tools\Archive']
```

Press **Ctrl+R** after editing the file, installing an app or connecting a removable drive. WinLaunch skips shortcuts to known missing local executables.

Extra folders are scanned recursively for `.exe`, `.lnk`, `.appref-ms` and `.url` files. Drive roots and nested directory junctions are skipped. Exclusions apply to file paths, including resolved shortcut destinations. Windows may also publish an app under a separate package identity with no file path.

## Search performance

On a Windows 11 PC with a Ryzen 7 7800X3D, the release build took **0.30 ms per query** in a mixed search workload over 10,000 synthetic app names. A separate stress test where all 10,000 names matched `vsc` took **1.68 ms per query**. Both figures are medians across seven runs and include ranking and highlighting up to seven results. These measurements exclude window activation, rendering and icon loading.

Run the [search benchmarks](https://github.com/boroe0208/winlaunch/blob/main/src/search.rs) from the project root. The mixed test reports the median of 11 passes over 20 queries. The stress test averages 20 searches for each query.

```powershell
cargo test --release --locked --bin winlaunch ten_thousand_entries -- --ignored --nocapture --test-threads=1
```

## Development

- `src/app.rs` starts GPUI and creates one reusable hidden window.
- `src/platform/` handles Windows hotkeys, window placement, app discovery, Shell activation and icons.
- `src/ui/` contains the results list, keyboard handling, Unicode editor and GPUI text input bridge.
- `src/search.rs` ranks names and aliases with nucleo-matcher independently of GPUI.

Run the checks on Windows with the MSVC toolchain.

```powershell
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

When working from WSL, use Windows Cargo in a Windows filesystem checkout for native testing. Hotkeys, focus, IME input and Direct3D rendering need a Windows desktop to verify. The optional ignored inventory test prints local application paths. Review its output before sharing it.
