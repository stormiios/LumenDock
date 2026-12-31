# LumenDock 1.0.0 – Windows 11 taskbar

[**Download LumenDock Setup for Windows x64**](https://github.com/stormiios/LumenDock/releases/download/v1.0.0/LumenDock-Setup.exe) · [Portable ZIP](https://github.com/stormiios/LumenDock/releases/download/v1.0.0/LumenDock-Taskbar-1.0.0-Windows-x64.zip) · [Release notes and checksums](https://github.com/stormiios/LumenDock/releases/tag/v1.0.0)

Independent Rust desktop customization for the original Windows 11 taskbar. LumenDock gives the native app and system-tray regions rounded optical-glass capsules while Explorer continues to own its application icons, notification access, clock, volume/network controls and input.

## Features

- Optical V5 rim: stronger wallpaper lens on the active desktop, with bounded sampling and fallback; local reflections and a stable center.
- Subtle hover light stays within the appropriate capsule.
- Trailing system-tray padding adjusts where monitor/work-area space permits; native controls are not repositioned.
- Material presets, reduced-motion preference, and reversible taskbar styling.

## Download and use

1. Download and run the Windows x64 Setup above (or extract the entire portable ZIP and double-click `lumen.exe`).
2. No Git or terminal required. The installer and portable executable are unsigned.
3. Ctrl+Alt+Shift+L opens material settings. Ctrl+Alt+Shift+Q or `lumen.exe --exit` restores the taskbar. `lumen.exe --restore` additionally removes this exact copy's optional startup registration.

Exit other taskbar stylers before using LumenDock. Sign-in startup is optional. No administrator permissions or Windhawk required.

## Build

Requires stable Rust (edition 2024), Visual Studio C++ Build Tools and Windows SDK.

    cargo fmt -- --check
    cargo test --locked
    cargo clippy --locked --all-targets -- -D warnings
    cargo build --release --locked

## Compatibility and limitations

Windows 11 x64. Taskbar integration and restore were tested on Windows 11 build 26300.10251 (26H2); not every build, DPI, display configuration, custom shell or auto-hide mode has been verified. Keep the restore command available and quit if anything behaves unexpectedly.

Wallpaper refraction applies only when the desktop background is active and suitable source data is available; it is not arbitrary live-window refraction. The material switches to a capture-free fallback when the desktop source is not valid. No continuous screen capture, system-file patching, or separate Start, Quick Settings or notification flyout replacement is included. The portable executable is unsigned; consult its SHA256 in the release and run it only if you trust the source.

Third-party library notices are in the binary ZIP. The public source licensing decision is pending; no broad redistribution license is implied by public visibility.
