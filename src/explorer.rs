//! Native Explorer mode. Restore the original clip and only the layered bit we added.
//! A waiting parent can undo it even when the UI thread crashes.
use super::*;
use std::{process::Command, time::Instant};
const HOST: &str = "Lumen.Native.Controller.01";
const MARK: &str = "Lumen.Native.OriginalExStyle.01";
const FULL: &str = "Lumen.Native.FullRect.04";
const OWNER: &str = "Lumen.Native.Owner.01";
const RELOAD: u32 = REFRESH;
const OPTIONS: u32 = WM_APP + 31;
const TRAYS: [&str; 2] = ["Shell_TrayWnd", "Shell_SecondaryTrayWnd"];

fn bars() -> Vec<HWND> {
    let mut bars = Vec::new();
    // SAFETY: Enumerate only top-level shell taskbars in the shell's process, using borrowed opaque HWNDs.
    unsafe {
        let shell = GetShellWindow();
        let mut pid = 0;
        if shell.is_null() || GetWindowThreadProcessId(shell, &mut pid) == 0 {
            return bars;
        }
        for name in TRAYS {
            let mut h = null_mut();
            loop {
                h = FindWindowExW(null_mut(), h, wide(name).as_ptr(), null());
                if h.is_null() {
                    break;
                }
                let mut owner = 0;
                if GetWindowThreadProcessId(h, &mut owner) != 0 && owner == pid {
                    bars.push(h)
                }
            }
        }
    }
    bars
}
fn owner(h: HWND) -> u32 {
    // SAFETY: This property is an integer tag and is never dereferenced.
    unsafe { GetPropW(h, wide(OWNER).as_ptr()) as usize as u32 }
}
fn undo(h: HWND, pid: u32) -> io::Result<()> {
    if pid == 0 || owner(h) != pid {
        return Ok(());
    }
    // SAFETY: Remove only the bit acquired by this instance, preserving any unrelated changes Explorer made.
    unsafe {
        let saved = GetPropW(h, wide(MARK).as_ptr()) as usize;
        if saved == 0 {
            return Err(io::Error::other("Original style unavailable"));
        }
        let mut r = RECT::default();
        let restore =
            if !GetPropW(h, wide(FULL).as_ptr()).is_null() && GetWindowRect(h, &mut r) != 0 {
                CreateRectRgn(0, 0, r.right - r.left, r.bottom - r.top)
            } else {
                null_mut()
            };
        if SetWindowRgn(h, restore, 1) == 0 {
            if !restore.is_null() {
                DeleteObject(restore);
            }
            return Err(io::Error::last_os_error());
        }
        RemovePropW(h, wide(FULL).as_ptr());
        let original = (saved - 1) as u32;
        let current = GetWindowLongW(h, GWL_EXSTYLE) as u32;
        if original & WS_EX_LAYERED == 0 && current & WS_EX_LAYERED != 0 {
            SetLastError(0);
            if SetWindowLongW(h, GWL_EXSTYLE, (current & !WS_EX_LAYERED) as i32) == 0
                && GetLastError() != 0
            {
                return Err(io::Error::last_os_error());
            }
        }
        RemovePropW(h, wide(OWNER).as_ptr());
        RemovePropW(h, wide(MARK).as_ptr());
        check(
            RedrawWindow(
                h,
                null(),
                null_mut(),
                RDW_INVALIDATE | RDW_FRAME | RDW_ALLCHILDREN,
            ),
            "Restore taskbar repaint",
        );
    }
    Ok(())
}
fn apply(h: HWND, pid: u32, opacity: u8) -> io::Result<()> {
    if !(140..=250).contains(&opacity) {
        return Err(io::Error::other("Unsafe opacity"));
    }
    // SAFETY: On first use save the original extended style before changing a single flag. No HWND is used as a pointer.
    unsafe {
        let tag = owner(h);
        let style = GetWindowLongW(h, GWL_EXSTYLE) as u32;
        if tag != 0 && tag != pid {
            return Err(io::Error::other("Taskbar already managed"));
        }
        if tag == 0 {
            if style & WS_EX_LAYERED != 0 {
                return Err(io::Error::other("Already layered, leaving it unchanged"));
            }
            let mut b = RECT::default();
            let mut r = RECT::default();
            match GetWindowRgnBox(h, &mut b) {
                0 => {
                    RemovePropW(h, wide(FULL).as_ptr());
                }
                2 if GetWindowRect(h, &mut r) != 0
                    && b.left == 0
                    && b.top == 0
                    && b.right == r.right - r.left
                    && b.bottom == r.bottom - r.top =>
                {
                    if SetPropW(h, wide(FULL).as_ptr(), std::ptr::dangling_mut()) == 0 {
                        return Err(io::Error::last_os_error());
                    }
                }
                _ => return Err(io::Error::other("Custom shell region left intact")),
            }
            if SetPropW(h, wide(MARK).as_ptr(), (style as usize + 1) as HANDLE) == 0 {
                return Err(io::Error::last_os_error());
            }
            if SetPropW(h, wide(OWNER).as_ptr(), pid as usize as HANDLE) == 0 {
                let e = io::Error::last_os_error();
                RemovePropW(h, wide(MARK).as_ptr());
                return Err(e);
            }
        }
        if style & WS_EX_LAYERED == 0 {
            SetLastError(0);
            if SetWindowLongW(h, GWL_EXSTYLE, (style | WS_EX_LAYERED) as i32) == 0
                && GetLastError() != 0
            {
                return Err(io::Error::last_os_error());
            }
        }
        let mut actual = 0;
        let mut flags = 0;
        if GetLayeredWindowAttributes(h, null_mut(), &mut actual, &mut flags) == 0
            || actual != opacity
            || flags != LWA_ALPHA
        {
            if SetLayeredWindowAttributes(h, 0, opacity, LWA_ALPHA) == 0 {
                return Err(io::Error::last_os_error());
            }
            if GetLayeredWindowAttributes(h, null_mut(), &mut actual, &mut flags) == 0
                || actual != opacity
                || flags != LWA_ALPHA
            {
                return Err(io::Error::other(
                    "Windows did not retain the requested opacity",
                ));
            }
        }
    }
    Ok(())
}
fn cleanup(pid: Option<u32>) {
    for h in bars() {
        let tag = owner(h);
        if tag != 0
            && pid.is_none_or(|id| id == tag)
            && let Err(e) = undo(h, tag)
        {
            log(&format!("Restore taskbar: {e}"))
        }
    }
}
fn controller() -> HWND {
    // SAFETY: FindWindow returns a nullable HWND, used only for posting private commands.
    unsafe { FindWindowW(wide(HOST).as_ptr(), wide(HOST).as_ptr()) }
}
pub fn stop() -> io::Result<()> {
    let h = controller();
    if h.is_null() {
        cleanup(None);
        return Ok(());
    }
    // SAFETY: Asynchronous close of our controller, no borrowed data.
    unsafe {
        if PostMessageW(h, WM_CLOSE, 0, 0) == 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}
pub fn start(options: bool) -> io::Result<()> {
    let existing = controller();
    if !existing.is_null() {
        // SAFETY: Post a parameterless message to the existing instance.
        unsafe {
            check(
                PostMessageW(existing, if options { OPTIONS } else { RELOAD }, 0, 0),
                "Native request",
            );
        }
        return Ok(());
    }
    let mut command = Command::new(std::env::current_exe()?);
    command.arg("--native-worker");
    if options {
        command.arg("--settings");
    }
    let mut child = command.spawn()?;
    let status = child.wait();
    cleanup(Some(child.id()));
    if !status?.success() {
        return Err(io::Error::other(
            "Native worker failed. Taskbar restoration attempted.",
        ));
    }
    Ok(())
}
#[derive(serde::Serialize, serde::Deserialize, Default, Clone, Copy, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Finish {
    LiquidClear,
    #[default]
    SmokyGlass,
    Obsidian,
    FrostedSilver,
    MinimalGlass,
}
impl Finish {
    const ALL: [Self; 5] = [
        Self::LiquidClear,
        Self::SmokyGlass,
        Self::Obsidian,
        Self::FrostedSilver,
        Self::MinimalGlass,
    ];
    fn optical(self) -> (u8, f32, f32) {
        match self {
            Self::LiquidClear => (179, 0.50, 0.006),
            Self::SmokyGlass => (193, 0.47, -0.005),
            Self::Obsidian => (234, 0.29, -0.095),
            Self::FrostedSilver => (214, 0.44, 0.11),
            Self::MinimalGlass => (193, 0.15, 0.),
        }
    }
    fn file() -> std::path::PathBuf {
        folder().join("taskbar.json")
    }
    fn save(self) -> io::Result<()> {
        let p = Self::file();
        let temp = p.with_extension("tmp");
        std::fs::write(&temp, serde_json::to_vec(&self)?)?;
        std::fs::rename(temp, p)
    }
    fn load() -> Self {
        match std::fs::read(Self::file()) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|e| {
                log(&format!("Taskbar preset: {e}"));
                Self::default()
            }),
            Err(e) => {
                if e.kind() != io::ErrorKind::NotFound {
                    log(&e.to_string())
                }
                Self::default()
            }
        }
    }
}

use windows::Win32::{
    System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
    UI::Accessibility::{
        CUIAutomation, IUIAutomation, TreeScope_Descendants, UIA_ButtonControlTypeId,
    },
};
#[derive(Copy, Clone, PartialEq, Debug)]
struct Layout {
    left: i32,
    top: i32,
    w: i32,
    h: i32,
    scale: u32,
    apps: (i32, i32),
    tray: (i32, i32),
}
fn spans(w: i32, pad: i32, buttons: &[(i32, i32, bool)]) -> Option<[(i32, i32); 2]> {
    let mut a = (w, 0);
    let mut b = (w, 0);
    for &(l, r, tray) in buttons {
        if l < 0 || r > w || l >= r || r - l > w / 3 {
            continue;
        }
        let span = if tray { &mut b } else { &mut a };
        span.0 = span.0.min(l);
        span.1 = span.1.max(r)
    }
    if a.1 <= a.0 || b.1 <= b.0 || b.0 - a.1 < 2 * pad + 4 {
        return None;
    }
    Some([
        ((a.0 - pad).max(0), a.1 + pad),
        (b.0 - pad, (b.1 + pad).min(w)),
    ])
}
/// Only enlarge the trailing material edge; never shrink existing native control
/// coverage or alter the leading edge, app pill, or measured hit targets.
/// Preserve one physical pixel of breathing room when adding new padding.
fn tray_trailing_padding(tray: (i32, i32), w: i32, right_limit: i32, extra: i32) -> (i32, i32) {
    let safe_right = right_limit.min(w).saturating_sub(1);
    let right = tray
        .1
        .saturating_add(extra.max(0))
        .min(safe_right)
        .max(tray.1);
    (tray.0, right)
}
fn tray_right_limit(w: i32, left: i32, monitor_right: i32, work_right: i32) -> i32 {
    monitor_right
        .min(work_right)
        .saturating_sub(left)
        .clamp(0, w)
}
fn measure(api: &IUIAutomation, h: HWND) -> io::Result<Layout> {
    // SAFETY: The caller initializes COM for this thread. Query only the taskbar's accessibility tree. Interface refs are owned by windows-rs.
    unsafe {
        let mut rect = RECT::default();
        if GetWindowRect(h, &mut rect) == 0 {
            return Err(io::Error::last_os_error());
        }
        let w = rect.right - rect.left;
        let height = rect.bottom - rect.top;
        if !(300..=20000).contains(&w) || !(25..=260).contains(&height) {
            return Err(io::Error::other("Unsupported taskbar geometry"));
        }
        let scale = GetDpiForWindow(h).max(96);
        let root = api
            .ElementFromHandle(windows::Win32::Foundation::HWND(h))
            .map_err(io::Error::other)?;
        let filter = api.CreateTrueCondition().map_err(io::Error::other)?;
        let list = root
            .FindAll(TreeScope_Descendants, &filter)
            .map_err(io::Error::other)?;
        let mut buttons = Vec::new();
        for i in 0..list.Length().map_err(io::Error::other)? {
            let el = list.GetElement(i).map_err(io::Error::other)?;
            let name = el.CurrentClassName().map_err(io::Error::other)?.to_string();
            let tray = name.starts_with("SystemTray.") || name == "TrayNotifyWnd";
            if !tray
                && el.CurrentControlType().map_err(io::Error::other)? != UIA_ButtonControlTypeId
            {
                continue;
            }
            let bounds = el.CurrentBoundingRectangle().map_err(io::Error::other)?;
            if bounds.bottom > rect.top && bounds.top < rect.bottom {
                buttons.push((bounds.left - rect.left, bounds.right - rect.left, tray))
            }
        }
        let [apps, mut tray] = spans(w, px(13., scale as f32 / 96.), &buttons)
            .ok_or_else(|| io::Error::other("No safe split between Explorer controls"))?;
        // Read only this taskbar's monitor. A missing monitor or insufficient
        // usable space leaves the previously verified geometry unchanged.
        let monitor = MonitorFromWindow(h, MONITOR_DEFAULTTONULL);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !monitor.is_null() && GetMonitorInfoW(monitor, &mut info) != 0 {
            let limit = tray_right_limit(w, rect.left, info.rcMonitor.right, info.rcWork.right);
            tray = tray_trailing_padding(tray, w, limit, px(4., scale as f32 / 96.));
        }
        Ok(Layout {
            left: rect.left,
            top: rect.top,
            w,
            h: height,
            scale,
            apps,
            tray,
        })
    }
}
fn region_kind(bar: HWND) -> io::Result<i32> {
    // SAFETY: This temporary region is never transferred to the window.
    unsafe {
        let r = CreateRectRgn(0, 0, 0, 0);
        if r.is_null() {
            return Err(io::Error::last_os_error());
        }
        let n = GetWindowRgn(bar, r);
        DeleteObject(r);
        Ok(n)
    }
}
fn clip(bar: HWND, layout: Layout) -> io::Result<()> {
    let dh = layout.h - px(3., layout.scale as f32 / 96.);
    // SAFETY: Only the combined region transfers to Windows on success. Local resources are freed on failure.
    unsafe {
        let region = |(l, r)| CreateRoundRectRgn(l, 0, r + 1, dh + 1, dh, dh);
        let app = region(layout.apps);
        let tray = region(layout.tray);
        let combined = !app.is_null() && !tray.is_null() && CombineRgn(app, app, tray, RGN_OR) != 0;
        if !tray.is_null() {
            DeleteObject(tray);
        }
        if !combined || SetWindowRgn(bar, app, 1) == 0 {
            if !app.is_null() {
                DeleteObject(app);
            }
            return Err(io::Error::other("Could not clip native bar"));
        }
    }
    Ok(())
}
struct WallpaperBand {
    pixels: Frame,
    origin: (i32, i32),
    monitor: (i32, i32, i32, i32),
}

fn usable_wallpaper(band: &WallpaperBand, layout: Layout) -> bool {
    let (l, t, r, b) = band.monitor;
    let (x, y) = band.origin;
    let p = &band.pixels;
    x == l
        && y >= t
        && p.w >= 2
        && p.h >= 2
        && p.w.checked_mul(p.h) == Some(p.data.len())
        && i64::from(r) - i64::from(l) == p.w as i64
        && i64::from(b) - i64::from(y) == p.h as i64
        && layout.left >= l
        && i64::from(layout.left) + i64::from(layout.w) <= i64::from(r)
        && layout.top >= y
        && i64::from(layout.top) + i64::from(layout.h) <= i64::from(b)
}

// Wallpaper optics tuning (DIP; center safety always wins on short pills).
const LENS_WIDTH_DIP: f32 = 14.;
const LENS_CORE_RADIUS_DIP: f32 = 10.;
const LENS_DISPLACE_DIP: f32 = 26.;
const LENS_END_EXTRA_DIP: f32 = 3.;
const LENS_TRANSMISSION: f32 = 0.91;
fn lens_width(radius_dip: f32) -> f32 {
    LENS_WIDTH_DIP.min((radius_dip - LENS_CORE_RADIUS_DIP).max(0.))
}
fn lens_offset(depth: f32, width: f32, end: f32) -> f32 {
    let v = (1. - depth / width).clamp(0., 1.);
    (LENS_DISPLACE_DIP + LENS_END_EXTRA_DIP * end) * v * (0.65 + 0.35 * v)
}
fn smooth(v: f32) -> f32 {
    let v = v.clamp(0., 1.);
    v * v * (3. - 2. * v)
}

#[derive(Clone, Copy)]
struct LensProfile {
    offset_x: f32,
    offset_y: f32,
    blend: f32,
    shade: u8,
    reflect: f32,
}
fn lens_profile(
    depth: f32,
    width: f32,
    d: f32,
    top: f32,
    side: f32,
    rim: f32,
) -> Option<LensProfile> {
    if width <= 0.4 || !(0.4..width).contains(&depth) {
        return None;
    }
    let end = side * side;
    let offset = lens_offset(depth, width, end) * d;
    let falloff = 1. - smooth((depth - 0.54 * width) / (0.46 * width));
    let blend = (LENS_TRANSMISSION + 0.05 * end) * smooth((depth - 0.4) / 1.25) * falloff;
    let key = (0.88 * top - 0.48 * side).max(0.).powi(2);
    let bounce = (-0.44 * top + 0.62 * side).max(0.).powi(2);
    let outer = (1. - (depth - 0.95).abs() / 1.3).max(0.).powi(2);
    let inner = (1. - (depth - 0.29 * width).abs() / (0.31 * width))
        .max(0.)
        .powi(2);
    let shade = (255.
        * 0.075
        * (1. - (depth - 0.66 * width).abs() / (0.29 * width))
            .max(0.)
            .powi(2)
        * falloff)
        .round() as u8;
    let reflect = (0.35 + 0.65 * rim)
        * (outer * (0.25 + 0.75 * key) + inner * (0.16 + 0.50 * key + 0.20 * bounce))
        * falloff;
    Some(LensProfile {
        offset_x: -side * offset,
        offset_y: top * offset,
        blend,
        shade,
        reflect,
    })
}
// Coordinates have already passed the full-band bounds check. A single
// bilinear RGB sample avoids repeatedly interpolating the unused A channel.
fn lens_rgb(p: &Frame, x: f32, y: f32) -> [u8; 3] {
    let i = x as usize;
    let j = y as usize;
    let fx = ((x - i as f32) * 256.) as u32;
    let fy = ((y - j as f32) * 256.) as u32;
    let a = (256 - fx) * (256 - fy);
    let b = fx * (256 - fy);
    let c = (256 - fx) * fy;
    let d = fx * fy;
    let pa = p.data[j * p.w + i];
    let pb = p.data[j * p.w + i + 1];
    let pc = p.data[(j + 1) * p.w + i];
    let pd = p.data[(j + 1) * p.w + i + 1];
    std::array::from_fn(|k| {
        ((u32::from(pa[k]) * a
            + u32::from(pb[k]) * b
            + u32::from(pc[k]) * c
            + u32::from(pd[k]) * d
            + 32768)
            >> 16) as u8
    })
}

fn polish(
    layout: Layout,
    finish: Finish,
    hover: Option<(i32, f32)>,
    wallpaper: Option<&WallpaperBand>,
) -> Frame {
    let wallpaper = wallpaper.filter(|band| usable_wallpaper(band, layout));
    if wallpaper.is_some() {
        polish_impl::<true>(layout, finish, hover, wallpaper)
    } else {
        polish_impl::<false>(layout, finish, hover, None)
    }
}
fn polish_impl<const SAMPLED: bool>(
    layout: Layout,
    finish: Finish,
    hover: Option<(i32, f32)>,
    wallpaper: Option<&WallpaperBand>,
) -> Frame {
    let d = layout.scale as f32 / 96.;
    let margin = px(12., d);
    let mut canvas = Frame::new(layout.w as usize, (layout.h + 2 * margin) as usize);
    let (_, rim, tint) = finish.optical();
    // The flat center is a constant premultiplied tint: none of the
    // rim, hover, shadow falloff or wallpaper lens can reach this zone.
    let center_light = tint.max(0.);
    let center_value = (center_light * 255.).round() as u8;
    let center_alpha =
        ((center_light + (-tint).max(0.) * (1. - center_light)) * 255.).round() as u8;
    let center = [center_value, center_value, center_value, center_alpha];
    let dh = layout.h - px(3., d);
    for (l, r) in [layout.apps, layout.tray] {
        let half = dh as f32 / 2.;
        let rad = half - 0.45;
        let width = lens_width(rad / d);
        // Use the current cached wallpaper only; the center and invalid source
        // pixels return the original unsampled premultiplied material unchanged.
        let sample_lens = |base: [u8; 4], profile: Option<LensProfile>, x: i32, y: usize| {
            let (Some(band), Some(profile)) = (wallpaper, profile) else {
                return base;
            };
            let sx = (layout.left - band.origin.0 + x) as f32 + profile.offset_x;
            let sy = (layout.top - band.origin.1 - margin + y as i32) as f32 + profile.offset_y;
            let p = &band.pixels;
            if !(sx >= 0. && sy >= 0. && sx < (p.w - 1) as f32 && sy < (p.h - 1) as f32) {
                return base;
            }
            let color = lens_rgb(p, sx, sy);
            let luma =
                (18. * color[0] as f32 + 183. * color[1] as f32 + 54. * color[2] as f32) / 65025.;
            let tint_rgb = color.map(|c| (c as f32 * profile.blend * 0.96).round() as u8);
            let transmission = [
                tint_rgb[0],
                tint_rgb[1],
                tint_rgb[2],
                (profile.blend * 255.).round() as u8,
            ];
            let pixel = glass::over(transmission, base);
            let a = ((0.10 + 0.50 * luma) * profile.reflect * 255.).round() as u8;
            let shade = ((u16::from(profile.shade) * (255 - u16::from(a)) + 127) / 255) as u8;
            glass::over(pixel, [a, a, a, a.saturating_add(shade)])
        };
        for y in 0..canvas.h {
            let dy = y as f32 + 0.5 - margin as f32 - half;
            // The straight section shares a normal and optical profile for
            // the entire scanline. Compute it once, only rounded ends vary.
            let row_profile = if SAMPLED {
                wallpaper.and_then(|_| {
                    lens_profile(
                        (rad - dy.abs()) / d,
                        width,
                        d,
                        -dy / dy.abs().max(1.),
                        0.,
                        rim,
                    )
                })
            } else {
                None
            };
            for x in (l - margin).max(0)..(r + margin).min(layout.w) {
                let xx = x as f32 + 0.5;
                let dx = xx - xx.clamp(l as f32 + half, r as f32 - half);
                let normal = if dx == 0. { dy.abs() } else { dx.hypot(dy) };
                let z = rad - normal;
                let depth = z / d;
                let profile = if !SAMPLED {
                    None
                } else if dx == 0. {
                    row_profile
                } else {
                    wallpaper.and_then(|_| {
                        lens_profile(
                            depth,
                            width,
                            d,
                            -dy / normal.max(1.),
                            dx / normal.max(1.),
                            rim,
                        )
                    })
                };
                // Beyond 9 DIP the existing Gaussian shadow rounds to zero.
                if depth <= -9. {
                    canvas.data[y * canvas.w + x as usize] = [0; 4];
                    continue;
                }
                if depth >= 6. {
                    let mut pixel = center;
                    if let Some((pointer, strength)) =
                        hover.filter(|(pointer, _)| (l..r).contains(pointer))
                    {
                        // A compact reflection beneath the pointer, with a smooth falloff.
                        let distance = (xx - pointer as f32) / (22. * d);
                        let vertical = dy / (17. * d);
                        let glow = (1. - distance * distance - vertical.powi(4)).max(0.);
                        let alpha =
                            (255. * 0.065 * strength.clamp(0., 1.) * glow.powi(2)).round() as u8;
                        pixel = glass::over(pixel, [alpha, alpha, alpha, alpha]);
                    }
                    canvas.data[y * canvas.w + x as usize] = if SAMPLED {
                        sample_lens(pixel, profile, x, y)
                    } else {
                        pixel
                    };
                    continue;
                }
                let normal = normal.max(1.);
                let top = -dy / normal;
                let side = dx / normal;
                let u = ((xx - l as f32) / (r - l) as f32).clamp(0., 1.);
                let inside = (depth + 0.4).clamp(0., 1.);

                // A short optical bevel, not a uniform white stroke. The left/top
                // face catches the key light, with a softer opposing reflection.
                let key = (0.86 * top - 0.51 * side).max(0.);
                let reflected = (-0.77 * top + 0.64 * side).max(0.);
                let key = key * key;
                let reflected = reflected * reflected;
                let end = side * side;
                let edge = (1. - (depth - 0.52).abs() / 1.15).max(0.);
                let shoulder = (1. - ((depth - 2.15) / 3.0).abs()).max(0.) * inside;
                let shoulder = shoulder * shoulder;
                let rolloff = (1. - depth.max(0.) / 6.0).max(0.) * inside;
                let rim_light = rim
                    * (edge * (0.22 + 0.67 * key + 0.23 * reflected) * (1. - 0.18 * u)
                        + shoulder * (0.055 + 0.39 * key + 0.18 * reflected + 0.16 * end)
                        + rolloff * rolloff * (0.10 * end + 0.045 * reflected));
                let glow = hover.filter(|(center, _)| (l..r).contains(center)).map_or(
                    0.,
                    |(center, strength)| {
                        strength
                            * 0.09
                            * (-((xx - center as f32) / (48. * d)).powi(2)).exp()
                            * (edge + 0.45 * shoulder)
                            * (0.35 + 0.65 * key)
                    },
                );
                let light = (rim_light + glow + inside * tint.max(0.)).clamp(0., 1.);
                let shadow = if depth >= 0. {
                    inside
                        * ((-tint).max(0.)
                            + 0.09 * shoulder * (0.16 + 0.65 * reflected)
                            + 0.028 * rolloff * (1. - key))
                } else {
                    0.075 * (-((z.abs() + 1.) / (4.5 * d)).powi(2)).exp()
                };
                let value = (light * 255.).round() as u8;
                let pixel = [
                    value,
                    value,
                    value,
                    ((light + shadow * (1. - light)).clamp(0., 1.) * 255.).round() as u8,
                ];
                canvas.data[y * canvas.w + x as usize] = if SAMPLED {
                    sample_lens(pixel, profile, x, y)
                } else {
                    pixel
                };
            }
        }
    }
    canvas
}
struct Glass {
    bar: HWND,
    layer: HWND,
    last: Option<(Layout, Finish)>,
    base: Option<Frame>,
    wallpaper: Option<WallpaperBand>,
    refracting: bool,
    motion: bool,
    hover: Option<(usize, i32)>,
    strength: f32,
    changed: Option<Instant>,
    last_frame: Instant,
}
impl Glass {
    fn clear(&mut self) -> io::Result<()> {
        show(self.layer, false);
        self.last = None;
        self.base = None;
        self.refracting = false;
        self.hover = None;
        self.strength = 0.;
        self.changed = None;
        if !self.bar.is_null() {
            undo(self.bar, std::process::id())?;
            self.bar = null_mut()
        }
        Ok(())
    }
    fn wallpaper_band(&self) -> Option<&WallpaperBand> {
        self.wallpaper.as_ref().filter(|_| self.refracting)
    }
    fn cursor(&mut self) -> bool {
        if !self.motion {
            return false;
        }
        let Some((layout, _)) = self.last else {
            return false;
        };
        let mut point = POINT::default();
        // SAFETY: Screen coordinates are written to a local POINT. Visibility and ownership are queried without changing input.
        let target = unsafe {
            if IsWindowVisible(self.layer) == 0 || GetCursorPos(&mut point) == 0 {
                return false;
            }
            let x = point.x - layout.left;
            let y = point.y - layout.top;
            if y >= 0 && y < layout.h && GetAncestor(WindowFromPoint(point), GA_ROOT) == self.bar {
                [layout.apps, layout.tray]
                    .iter()
                    .position(|&(left, right)| (left..right).contains(&x))
                    .map(|id| (id, x))
            } else {
                None
            }
        };
        let previous = self.hover.map(|(id, _)| id);
        if target.map(|(id, _)| id) == previous
            && !(target.is_some() && self.strength.is_sign_negative())
            && !matches!((target, self.hover), (Some((_, x)), Some((_, old))) if (x - old).abs() >= 8)
        {
            return false;
        }
        self.hover = match target {
            Some(hit) => {
                self.strength = self.strength.abs();
                Some(hit)
            }
            None => {
                self.strength = -self.strength.abs();
                self.hover
            }
        };
        true
    }
    fn animate(&mut self) -> io::Result<bool> {
        let Some((layout, finish)) = self.last else {
            return Ok(false);
        };
        // SAFETY: The visibility check uses our own material window.
        if unsafe { IsWindowVisible(self.layer) } == 0 || !self.motion {
            return Ok(false);
        }
        let elapsed = self.last_frame.elapsed().as_secs_f32().min(0.04);
        self.last_frame = Instant::now();
        let mut ongoing = false;
        if self
            .changed
            .is_some_and(|start| start.elapsed().as_millis() >= 145)
        {
            self.changed = None;
        }
        if let Some((_, x)) = self.hover {
            let exiting = self.strength.is_sign_negative();
            let goal = if exiting { 0. } else { 1. };
            let value =
                self.strength.abs() + (goal - self.strength.abs()) * (1. - (-elapsed * 27.).exp());
            let value = if (value - goal).abs() < 0.018 {
                goal
            } else {
                ongoing = true;
                value
            };
            self.strength = if exiting { -value } else { value };
            if exiting && value == 0. {
                self.hover = None
            }
            if self.hover.is_some() {
                let frame = polish(layout, finish, Some((x, value)), self.wallpaper_band());
                ongoing |= self.present_motion(layout, &frame)?;
                return Ok(ongoing);
            }
        }
        if let Some(frame) = &self.base {
            ongoing |= self.present_motion(layout, frame)?;
        }
        Ok(ongoing)
    }
    fn present_motion(&self, layout: Layout, frame: &Frame) -> io::Result<bool> {
        let t = self
            .changed
            .map_or(1., |start| (start.elapsed().as_secs_f32() / 0.145).min(1.));
        let alpha = (255. - 52. * (1. - t).powi(3)).round() as u8;
        surface::present(
            self.layer,
            POINT {
                x: layout.left,
                y: layout.top - px(12., layout.scale as f32 / 96.),
            },
            frame,
            alpha,
        )?;
        Ok(t < 1.)
    }
    fn update(&mut self, api: &IUIAutomation, finish: Finish) -> io::Result<()> {
        // SAFETY: Check the current owning shell and active display before updating the process-owned noninteractive material.
        unsafe {
            let (solid, reduced) = preferences();
            let motion_changed = self.motion == reduced;
            self.motion = !reduced;
            if reduced {
                self.changed = None;
            }
            let h = FindWindowW(wide(TRAYS[0]).as_ptr(), null());
            if h.is_null() || !bars().contains(&h) || IsWindowVisible(h) == 0 || solid {
                return self.clear();
            }
            if h != self.bar {
                self.clear()?;
            }
            let mon = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
            let mut mi = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(mon, &mut mi) == 0 {
                return Err(io::Error::last_os_error());
            }
            if fullscreen(foreground(), mi.rcMonitor)
                || GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST == 0
            {
                show(self.layer, false);
                return Ok(());
            }
            let layout = measure(api, h)?;
            if layout.top >= mi.rcMonitor.bottom - 6 {
                show(self.layer, false);
                return Ok(());
            }
            if owner(h) == 0 && region_kind(h)? > 2 {
                return Err(io::Error::other("Pre-existing taskbar region left intact"));
            }
            self.bar = h;
            let bounds = mi.rcMonitor;
            let dimensions = (bounds.left, bounds.top, bounds.right, bounds.bottom);
            let current = foreground();
            let mut name = [0u16; 64];
            let count = GetClassNameW(current, name.as_mut_ptr(), 64) as usize;
            let desktop = current == GetShellWindow()
                || ["Progman", "WorkerW"]
                    .iter()
                    .any(|class| name[..count].iter().copied().eq(class.encode_utf16()));
            let was_refracting = self.refracting;
            if desktop
                && self
                    .wallpaper
                    .as_ref()
                    .is_none_or(|band| band.monitor != dimensions)
            {
                let rows = px(128., layout.scale as f32 / 96.).min(bounds.bottom - bounds.top);
                match surface::wallpaper(
                    (bounds.right - bounds.left) as usize,
                    (bounds.bottom - bounds.top) as usize,
                    rows as usize,
                ) {
                    Ok(pixels) => {
                        self.wallpaper = Some(WallpaperBand {
                            pixels,
                            origin: (bounds.left, bounds.bottom - rows),
                            monitor: dimensions,
                        })
                    }
                    Err(error) => {
                        log(&format!("Wallpaper refraction unavailable: {error}"));
                    }
                }
            }
            self.refracting = desktop
                && self.wallpaper.as_ref().is_some_and(|band| {
                    band.monitor == dimensions && usable_wallpaper(band, layout)
                });
            if was_refracting != self.refracting || self.base.is_none() {
                log(if self.refracting {
                    "Wallpaper lens active: desktop gate open, band geometry valid (Fill mapping assumed)"
                } else if desktop {
                    "Wallpaper lens inactive: desktop gate open, band unavailable or geometry invalid"
                } else {
                    "Wallpaper lens inactive: desktop gate closed"
                });
            }
            if motion_changed
                || was_refracting != self.refracting
                || self.base.is_none()
                || self.last != Some((layout, finish))
                || owner(h) != std::process::id()
                || region_kind(h)? != 3
            {
                apply(h, std::process::id(), finish.optical().0)?;
                clip(h, layout)?;
                let f = polish(layout, finish, None, self.wallpaper_band());
                self.changed = self.motion.then(Instant::now);
                self.hover = None;
                self.strength = 0.;
                surface::present(
                    self.layer,
                    POINT {
                        x: layout.left,
                        y: layout.top - px(12., layout.scale as f32 / 96.),
                    },
                    &f,
                    if self.motion { 203 } else { 255 },
                )?;
                self.base = Some(f);
                self.last = Some((layout, finish));
            }
            let above = GetWindow(h, GW_HWNDPREV);
            if above != self.layer || IsWindowVisible(self.layer) == 0 {
                let place = if above.is_null() || above == self.layer {
                    HWND_TOP
                } else {
                    above
                };
                if SetWindowPos(
                    self.layer,
                    place,
                    0,
                    0,
                    0,
                    0,
                    SWP_SHOWWINDOW | SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
                ) == 0
                {
                    return Err(io::Error::last_os_error());
                }
            }
            Ok(())
        }
    }
}
fn options(h: HWND, finish: &mut Finish) -> bool {
    let mut entries = Vec::new();
    for (i, name) in NAMES.iter().enumerate() {
        let marker = if Finish::ALL[i] == *finish {
            "✓  "
        } else {
            "     "
        };
        entries.push((10 + i as u32, format!("{marker}{name}")))
    }
    let startup_enabled = startup(None).unwrap_or_else(|e| {
        log(&e.to_string());
        false
    });
    entries.push((0, String::new()));
    entries.push((
        2,
        if startup_enabled {
            "✓  Start with Windows"
        } else {
            "     Start with Windows"
        }
        .into(),
    ));
    entries.push((1, "     Restore and exit".into()));
    // The owner is hidden, so the system popup is the only visible settings UI.
    match menu(h, &entries) {
        1 => return false,
        2 => {
            if let Err(e) = startup(Some(!startup_enabled)) {
                notice(&e.to_string())
            }
        }
        i @ 10..=14 => {
            *finish = Finish::ALL[i as usize - 10];
            if let Err(e) = finish.save() {
                notice(&e.to_string())
            }
        }
        _ => {}
    }
    true
}

unsafe extern "system" fn on_layout(
    _: HWINEVENTHOOK,
    _: u32,
    h: HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    // SAFETY: Check the shell-supplied opaque handle and post only a refresh signal to our own controller.
    unsafe {
        if h.is_null() {
            return;
        }
        let bar = FindWindowW(wide(TRAYS[0]).as_ptr(), null());
        if !bar.is_null() && GetAncestor(h, GA_ROOT) == bar {
            let host = controller();
            if !host.is_null() {
                PostMessageW(host, REFRESH, 0, 0);
            }
        }
    }
}
pub fn running() -> bool {
    !controller().is_null()
}
pub fn worker(settings: bool) -> io::Result<()> {
    // SAFETY: The COM apartment, controller and material window all belong to this thread. Callbacks only post messages.
    unsafe {
        let _lock = native::take_lock()?;
        let api: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)
            .map_err(io::Error::other)?;
        let name = wide(HOST);
        let instance = GetModuleHandleW(null());
        let class = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: instance,
            lpszClassName: name.as_ptr(),
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            return Err(io::Error::last_os_error());
        }
        let host = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            name.as_ptr(),
            name.as_ptr(),
            WS_POPUP,
            0,
            0,
            1,
            1,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if host.is_null() {
            return Err(io::Error::last_os_error());
        }
        let layer = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            name.as_ptr(),
            wide("Lumen optical layer").as_ptr(),
            WS_POPUP,
            0,
            0,
            1,
            1,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if layer.is_null() {
            return Err(io::Error::last_os_error());
        }
        cleanup(None);
        let mut glass = Glass {
            bar: null_mut(),
            layer,
            last: None,
            base: None,
            wallpaper: None,
            refracting: false,
            motion: false,
            hover: None,
            strength: 0.,
            changed: None,
            last_frame: Instant::now(),
        };
        let mut watching_cursor = false;
        let hooks = Hooks::new(host);
        let mut shell_pid = 0;
        GetWindowThreadProcessId(GetShellWindow(), &mut shell_pid);
        let geometry_hook = if shell_pid != 0 {
            let hook = SetWinEventHook(
                EVENT_OBJECT_LOCATIONCHANGE,
                EVENT_OBJECT_LOCATIONCHANGE,
                null_mut(),
                Some(on_layout),
                shell_pid,
                0,
                WINEVENT_OUTOFCONTEXT,
            );
            if hook.is_null() {
                check(0, "Taskbar geometry hook");
            }
            hook
        } else {
            null_mut()
        };
        let mods = MOD_CONTROL | MOD_ALT | MOD_SHIFT | MOD_NOREPEAT;
        check(RegisterHotKey(host, 1, mods, 0x51), "Exit shortcut");
        check(RegisterHotKey(host, 2, mods, 0x4c), "Settings shortcut");
        let mut finish = Finish::load();
        let mut pending = true;
        let mut last_error = String::new();
        let mut update = |glass: &mut Glass, finish| {
            if let Err(e) = glass.update(&api, finish) {
                if e.to_string() != last_error {
                    last_error = e.to_string();
                    log(&last_error)
                }
                if let Err(err) = glass.clear() {
                    log(&err.to_string())
                }
            } else {
                last_error.clear()
            }
        };
        update(&mut glass, finish);
        if glass.motion && IsWindowVisible(layer) != 0 {
            timer(host, 4, 50);
            watching_cursor = true;
        }
        timer(host, 1, 480);
        if settings {
            PostMessageW(host, OPTIONS, 0, 0);
        }
        let mut animating = false;
        let mut msg = MSG::default();
        loop {
            let n = GetMessageW(&mut msg, null_mut(), 0, 0);
            if n <= 0 {
                if n < 0 {
                    check(0, "GetMessage");
                }
                break;
            }
            match msg.message {
                CLOSE | WM_CLOSE => break,
                WM_HOTKEY if msg.wParam == 1 => break,
                WM_HOTKEY | OPTIONS => {
                    if !options(host, &mut finish) {
                        break;
                    }
                    update(&mut glass, finish)
                }
                SYSTEM | REFRESH => {
                    if msg.message == SYSTEM {
                        glass.wallpaper = None;
                        glass.base = None;
                    }
                    if !pending {
                        timer(host, 1, 80);
                        pending = true
                    }
                    timer(host, 2, 520)
                }
                WM_TIMER if msg.wParam == 4 => {
                    if glass.cursor() && !animating {
                        glass.last_frame = Instant::now();
                        timer(host, 3, 16);
                        animating = true
                    }
                }
                WM_TIMER if msg.wParam == 3 => match glass.animate() {
                    Ok(true) => {}
                    result => {
                        if let Err(e) = result {
                            log(&e.to_string())
                        }
                        KillTimer(host, 3);
                        animating = false;
                    }
                },
                WM_TIMER => {
                    KillTimer(host, msg.wParam);
                    if msg.wParam == 1 {
                        pending = false
                    }
                    update(&mut glass, finish)
                }
                _ => {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            let watch = glass.motion && IsWindowVisible(layer) != 0;
            if watch != watching_cursor {
                if watch {
                    timer(host, 4, 50);
                } else {
                    KillTimer(host, 4);
                }
                watching_cursor = watch;
            }
            if !animating && glass.changed.is_some() && glass.motion && IsWindowVisible(layer) != 0
            {
                glass.last_frame = Instant::now();
                timer(host, 3, 16);
                animating = true;
            }
        }
        if !geometry_hook.is_null() {
            UnhookWinEvent(geometry_hook);
        }
        drop(hooks);
        glass.clear()?;
        DestroyWindow(layer);
        DestroyWindow(host);
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pointer_reflection_stays_local() {
        let layout = Layout {
            left: 0,
            top: 32,
            w: 320,
            h: 48,
            scale: 96,
            apps: (44, 144),
            tray: (202, 315),
        };
        let base = polish(layout, Finish::default(), None, None);
        let hover = polish(layout, Finish::default(), Some((94, 1.0)), None);
        assert_ne!(base.data[36 * base.w + 94], hover.data[36 * hover.w + 94]);
        assert_eq!(base.data[36 * base.w + 258], hover.data[36 * hover.w + 258]);
    }
    #[test]
    fn respects_native_positions() {
        let controls = [
            (1104, 1149, false),
            (1413, 1457, false),
            (2278, 2310, true),
            (2548, 2560, true),
        ];
        assert_eq!(
            spans(2560, 13, &controls),
            Some([(1091, 1470), (2265, 2560)])
        );
        assert_eq!(spans(2560, 13, &controls[..2]), None)
    }
    #[test]
    fn trailing_tray_padding_is_dpi_bounded() {
        for dpi in [96, 120, 144, 192] {
            let d = dpi as f32 / 96.;
            let p = |x: f32| px(x, d);
            let w = p(2560.);
            let controls = [(p(1000.), p(1400.), false), (p(2200.), p(2500.), true)];
            let [apps, tray] = spans(w, p(13.), &controls).unwrap();
            let extended = tray_trailing_padding(tray, w, w, p(4.));
            assert_eq!(extended, (tray.0, tray.1 + p(4.)));
            assert_eq!(apps, (p(1000.) - p(13.), p(1400.) + p(13.)));
            assert!(extended.0 > apps.1);
            assert!(extended.1 < w);
            assert!(extended.0 <= controls[1].0 && extended.1 >= controls[1].1);
            // Screen edge / reserved work-area edge: never shrink native coverage.
            let edge = (tray.0, w - 2);
            assert_eq!(tray_trailing_padding(edge, w, w, p(4.)), (edge.0, w - 1));
            let full = (tray.0, w);
            assert_eq!(tray_trailing_padding(full, w, w, p(4.)), full);
            assert_eq!(tray_trailing_padding(tray, w, tray.1 - 1, p(4.)), tray);
            assert_eq!(
                tray_trailing_padding(tray, w, tray.1 + 2, p(4.)),
                (tray.0, tray.1 + 1)
            );
            // Negative-coordinate secondary monitor: local right limit still bounded.
            assert_eq!(tray_right_limit(w, -w, 0, -p(20.)), w - p(20.));
            assert_eq!(tray_right_limit(w, 0, w + p(200.), w + p(200.)), w);
        }
    }
    #[test]
    fn wallpaper_bends_only_near_the_rim() {
        let layout = Layout {
            left: 0,
            top: 32,
            w: 320,
            h: 48,
            scale: 96,
            apps: (44, 144),
            tray: (202, 315),
        };
        let mut pixels = Frame::new(320, 96);
        for (i, pixel) in pixels.data.iter_mut().enumerate() {
            let y = i / 320;
            *pixel = if y >= 36 {
                [210, 150, 50, 255]
            } else {
                [10, 12, 14, 255]
            };
        }
        let wallpaper = WallpaperBand {
            pixels,
            origin: (0, 0),
            monitor: (0, 0, 320, 96),
        };
        let plain = polish(layout, Finish::default(), None, None);
        let bent = polish(layout, Finish::default(), None, Some(&wallpaper));
        let at = |f: &Frame, x, y| f.data[y * f.w + x];
        // At screen row 34, the lens pulls in color from below the boundary at 36.
        assert!(at(&bent, 94, 14)[0] > at(&plain, 94, 14)[0] + 20);
        assert_eq!(at(&bent, 94, 34), at(&plain, 94, 34));
        assert_eq!(at(&bent, 168, 14), at(&plain, 168, 14));
    }
    #[test]
    fn no_continuous_strip() {
        let f = polish(
            Layout {
                left: 0,
                top: 0,
                w: 1920,
                h: 48,
                scale: 96,
                apps: (800, 1120),
                tray: (1670, 1920),
            },
            Finish::default(),
            None,
            None,
        );
        for row in f.data.chunks_exact(f.w) {
            assert!(row[1150..1600].iter().all(|p| p[3] == 0))
        }
    }

    #[test]
    #[ignore = "manual material proof, synthetic background and scalar Explorer opacity"]
    fn material_proof() {
        let path = std::env::var("LUMEN_MATERIAL_PROOF").expect("proof path");
        let mut result = Frame::new(720, 288);
        for mode in 0..3 {
            let layout = Layout {
                left: 0,
                top: 24,
                w: 720,
                h: 48,
                scale: 96,
                apps: (96, 414),
                tray: (500, 706),
            };
            let mut pixels = Frame::new(720, 96);
            for (i, p) in pixels.data.iter_mut().enumerate() {
                let x = (i % 720) as f32;
                let y = (i / 720) as f32;
                let edge = (x - 145. - (y - 48.) * 0.63).clamp(-2., 2.);
                *p = match mode {
                    0 => {
                        let v = if edge < 0. {
                            182 + (0.7 * y) as u8
                        } else {
                            7 + (0.08 * y) as u8
                        };
                        [v, v, v, 255]
                    }
                    1 => {
                        if edge < 0. {
                            [207, 176, 121, 255]
                        } else {
                            [65, 55, 32, 255]
                        }
                    }
                    _ => {
                        let v = if (x + y * 1.2) as usize % 27 < 4 {
                            235
                        } else {
                            34
                        };
                        [v, v, v, 255]
                    }
                };
            }
            let wallpaper = WallpaperBand {
                pixels: pixels.clone(),
                origin: (0, 0),
                monitor: (0, 0, 720, 96),
            };
            let finish = Finish::default();
            let layer = polish(layout, finish, None, Some(&wallpaper));
            let opacity = finish.optical().0;
            for i in 0..pixels.data.len() {
                let x = (i % 720) as f32 + 0.5;
                let y = (i / 720) as f32 + 0.5;
                let half = 22.5;
                let dy = y - (24. + half);
                // A neutral surface approximates only the native bar's base, never its controls.
                for (l, r) in [layout.apps, layout.tray] {
                    let dx = x - x.clamp(l as f32 + half, r as f32 - half);
                    if dx.hypot(dy) < half {
                        let v = (27 * opacity as u16 / 255) as u8;
                        pixels.data[i] = glass::over(pixels.data[i], [v, v, v, opacity]);
                    }
                }
                let yy = i / 720;
                if (12..84).contains(&yy) {
                    pixels.data[i] =
                        glass::over(pixels.data[i], layer.data[(yy - 12) * 720 + i % 720]);
                }
                result.data[mode * 720 * 96 + i] = pixels.data[i];
            }
        }
        result.save(&path).unwrap();
    }

    #[test]
    fn material_stays_in_optical_edge_at_all_dpis() {
        for scale in [96, 120, 144, 192] {
            let d = scale as f32 / 96.;
            let p = |v: f32| px(v, d);
            let layout = Layout {
                left: 0,
                top: p(32.),
                w: p(320.),
                h: p(48.),
                scale,
                apps: (p(44.), p(144.)),
                tray: (p(202.), p(315.)),
            };
            let mut pixels = Frame::new(layout.w as usize, p(96.) as usize);
            for (i, color) in pixels.data.iter_mut().enumerate() {
                let x = i % layout.w as usize;
                let y = i / layout.w as usize;
                *color = if x >= p(110.) as usize || y >= p(36.) as usize {
                    [250, 200, 145, 255]
                } else {
                    [13, 10, 17, 255]
                };
            }
            let wallpaper = WallpaperBand {
                pixels,
                origin: (0, 0),
                monitor: (0, 0, layout.w, p(96.)),
            };
            for finish in Finish::ALL {
                let plain = polish(layout, finish, None, None);
                let bent = polish(layout, finish, None, Some(&wallpaper));
                let hover = polish(layout, finish, Some((p(94.), 1.)), Some(&wallpaper));
                assert_eq!(
                    (bent.w, bent.h),
                    (layout.w as usize, (layout.h + 2 * p(12.)) as usize)
                );
                for frame in [&plain, &bent, &hover] {
                    assert!(frame.data.iter().all(|p| p[..3].iter().all(|v| *v <= p[3])));
                    for row in frame.data.chunks_exact(frame.w) {
                        assert!(
                            row[p(160.) as usize..p(185.) as usize]
                                .iter()
                                .all(|p| *p == [0; 4])
                        );
                    }
                }
                let at = |f: &Frame, x: f32, y: f32| f.data[p(y) as usize * f.w + p(x) as usize];
                for center in [94., 258.] {
                    // The interior never samples wallpaper. The intentional local
                    // pointer glint is bounded to 6.5% alpha and must not reach the tray.
                    assert_eq!(at(&plain, center, 34.), at(&bent, center, 34.));
                    if center == 94. {
                        let before = at(&bent, center, 34.);
                        let after = at(&hover, center, 34.);
                        assert_ne!(before, after);
                        assert!(before.iter().zip(after).all(|(a, b)| a.abs_diff(b) <= 17));
                        for x in [70., 118.] {
                            assert_eq!(at(&bent, x, 34.), at(&hover, x, 34.));
                        }
                    } else {
                        assert_eq!(at(&bent, center, 34.), at(&hover, center, 34.));
                    }
                    let edge = |f: &Frame| {
                        (12..19)
                            .map(|y| at(f, center, y as f32))
                            .collect::<Vec<_>>()
                    };
                    assert_ne!(edge(&plain), edge(&bent));
                }
                assert_ne!(plain.data, bent.data);
                assert_ne!(bent.data, hover.data);
                for (a, b) in bent
                    .data
                    .chunks_exact(bent.w)
                    .zip(hover.data.chunks_exact(hover.w))
                {
                    assert_eq!(&a[p(190.) as usize..], &b[p(190.) as usize..]);
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "material_v4_tests.rs"]
mod material_v4_tests;

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/reference/polish-v4.rs"
));
#[cfg(test)]
#[path = "material_v5_tests.rs"]
mod material_v5_tests;
