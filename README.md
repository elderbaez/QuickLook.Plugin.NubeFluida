# QuickLook.Plugin.NubeFluida

[Español](README.es.md)

A [QuickLook](https://github.com/QL-Win/QuickLook) viewer for LAS, LAZ and E57 point clouds, drawn on the CPU.
64-bit Windows only. Tested with QuickLook 4.6.0.

## Install

Download `QuickLook.Plugin.NubeFluida.qlplugin` from
[Releases](https://github.com/elderbaez/QuickLook.Plugin.NubeFluida/releases), select it in Explorer, press Space, click
**Install** and restart QuickLook.

To remove it, quit QuickLook and delete the `QuickLook.Plugin.NubeFluida` folder from the `QuickLook.Plugin` folder in its
[data location](https://github.com/QL-Win/QuickLook/wiki/Differences-Between-Distributions#user-data-location).

## Use

- Drag: rotate (Shift + drag pans). Wheel: zoom. Double click, `0` or Home: fit.
- Top or perspective view, point size and background are on screen.
- Large clouds are thinned to at most 5 million points, so it is a preview, not a measuring tool.

Known limits: a LAZ file looks striped until it finishes loading; photos inside E57 files are not shown; COPC files are
read as plain LAZ.

## Build

Run `.\compilar.ps1`, with Rust and QuickLook installed. The C# part is built with the `csc.exe` that ships with Windows.
The Rust build uses the GNU toolchain. `nativo/.cargo/config.toml` points to the author's MinGW-w64 ([WinLibs](https://winlibs.com)) at `D:\Rust\mingw`: change those paths to yours.

## Licenses

MIT (`LICENSE`). Libraries in the native DLL are listed in `THIRD-PARTY.txt`. QuickLook itself is GPL-3.0.

This is not an official QuickLook project. The code was generated with AI.
