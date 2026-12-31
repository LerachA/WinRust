# Aufgaben (Tasks)

A to-do list with subtasks for the [WinRust](https://github.com/HuhDept/WinRust) taskbar, in the look of WinRust. Everything stays on your PC.

> This is a mod for WinRust, not a standalone app.

![The card with a task and its subtasks](docs/card.png)

## Features

- **Icon in the bar:** one click opens the card in front of every window, the next one minimizes it.
- **Tasks and subtasks** with progress, notes, dates, stars, several lists, drag to reorder, and undo.
- **Optional desktop widget:** off by default. The pin in the card puts it on the desktop, behind your windows.
- **All 15 WinRust languages.** It follows the language picked in WinRust, else the one of Windows.
- **Your WinRust colours:** `colors.txt` is read at start.
- **Offline:** no network access; the tasks are in `%APPDATA%\WinRust Aufgaben\aufgaben.json`.

## Install

Needs Windows 11, WinRust, and Rust with the MSVC toolchain (the script builds the program). In this folder:

```powershell
powershell -ExecutionPolicy Bypass -File .\install.ps1
```

Do not run it as administrator. `-Uninstall` removes the program and the mod and keeps your tasks.

WinRust then starts it at sign-in, and the search (Alt+Space) knows "Tasks: open", "Tasks: desktop widget on/off" and "Tasks: quit".
If the linker reports `LNK1104`, the folder path is too long: set `CARGO_TARGET_DIR` to a short one.

## Files

| File | What it is |
|---|---|
| `ui/index.html` | the interface, shown in WebView2 (part of Windows 11) |
| `ui/texts.json` | every text, one line per language |
| `src/main.rs` | windows, bar icon, messages between interface and program |
| `src/store.rs` | loading and saving |
| `src/texts.rs` | language choice, mod file |
| `src/win.rs` | Windows calls: one instance, rounded corners, the widget on the desktop |
