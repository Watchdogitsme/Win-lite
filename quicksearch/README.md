# QuickSearch

Ultra-lightweight native Win32 replacement for Windows Search written in Rust (zero WebView2, zero Electron, zero background Windows service).

## Features
- **Instant Launcher (`Alt+Space`)**: Searches Start Menu `.lnk` apps, `App Paths` registry executables, UWP/Store apps (`FOLDERID_AppsFolder`), Windows Recent items, 30+ Windows 11 Settings & admin deep-links, and user files (`Desktop`, `Documents`, `Downloads`, `Pictures`, `Videos`, `Music`).
- **Real Windows Shell Icons**: Renders cached native 16×16 Windows icons (`SHGetFileInfoW` + `DrawIconEx`).
- **Folder-Scoped Search (`--dir "<path>"`)**: Right-click any folder in File Explorer -> **Search with QuickSearch**, or run `quicksearch.exe --dir "C:\Projects"`.
- **Rust Explorer Integration**: Automatically hands off folder opens and `Ctrl+Enter` ("Open Containing Folder") to `rust-explorer.exe` next to the binary or in `%LOCALAPPDATA%\WinLite\bin\rust-explorer.exe` when present (falls back to `explorer.exe`).
- **Built-in Calculator & Quick Prefixes**:
  - `2+2*10` or `=1500*0.18` (`Enter` or `Tab` copies the answer)
  - `>ipconfig /flushdns` — run a shell command
  - `?rust lifetimes` — open web search in default browser
  - `C:\Projects` or `https://...` — open local path or URL directly

## Build & System Integration
Build from WSL:
```bash
bash quicksearch/scripts/build.sh
```
Integrate system-wide (HKCU-only: auto-start, Start Menu shortcut, Explorer folder right-click menu, disables Windows Search WebView2 suggestions):
```powershell
powershell -ExecutionPolicy Bypass -File .\quicksearch\scripts\integrate_windows.ps1
```
Revert anytime with:
```powershell
powershell -ExecutionPolicy Bypass -File .\quicksearch\scripts\integrate_windows.ps1 -Restore
```

## Configuration
Edit `%LocalAppData%\quicksearch\config.toml` (auto-created on first run) to customize `hotkey`, `search_roots`, `ignore_dirs`, `max_depth`, `max_files`, `max_results`, `file_explorer`, and `intercept_win_s` (opt-in `Win+S` hook, `false` by default).

Indexed searches wait for `search_debounce_ms` (default `180`) of typing inactivity, then rank results on a background worker. Set it to `0` to disable the delay (search remains asynchronous); values above `1000` are capped.
