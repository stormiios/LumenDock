# LumenDock — Taskbar Preview v0.4.2

Independent Rust desktop customization for the original Windows 11 taskbar. This taskbar-only preview adds rounded glass islands and a restrained optical material while Explorer continues to own its real app icons, system tray, notification access, clock and input.

## Download and test

Download the Windows x64 ZIP from Releases and extract the whole folder. Run lumen.exe. Ctrl+Alt+Shift+L opens material settings. Ctrl+Alt+Shift+Q or lumen.exe --exit restores the taskbar. lumen.exe --restore additionally removes this exact copy's optional startup registration. Exit other taskbar stylers before testing.

## Build

Requires stable Rust (edition 2024), Visual Studio C++ Build Tools and Windows SDK.

    cargo test --locked
    cargo clippy --locked --all-targets -- -D warnings
    cargo build --release --locked

## Status and limitations

This is a preview tested on one Windows 11 x64 build 26300.10251 (26H2), not a universal compatibility guarantee. Eighteen automated tests passed for the stable build; an original taskbar restore and restart were verified on the test PC. The native material is wallpaper-aware in supported desktop conditions, not arbitrary live-window refraction. No system file patching, Windhawk dependency or continuous screen capture. Quick Settings and Start replacements are intentionally not included. The executable is not code-signed; consult SHA256 in the release.

Third-party library notices are in the binary ZIP. The public source licensing decision is pending; no broad redistribution license is implied by public visibility.
