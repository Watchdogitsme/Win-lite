# Win-Lite

Lightweight native Rust replacements for the heaviest **Windows 10 (1809+) and Windows 11** shell surfaces — Start Menu, Search, File Explorer, Taskbar, and flyouts — built with Win32, Direct2D/DirectWrite, and DWM backdrops. Supports **x64 (64-bit), x86 (32-bit), and ARM64**.

![Win-Lite desktop showing Tokyo Night Settings and Rust Taskbar with Lofi Radio](docs/screenshots/desktop-hero.jpg)

## Install (Recommended)

1. Download the installer for your architecture from the [GitHub Releases](https://github.com/Watchdogitsme/Win-lite/releases) page and run it:
   - **x64 (64-bit):** `WinLite-Setup-vX.Y.Z-x64.exe` (or `WinLite-vX.Y.Z-win64-portable.zip`)
   - **x86 (32-bit):** `WinLite-Setup-vX.Y.Z-x86.exe` (or `WinLite-vX.Y.Z-win32-portable.zip`)
   - **ARM64:** `WinLite-Setup-vX.Y.Z-arm64.exe` (or `WinLite-vX.Y.Z-arm64-portable.zip`)
   - Installs per-user under `%LOCALAPPDATA%\WinLite` (**no admin rights required**).
2. Pick the components you want, whether to start with Windows, and optional Desktop shortcuts.
3. Uninstall anytime from **Windows Settings → Installed apps → Win-Lite** or the Start Menu **Uninstall Win-Lite** shortcut to restore stock Windows defaults.

> **Windows 10 compatibility:** Automatically falls back to legacy acrylic blur (`SetWindowCompositionAttribute`), `Segoe UI` + `Segoe MDL2 Assets` fonts, `SearchApp.exe`/`SearchUI.exe` guardian targets, and left-aligned default Start Menu placement.

<details>
<summary>Silent CLI install & uninstall flags</summary>

```powershell
.\WinLite-Setup-v0.4.6-x64.exe --silent [--dir <path>] [--no-taskbar] [--no-explorer] [--no-quicksearch] [--no-autostart] [--desktop-shortcut] [--no-launch]
.\WinLite-Setup-v0.4.6-x64.exe --uninstall --silent [--remove-data]
```

</details>

## What's Included

- **QuickSearch & Start Menu** — Instant Spotlight launcher (`Alt+Space`), Start Menu (`Win`), built-in calculator, unit conversions, settings palette, and folder-scoped search.
- **Rust Explorer** — Tabbed native File Explorer (`Win+E`) with dual-pane mode, Windows 11–style 8 View modes, Undo/Redo, built-in Recycle Bin, native shell context menus, archive extract/compress, WSL browsing, and OLE drag-and-drop.
- **Rust Taskbar** — Minimal taskbar with smooth Quick Settings, Notification Center, collapsible Calendar & Focus bar, system tray overflow with native app context menus, and multi-monitor support.
- **Win-Lite Settings** — Central settings and theme studio (Default Windows Light/Dark, OLED Obsidian, Linear Dark, Vision Glass, Catppuccin, Tokyo Night, and Custom themes) synced across all apps.

## Memory Footprint

Measured live on Windows 11 (x64 release build):

| App | Working Set | Private Commit | Notes |
| --- | ---: | ---: | --- |
| **QuickSearch** (`quicksearch.exe`) | ~5 MB | ~5 MB | Always running; releases render target on hide |
| **Rust Taskbar** (`rust-taskbar.exe`) | ~46 MB | ~21 MB | Always visible taskbar, clock & tray |
| **Rust Explorer** (`rust-explorer.exe`) | ~35–65 MB active / **~2 MB idle** | ~45 MB | On-demand; trims working set when idle, 0 MB closed |
| **Win-Lite Settings** (`win-lite-settings.exe`) | ~42 MB | ~27 MB | On-demand; 0 MB closed |
| **Background total** (QuickSearch + Taskbar) | **~51 MB** | **~26 MB** | Steady-state footprint with no Explorer open |

> *Working Set* is physical RAM actively mapped; *Private Commit* includes virtual memory backed by Windows Shell/COM libraries and software Direct2D (`WARP`) buffers. Numbers vary slightly by DPI scaling, open tabs, and thumbnails.

## Screenshots

**Taskbar & Lofi Radio**

![Rust Taskbar with Lofi Radio player](docs/screenshots/taskbar.png)

| Start Menu & App Folders | Spotlight Search (`Alt+Space`) |
| :---: | :---: |
| ![Start Menu with pinned apps, All Apps, and folder support](docs/screenshots/start-menu.png) | ![Spotlight search bar](docs/screenshots/spotlight-bar.png)<br><br>![Spotlight search results](docs/screenshots/spotlight-search.png) |

| Rust Explorer (Tabs & WSL) | Settings & Theme Studio |
| :---: | :---: |
| ![Rust Explorer with tabs and WSL browsing](docs/screenshots/explorer.png) | ![Win-Lite Settings appearance and theme presets](docs/screenshots/settings-themes.png) |

**Task View & Virtual Desktops**

![Task View overlay with window previews and virtual desktops](docs/screenshots/task-view.png)

## Shortcuts & Quick Usage

- **Start Menu:** Press `Win` or click the taskbar Start button
- **Search / Spotlight:** Press `Alt+Space` or `Win+S`
- **File Explorer:** Press `Win+E` or open any folder (`rust-explorer.exe`)
- **Restore stock taskbar:** Run `rust-taskbar.exe --restore-native` or exit from the tray menu
- **Settings & Themes:** Click the gear icon in Rust Explorer or launch `win-lite-settings.exe`

## Safe & Reversible

- **100% per-user (`HKCU`):** Requires no administrator privileges.
- **Non-destructive:** Never modifies Windows system files or `Winlogon\Shell`.
- **Clean uninstall:** Automatically restores the native Windows taskbar, search box, and folder associations.

## Code Signing & SmartScreen

Release binaries are currently **unsigned** while the project builds community adoption, so Windows Defender SmartScreen may display an *"Unknown publisher"* warning (click **More info → Run anyway** only after verifying your download).

All releases are compiled strictly from this public repository on GitHub-hosted runners and include `SHA256SUMS.txt` plus **GitHub Build Provenance Attestations** (SLSA / Sigstore, starting with the next release after workflow setup). See [CODE_SIGNING.md](CODE_SIGNING.md) for verification commands (`gh attestation verify` and `Get-FileHash`), build provenance details, and our code-signing roadmap.

<details>
<summary>Building from source (Developers)</summary>

Workspace crates: `win-lite-core`, `quicksearch`, `rust-explorer`, `rust-taskbar`, `win-lite-settings`, `win-lite-installer`.

Run unit tests:
```bash
cargo test --workspace --lib
```

Cross-compile release binaries from WSL/Linux (requires `cargo-zigbuild`):
```bash
bash scripts/build_all.sh        # x64 (default)
bash scripts/build_all.sh all    # x64, x86 (32-bit), and arm64
```

Package installer, portable ZIP, and SHA-256 checksums:
```bash
bash scripts/package_release.sh 0.4.6       # all architectures
bash scripts/package_release.sh 0.4.6 x64   # single architecture (x64, x86, or arm64)
```

Or integrate/restore local builds directly with the reversible PowerShell script (`HKCU`-only):
```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\install_all.ps1
powershell -ExecutionPolicy Bypass -File .\scripts\install_all.ps1 -Restore
```

</details>
