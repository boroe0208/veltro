# <img src="assets/icon.svg" alt="Veltro icon" width="32" height="32" align="absmiddle"> Veltro

[![Windows build and tests](https://github.com/boroe0208/veltro/actions/workflows/windows.yml/badge.svg?branch=main)](https://github.com/boroe0208/veltro/actions/workflows/windows.yml) · [![Linux build and tests](https://github.com/boroe0208/veltro/actions/workflows/linux.yml/badge.svg?branch=main)](https://github.com/boroe0208/veltro/actions/workflows/linux.yml) · [v1.0.0 Release](https://github.com/boroe0208/veltro/releases/latest) · [MIT license](https://github.com/boroe0208/veltro/blob/main/LICENSE) · [Contribute](https://github.com/boroe0208/veltro/blob/main/CONTRIBUTING.md)

Open desktop apps from the keyboard on **Windows 10/11** and **Linux**. Press **Alt+Space**, type a few letters like `vsc` for Visual Studio Code, and press **Enter**.

![Veltro on Windows showing Terminal selected after typing “terminal”, with the Alt and Space shortcut above the search box](assets/veltro.png)

**[Download v1.0.0](#get-started)** · [Compare with Flow Launcher](#veltro-vs-flow-launcher) · [Keyboard shortcuts](#keyboard-shortcuts) · [Source on GitHub](https://github.com/boroe0208/veltro)

Veltro searches desktop apps, Microsoft Store apps, and portable tools in one window. It builds a local index in the background and matches names, initials, and executable aliases in memory. Queries stay on your PC. There’s no telemetry, and typing into the search bar never runs a shell command.

## Veltro vs Flow Launcher

Choose **Veltro** if you want a dedicated app picker and are comfortable building it from source. Choose **Flow Launcher** if you also want to find documents, search the web, or add plugins from the same search bar.

| Feature | Veltro | Flow Launcher |
| --- | --- | --- |
| Open the launcher | Alt+Space, with Ctrl+Alt+Space as a fallback | Alt+Space by default, customizable |
| Find applications | Fuzzy search by name, initials or alias | Application search with fuzzy matching |
| Find files and folders | Searches app entries in indexed folders only | File and content search via Windows Search or Everything |
| Other lookups | Quick local calculator (`=`), `?` command help, and optional clipboard history for text and screenshots | Calculator, web search, bookmarks and system commands |
| Customization | Four themes, window width, compact rows, visible result limit and folder rules | Settings UI, themes and a plugin store |
| Windows interface | Rust, GPUI and Direct3D 11 | C#, .NET and WPF |
| Getting started | Standalone binary (`veltro.exe` / Linux binary) or build from source | Installer, portable ZIP or package manager |

Flow Launcher features are based on its [official feature overview](https://www.flowlauncher.com/), [installation guide](https://github.com/Flow-Launcher/Flow.Launcher/blob/v2.1.4/README.md) and [Windows project file](https://github.com/Flow-Launcher/Flow.Launcher/blob/v2.1.4/Flow.Launcher/Flow.Launcher.csproj).

**Trying both?** Start Flow Launcher first if you want it to keep Alt+Space. Veltro will show a notice and use **Ctrl+Alt+Space** for that session. If both shortcuts are taken, Veltro reports the conflict and exits. Restart Veltro to try Alt+Space again.

## Get started

Veltro supports **Windows 10 and 11 x64** and **Linux x64** (Wayland & X11).

### Download a release binary

Download the latest release from [GitHub Releases](https://github.com/boroe0208/veltro/releases/latest):

- **Windows x64**: Download `veltro.exe` (or `veltro-v1.0.0-x86_64-pc-windows-msvc.zip`) and run it. Veltro starts hidden — press **Alt+Space** to open it.
- **Linux x64**: Download `veltro-linux-x86_64` (or `veltro-v1.0.0-x86_64-unknown-linux-gnu.tar.gz`), `chmod +x veltro`, and bind **Alt+Space** in your desktop environment or window manager to run `veltro`.

### Build from source

**Windows** (Developer PowerShell with stable Rust `x86_64-pc-windows-msvc`, Visual Studio C++ Build Tools, and Windows SDK):

```powershell
cargo build --release --locked
.\target\release\veltro.exe
```

**Linux** (stable Rust `x86_64-unknown-linux-gnu` with `libxkbcommon`, `libxcb`, `libwayland`, `fontconfig`, `freetype`, and `vulkan` dev headers):

```bash
cargo build --release --locked
./target/release/veltro
```

On Windows, Veltro starts hidden. Press **Alt+Space** and try `wt` for Windows Terminal, `np` for Notepad or `chr` for Chrome if installed. Use the arrow keys to move through the matches. By default the window shows up to seven at a time. Press **Enter** to open an app or **Esc** to dismiss the window.

## Keyboard shortcuts

| Key | Action |
| --- | --- |
| Alt+Space | Show or hide Veltro |
| ? | Show available commands and keyboard shortcuts (type `? <filter>` to narrow) |
| = | Quick local calculator (e.g. `=2+3*4`, parentheses, decimals, `+ - * /`) |
| Ctrl+Comma | Open Settings |
| Ctrl+Tab | Switch between General and Keybinds in Settings |
| Esc | Clear the query and hide the window |
| ↑ / ↓ | Select the previous or next match |
| Tab | Complete the selected app name, or reuse a calculator result as `=value` |
| Enter or click | Open the selected app, copy a clipboard item or calculator result, or run a `?` help item |
| Ctrl+Enter | Request administrator privileges for the selected desktop app |
| Ctrl+Shift+Enter | Reveal the selected app in Explorer / file manager, or open the Windows Apps folder for a Shell entry |
| Ctrl+R | Refresh clipboard history in `cl`, or reload folder settings and refresh the app index |
| Ctrl+A / C / X / V | Select all, copy (or copy calculator result with no selection), cut or paste |
| Ctrl+Left / Right / Backspace | Move or delete by word |
| Ctrl+Q | Quit Veltro while the window is open |

## Quick calculator and command help

Type **`=`** followed by a math expression such as **`=2+3*4`** or **`=(12.5 + 7.5) / 4`** to evaluate arithmetic locally. The calculator supports `+`, `-`, `*`, `/`, decimals, unary signs, and parentheses with no shell execution. Press **Enter** to copy the result and close, **Ctrl+C** (with no text selected) to copy it with instant feedback while staying open, or **Tab** to insert `=result` and keep calculating.

On Linux, calculator results need a clipboard helper such as `wl-copy`, CopyQ, `xclip` or `xsel` to remain available after closing Veltro. If copying fails, the result stays visible.

Type **`?`** (or click the **`?`** button in the search bar) to view available commands and shortcuts. Add words such as **`? admin`** or **`? cl`** to filter the list, and press **Enter** on a command to insert it or open Settings.

## Clipboard history

Open Settings with **Ctrl+,**, turn on **Clipboard history**, and press **Enter** to save. This option is off by default.

- **Windows** uses [Windows clipboard history](https://learn.microsoft.com/en-us/uwp/api/windows.applicationmodel.datatransfer.clipboard.gethistoryitemsasync). Press **Win+V** to enable it if needed.
- **Linux** uses a running [CopyQ](https://copyq.readthedocs.io/) instance with the `copyq` command available. Enable image storage in CopyQ for screenshots.

Type **`cl`** to browse recent text and images, **`cl invoice acme`** for case-insensitive fuzzy multi-word search in any order, **`cl "error 500"`** for an exact phrase match, or **`cl img`** to see only images, including screenshots (**`cl screenshot`** works too). Select with **↑ / ↓** and press **Enter**, or click a row. Veltro copies the full text or original image and closes. Paste with **Ctrl+V**. Press **Ctrl+R** in the list to refresh it.

Veltro checks up to 25 recent history entries on demand. It skips blank or duplicate text and text over 64 KiB. Linux image support covers PNG entries up to 16 MiB. Only items retained by Windows or CopyQ are available. Veltro loads thumbnails for visible results, drops its in-memory list when you leave clipboard search, and never writes clipboard contents to its settings. Turning the option off leaves the provider’s history intact.

## Appearance and Settings

Press **Ctrl+,** to open Settings. Click **Keybinds** or press **Ctrl+Tab** to see the shortcut reference. Choose Graphite, Midnight, Forest or Daylight to preview its colors. You can show 3–8 results at a time and turn on compact rows to hide paths and descriptions.

**Launcher width** adjusts the centered popup from 520 to 1,000 logical pixels in steps of 20. The default is 680. Use the − and + buttons or the left and right arrow keys to preview the width. If the popup would be too wide for the current monitor, Veltro fits it to the available space and keeps your preferred width for larger displays.

Click a control or use **↑ / ↓** to move between settings and **← / →** to change them. **Enter** saves your choices. **Esc** cancels and returns to your search. Appearance settings live in `%APPDATA%\Veltro\appearance.toml` on Windows or `~/.config/veltro/appearance.toml` on Linux, separate from your indexed folders.

## Finding your apps

On **Windows**, Veltro reads both Start menus, the top level of the personal and public desktops, the Windows Apps folder, App Paths, registered applications and local Windows execution aliases. It opens original shortcuts through the Windows Shell to preserve their arguments and working directories. Native icons load as results become visible.

On **Linux**, Veltro reads XDG `.desktop` entries from `$XDG_DATA_HOME/applications`, `$XDG_DATA_DIRS/applications`, Flatpak, and Snap directories, and loads PNG icons from standard icon themes.

To include portable apps, save a file named `config.toml` in `%APPDATA%\Veltro` (Windows) or `~/.config/veltro` (Linux). For example, these settings include two folders and skip an archive inside one of them.

```toml
indexed_directories = ['C:\Tools', '%USERPROFILE%\Portable Apps']
excluded_directories = ['C:\Tools\Archive']
```

Press **Ctrl+R** after editing the file, installing an app or connecting a removable drive. Veltro skips shortcuts to known missing local executables.

Extra folders are scanned recursively for `.exe`, `.lnk`, `.appref-ms` and `.url` files. Drive roots and nested directory junctions are skipped. Exclusions apply to file paths, including resolved shortcut destinations. Windows may also publish an app under a separate package identity with no file path.

## Search performance

On a Windows 11 PC with a Ryzen 7 7800X3D, the release build took **0.30 ms per query** in a mixed search workload over 10,000 synthetic app names. A separate stress test where all 10,000 names matched `vsc` took **1.68 ms per query**. Both figures are medians across seven runs and include ranking and highlighting up to seven results. These measurements exclude window activation, rendering and icon loading.

Run the [search benchmarks](https://github.com/boroe0208/veltro/blob/main/src/search.rs) from the project root. The mixed test reports the median of 11 passes over 20 queries. The stress test averages 20 searches for each query.

```powershell
cargo test --release --locked --bin veltro ten_thousand_entries -- --ignored --nocapture --test-threads=1
```

## Get involved

Found a missing app or a surprising search result? [Report a bug or suggest a feature](https://github.com/boroe0208/veltro/issues/new/choose). Example queries, documentation fixes and pull requests are welcome.

The [contributor guide](https://github.com/boroe0208/veltro/blob/main/CONTRIBUTING.md) maps the source files and walks through the Windows checks. Please follow the [community guidelines](https://github.com/boroe0208/veltro/blob/main/CODE_OF_CONDUCT.md) and [report security issues privately](https://github.com/boroe0208/veltro/security/advisories/new).

## License and dependencies

Veltro is available under the [MIT license](https://github.com/boroe0208/veltro/blob/main/LICENSE). You can use, modify and distribute the code, including commercially, as long as you preserve the copyright and license notices.

Dependencies keep their own licenses, including [GPUI](https://crates.io/crates/gpui) (Apache-2.0) and [nucleo-matcher](https://crates.io/crates/nucleo-matcher) (MPL-2.0). Third-party names and icons in screenshots belong to their respective owners.

The [manifest](https://github.com/boroe0208/veltro/blob/main/Cargo.toml) lists direct dependencies. To see the versions and declared licenses of all packages resolved for Windows from the [lockfile](https://github.com/boroe0208/veltro/blob/main/Cargo.lock), run this in PowerShell.

```powershell
cargo metadata --format-version 1 --locked --filter-platform x86_64-pc-windows-msvc |
    ConvertFrom-Json | Select-Object -ExpandProperty packages |
    Sort-Object name, version | Format-Table name, version, license
```
