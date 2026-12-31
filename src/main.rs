#![windows_subsystem = "windows"]
mod config;
mod explorer;
mod glass;
mod native;
mod surface;
mod tray;
use config::*;
use glass::Frame;
use std::{
    io::{self, Write},
    mem::size_of,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::*, Gdi::*},
    System::{Com::*, LibraryLoader::*, Registry::*, Threading::*},
    UI::{
        Accessibility::*, HiDpi::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*,
    },
};
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}
fn log(s: &str) {
    eprintln!("{s}");
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .append(true)
        .create(true)
        .open(folder().join("lumen.log"))
    {
        let _ = writeln!(f, "{:?} {s}", std::time::SystemTime::now());
    }
}
fn check(ok: i32, name: &str) -> bool {
    if ok == 0 {
        log(&format!("{name}: {}", io::Error::last_os_error()));
        false
    } else {
        true
    }
}
fn preview_paths(c: &Config) -> Vec<String> {
    let mut paths = c.pins.clone();
    for p in [
        r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
        r"C:\Program Files\Google\Chrome\Application\chrome.exe",
        r"C:\Windows\System32\Taskmgr.exe",
    ] {
        if paths.len() < 6
            && std::path::Path::new(p).exists()
            && !paths.iter().any(|v| v.eq_ignore_ascii_case(p))
        {
            paths.push(p.into())
        }
    }
    paths.truncate(6);
    paths
}
fn gallery() -> Result<(), Box<dyn std::error::Error>> {
    let c = Config::default();
    let icons = preview_paths(&c)
        .iter()
        .map(|p| surface::icon(p, null_mut()))
        .collect::<io::Result<Vec<_>>>()?;
    let mut out = Frame::new(920, 900);
    for i in 0..5 {
        let mut f = Frame::background(920, 180, i);
        let mut b = Frame {
            w: f.w,
            h: f.h,
            data: f.data.clone(),
        };
        b.blur(9);
        let w = width(icons.len() + 1, &c);
        f.material(&c, 1.5, w, Some(&b), false);
        for j in 0..=icons.len() {
            f.item(
                &c,
                1.5,
                (j as f32 - icons.len() as f32 / 2.) * pitch(&c),
                if j == 0 { None } else { Some(&icons[j - 1]) },
                [
                    0.,
                    matches!(j, 1 | 2 | 4) as u8 as f32,
                    (j == 2) as u8 as f32,
                ],
            )
        }
        out.data[i * 920 * 180..(i + 1) * 920 * 180].copy_from_slice(&f.data)
    }
    out.save("Material.png")
}

mod platform;
mod settings;
mod tracking;
use platform::*;
use std::{collections::HashMap, time::Instant};
use tracking::*;
const CLASS: &str = "Lumen.Dock.01";
const CLOSE: u32 = WM_APP + 6;
const WM_APP_OPTIONS: u32 = WM_APP + 10;
const SYSTEM: u32 = WM_APP + 7;

const MOUSE_LEAVE: u32 = 0x2a3;
struct App {
    tray: HWND,
    power: Option<u8>,
    session: native::Session,
    proof: bool,
    canvas: Option<Frame>,
    wallpaper: Option<Frame>,
    tray_excluded: bool,
    dock: HWND,
    panel: HWND,
    ui: settings::Panel,
    c: Config,
    preview: bool,
    keep_native: bool,
    scene: usize,
    screens: Vec<Screen>,
    items: Vec<Item>,
    icons: HashMap<String, Frame>,
    active: HWND,
    hover: Option<usize>,
    anim: Vec<[f32; 3]>,
    width: f32,
    opacity: f32,
    last: Instant,
    animating: bool,
    collapsed: bool,
    hidden: bool,
    solid: bool,
    motion_off: bool,
    excluded: bool,
    bg: Option<Frame>,
    offset: usize,
    capacity: usize,
    center: f32,
    dirty: bool,
}
impl App {
    fn area(&self) -> RECT {
        let s = self.screen();
        if self.session.revealing {
            let mut r = s.bounds;
            r.bottom -= px(58., s.dpi);
            return r;
        }
        if self.proof || self.session.active {
            s.bounds
        } else {
            s.work
        }
    }
    fn wallpaper_sample(&self, pos: POINT, w: usize, h: usize) -> Option<Frame> {
        if self.solid || self.preview {
            return None;
        }
        let wall = self.wallpaper.as_ref()?;
        let b = self.screen().bounds;
        if wall.w != (b.right - b.left) as usize {
            return None;
        }
        if !self.proof {
            let mut name = [0u16; 64];
            // SAFETY: GetClassName writes at most the given array length. Only use the wallpaper when the foreground is the desktop shell.
            let len = unsafe { GetClassNameW(self.active, name.as_mut_ptr(), 64) };
            if !matches!(
                String::from_utf16_lossy(&name[..len as usize]).as_str(),
                "Progman" | "WorkerW" | "Shell_TrayWnd"
            ) {
                return None;
            }
        }
        let mut part = Frame::new(w, h);
        for row in 0..h {
            let y = (pos.y - b.bottom + wall.h as i32 + row as i32).clamp(0, wall.h as i32 - 1)
                as usize;
            for col in 0..w {
                let x = (pos.x - b.left + col as i32).clamp(0, wall.w as i32 - 1) as usize;
                part.data[row * w + col] = wall.data[y * wall.w + x];
            }
        }
        Some(part)
    }
    fn update_tray(&mut self) -> io::Result<()> {
        if self.preview || self.hidden {
            show(self.tray, false);
            return Ok(());
        }
        let d = self.screen().dpi;
        let r = self.area();
        let tw = tray::width(self.power.is_some());
        let pos = tray::position(r, &self.c, d, tw);
        let optical = self.c.sampled && !self.solid && !self.proof;
        let mut sample = None;
        if self.tray_excluded != optical {
            // SAFETY: Affinity is only changed on this process's own tray popup.
            unsafe {
                if check(
                    SetWindowDisplayAffinity(
                        self.tray,
                        if optical {
                            WDA_EXCLUDEFROMCAPTURE
                        } else {
                            WDA_NONE
                        },
                    ),
                    "Tray exclusion",
                ) {
                    self.tray_excluded = optical
                }
            }
        }
        if optical && self.tray_excluded {
            match surface::sample(
                pos,
                px(tw + 32., d) as usize,
                px((self.c.values[6] + 32) as f32, d) as usize,
            ) {
                Ok(mut f) => {
                    f.blur(px(self.c.values[4] as f32, d) as usize);
                    sample = Some(f)
                }
                Err(e) => log(&e.to_string()),
            }
        }
        if sample.is_none()
            && let Some(mut f) = self.wallpaper_sample(
                pos,
                px(tw + 32., d) as usize,
                px((self.c.values[6] + 32) as f32, d) as usize,
            )
        {
            f.blur(px(self.c.values[4] as f32, d) as usize);
            sample = Some(f)
        }
        let (mut f, ms) = tray::frame(&self.c, d, self.power, sample.as_ref(), self.solid)?;
        f.reserve_edge(r.bottom - pos.y);
        surface::present(self.tray, pos, &f, 255)?;
        if self.proof {
            self.record(pos, &f)
        } else {
            show(self.tray, true);
            timer(self.dock, 4, ms);
        }
        Ok(())
    }
    fn record(&mut self, pos: POINT, f: &Frame) {
        let bounds = self.screen().bounds;
        if let Some(canvas) = &mut self.canvas {
            let x = pos.x - bounds.left;
            let y = pos.y - bounds.bottom + canvas.h as i32;
            for j in 0..f.h {
                for i in 0..f.w {
                    let u = (x + i as i32) as usize;
                    let v = (y + j as i32) as usize;
                    if u < canvas.w && v < canvas.h {
                        let dst = &mut canvas.data[v * canvas.w + u];
                        *dst = glass::over(*dst, f.data[j * f.w + i])
                    }
                }
            }
        }
    }

    fn screen(&self) -> &Screen {
        self.screens.get(self.c.monitor).unwrap_or(&self.screens[0])
    }
    fn sync(&mut self, force: bool) -> io::Result<()> {
        let current = foreground();
        if !self.proof && self.c.fullscreen && fullscreen(current, self.screen().bounds) {
            if !self.hidden {
                show(self.dock, false);
                show(self.tray, false);
                if self.ui.open {
                    show(self.panel, false);
                    self.ui.open = false;
                }
                if self.animating {
                    // SAFETY: Stop only the active animation timer owned by the dock.
                    unsafe {
                        KillTimer(self.dock, 1);
                    }
                    self.animating = false;
                }
                self.hidden = true;
                self.bg = None;
            }
            return Ok(());
        }
        let was_hidden = self.hidden;
        // Reuse the last valid surfaces on a fullscreen exit, before refreshing icons.
        if was_hidden && !self.proof && !self.items.is_empty() {
            show(self.dock, true);
            if !self.preview {
                show(self.tray, true);
            }
        }
        self.hidden = false;
        if self.preview && !force && !was_hidden {
            return Ok(());
        }
        if !self.preview && !self.solid && self.wallpaper.is_none() && !self.c.sampled {
            let b = self.screen().bounds;
            match surface::wallpaper(
                (b.right - b.left) as usize,
                (b.bottom - b.top) as usize,
                px(132., self.screen().dpi) as usize,
            ) {
                Ok(f) => self.wallpaper = Some(f),
                Err(e) => {
                    log(&e.to_string());
                    self.wallpaper = Some(Frame::new(0, 0))
                }
            }
        }
        let entries = items(&self.c, self.preview);
        let changed = entries != self.items;
        let active_changed = current != self.active;
        self.active = current;
        if !force && !changed && !was_hidden && !active_changed {
            return Ok(());
        }
        if changed || force {
            self.icons
                .retain(|k, _| entries.iter().any(|e| e.path == *k));
            for e in entries.iter().skip(1) {
                if !self.icons.contains_key(&e.path) {
                    let icon =
                        surface::icon(&e.path, e.windows.first().copied().unwrap_or(null_mut()))
                            .or_else(|err| {
                                log(&err.to_string());
                                surface::icon("fallback.exe", null_mut())
                            })?;
                    self.icons.insert(e.path.clone(), icon);
                }
            }
            let mut anim = Vec::new();
            for e in &entries {
                anim.push(
                    self.items
                        .iter()
                        .position(|v| v.path == e.path)
                        .and_then(|i| self.anim.get(i).copied())
                        .unwrap_or([0.; 3]),
                )
            }
            self.anim = anim;
            self.items = entries;
            self.hover = None;
        }
        if !self.proof && self.c.fullscreen && fullscreen(foreground(), self.screen().bounds) {
            self.hidden = true;
            show(self.dock, false);
            show(self.tray, false);
            return Ok(());
        }
        self.bg = None;
        self.render()?;
        if (was_hidden || force) && !self.proof {
            show(self.dock, true)
        }
        self.update_tray()?;
        if !self.preview && !self.keep_native && !self.proof && !self.session.active {
            if let Err(e) = self.session.begin(self.dock, self.tray) {
                self.session.end()?;
                self.keep_native = true;
                log(&format!("Preview fallback: {e}"));
            }
            self.bg = None;
            self.render()?;
            self.update_tray()?;
        }
        Ok(())
    }
    fn render(&mut self) -> io::Result<()> {
        if self.hidden {
            return Ok(());
        }
        let screen = self.screen();
        let r = self.area();
        let d = screen.dpi;
        let avail = (r.right - r.left) as f32 / d;
        let stride = pitch(&self.c);
        self.capacity = if self.preview {
            (((avail - 62.) / stride) as usize).max(1)
        } else {
            tray::capacity(avail, tray::width(self.power.is_some()), stride)
        };
        self.offset = self
            .offset
            .min(self.items.len().saturating_sub(self.capacity));
        let count = self.capacity.min(self.items.len());
        let target = width(count, &self.c);
        let h = self.c.values[6] as f32;
        let collapsed = self.collapsed && !self.preview;
        let optical = !self.proof && self.c.sampled && !self.preview && !self.solid && !collapsed;
        if optical != self.excluded {
            // SAFETY: Display affinity is set only on this process's own top-level window.
            self.excluded = unsafe {
                if check(
                    SetWindowDisplayAffinity(
                        self.dock,
                        if optical {
                            WDA_EXCLUDEFROMCAPTURE
                        } else {
                            WDA_NONE
                        },
                    ),
                    "Display affinity",
                ) {
                    optical
                } else {
                    self.excluded
                }
            };
            if optical && !self.excluded {
                self.c.sampled = false;
                notice("Desktop exclusion unavailable. Sampling has been disabled.")
            }
            self.bg = None;
        }
        let dt = self.last.elapsed().as_secs_f32();
        self.last = Instant::now();
        let t = if self.proof || self.c.reduced || self.motion_off || collapsed {
            1.
        } else {
            1. - (-dt.min(0.033) * 24.).exp()
        };
        let mut again = false;
        let mut ease = |v: &mut f32, goal: f32, tol: f32| {
            *v += t * (goal - *v);
            if (*v - goal).abs() < tol {
                *v = goal
            } else {
                again = true
            }
        };
        if self.width == 0. {
            self.width = target
        }
        ease(&mut self.width, target, 0.2);
        ease(&mut self.opacity, 1., 0.01);
        for (i, e) in self.items.iter().enumerate() {
            let run = if self.preview {
                matches!(i, 1 | 2 | 4)
            } else {
                !e.windows.is_empty()
            };
            let active = if self.preview {
                i == 2
            } else {
                e.windows.contains(&self.active)
            };
            for (a, b) in self.anim[i]
                .iter_mut()
                .zip([self.hover == Some(i), run, active])
            {
                ease(a, b as u8 as f32, 0.015)
            }
        }
        let w = px(
            if self.preview {
                720f32.min(avail - 10.)
            } else if collapsed {
                102.
            } else {
                self.width + 32.
            },
            d,
        )
        .max(1);
        let height = px(
            if self.preview {
                218.
            } else if collapsed {
                6.
            } else {
                h + 32.
            },
            d,
        );
        let pos = POINT {
            x: (r.left + r.right - w) / 2,
            y: if self.preview {
                if self.ui.open {
                    r.bottom - height - 8
                } else {
                    (r.top + r.bottom - height) / 2
                }
            } else if collapsed {
                r.bottom - height
            } else {
                r.bottom - height + px(16. - self.c.values[9] as f32, d)
            },
        };
        self.center = w as f32 / (2. * d);
        let (w, height) = (w as usize, height as usize);
        if self.bg.as_ref().is_some_and(|v| v.w != w || v.h != height)
            || self.width != target
            || collapsed
        {
            self.bg = None
        }
        let mut f = if let Some(cached) = &self.bg {
            cached.clone()
        } else if self.preview {
            Frame::background(w, height, self.scene)
        } else {
            Frame::new(w, height)
        };
        if collapsed {
            for (i, p) in f.data.iter_mut().enumerate() {
                let x = i % w;
                let y = i / w;
                if x > 4 && x < w - 4 && y > 0 && y < height - 1 {
                    *p = [102, 96, 92, 167]
                }
            }
        } else {
            if self.bg.is_none() {
                let mut frame = if self.solid {
                    None
                } else if self.preview {
                    Some(f.clone())
                } else if optical && self.excluded && self.width == target {
                    match surface::sample(pos, w, height) {
                        Ok(v) => Some(v),
                        Err(e) => {
                            log(&format!("Sampling failed: {e}"));
                            None
                        }
                    }
                } else if self.width == target {
                    self.wallpaper_sample(pos, w, height)
                } else {
                    None
                };
                if let Some(b) = &mut frame {
                    b.blur(px(self.c.values[4] as f32, d) as usize)
                }
                f.material(&self.c, d, self.width, frame.as_ref(), self.solid);
                if self.width == target {
                    self.bg = Some(f.clone())
                }
            }
            for j in 0..count {
                let index = j + self.offset;
                let e = &self.items[index];
                let x = (j as f32 - (count - 1) as f32 / 2.) * stride;
                let state = self.anim[index];
                if x.abs() + stride * 0.42 > self.width * 0.5 {
                    continue;
                }

                f.item(&self.c, d, x, self.icons.get(&e.path), state);
            }
        }
        if !self.preview {
            f.reserve_edge(r.bottom - pos.y);
        }
        surface::present(self.dock, pos, &f, (self.opacity * 255.) as u8)?;
        if self.proof {
            self.record(pos, &f);
            return Ok(());
        }
        if again && !self.animating {
            timer(self.dock, 1, 15)
        }
        if !again && self.animating {
            // SAFETY: Timer 1 belongs to the dock, and is active only while animating.
            unsafe {
                KillTimer(self.dock, 1);
            }
        }
        self.animating = again;
        Ok(())
    }
    fn hit(&self, l: isize) -> Option<usize> {
        let d = self.screen().dpi;
        let x = (l as i16) as f32 / d - self.center;
        let y = ((l >> 16) as i16) as f32 / d;
        let h = self.c.values[6] as f32;
        if (y - if self.preview { 109. } else { h * 0.5 + 16. }).abs() > h * 0.5 {
            return None;
        }
        let count = self.items.len().min(self.capacity);
        let n = (x / pitch(&self.c) + count as f32 / 2.).floor() as isize;
        (n >= 0 && n < count as isize).then(|| n as usize + self.offset)
    }
    fn open_settings(&mut self) -> io::Result<()> {
        let s = self.screens.get(self.c.monitor).unwrap_or(&self.screens[0]);
        self.ui.open(self.panel, s);
        self.collapsed = false;
        self.render()
    }
    fn save(&mut self) {
        if let Err(e) = self.c.save(&folder().join("config.json")) {
            notice(&format!("Settings could not be saved. {e}"))
        } else {
            self.dirty = false
        }
    }
    fn launch(&self, path: &str) {
        if !launch(path) {
            notice("Windows could not open this item. See lumen.log for details.")
        }
    }
    fn context(&mut self, index: Option<usize>) -> io::Result<bool> {
        let mut options = vec![];
        let item = index.map(|i| self.items[i].clone());
        if let Some(a) = &item
            && !a.path.is_empty()
        {
            if !a.path.starts_with('#') {
                let name = std::path::Path::new(&a.path)
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy();
                options.push((10, format!("Open {name}")));
                if !self.preview {
                    options.push((11, if a.pinned { "Unpin" } else { "Pin to Lumen" }.into()))
                }
            }
            for (j, w) in a.windows.iter().enumerate() {
                options.push((100 + j as u32, title(*w)))
            }
            if !a.windows.is_empty() {
                options.push((12, "Close top window".into()))
            }
            options.push((0, String::new()));
        }
        if self.preview {
            for (i, n) in ["Silk", "Midnight", "Paper", "Grid", "Spectrum"]
                .iter()
                .enumerate()
            {
                options.push((20 + i as u32, n.to_string()))
            }
            options.push((0, String::new()));
        }
        options.push((1, "Lumen settings".into()));
        options.push((
            2,
            if self.preview {
                "Return to both capsules"
            } else {
                "Open material studio"
            }
            .into(),
        ));
        if !self.preview {
            options.push((
                5,
                if self.keep_native {
                    "Replace the Windows taskbar"
                } else {
                    "Keep Windows taskbar visible"
                }
                .into(),
            ))
        }
        options.push((3, "Refresh".into()));
        options.push((4, "Exit Lumen     Ctrl+Alt+Shift+Q".into()));
        let choice = menu(self.dock, &options);
        self.hover = None;
        match choice {
            1 => self.open_settings()?,
            2 => {
                self.preview = !self.preview;
                self.keep_native = true;
                if self.preview {
                    self.session.end()?;
                    show(self.tray, false);
                }
                self.width = 0.;
                self.offset = 0;
                self.collapsed = false;
                self.sync(true)?;
                if self.c.auto_hide {
                    timer(self.dock, 3, 1400)
                }
            }
            5 => {
                self.keep_native = !self.keep_native;
                if self.keep_native {
                    self.session.end()?;
                    let list = screens();
                    if !list.is_empty() {
                        self.screens = list
                    }
                }
                self.sync(true)?;
            }
            3 => {
                self.icons.clear();
                self.sync(true)?
            }
            4 => return Ok(false),
            20..=24 => {
                self.scene = choice as usize - 20;
                self.bg = None;
                self.render()?
            }
            _ => {
                if let Some(a) = item {
                    match choice {
                        10 => self.launch(&a.path),
                        11 => {
                            if a.pinned {
                                self.c.pins.retain(|p| *p != a.path)
                            } else if self.c.pins.len() < 64 {
                                self.c.pins.push(a.path)
                            } else {
                                notice("64 pins maximum")
                            }
                            self.save();
                            self.sync(true)?
                        }
                        12 => {
                            if let Some(&w) = a.windows.first() {
                                // SAFETY: Posts an ordinary close request to a selected window, never terminates its process.
                                unsafe {
                                    check(PostMessageW(w, WM_CLOSE, 0, 0), "Request close");
                                }
                            }
                        }
                        n if n >= 100 => {
                            if let Some(&w) = a.windows.get(n as usize - 100) {
                                focus(w, false)
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        Ok(true)
    }

    fn handle(&mut self, m: &MSG) -> io::Result<bool> {
        let h = m.hwnd;
        let msg = m.message;
        let l = m.lParam;
        let w = m.wParam;
        if h == self.tray {
            match msg {
                WM_LBUTTONUP => {
                    let x = (l as i16) as f32 / self.screen().dpi;
                    if x < 62. && self.session.active {
                        self.session.reveal()?;
                        self.bg = None;
                        self.render()?;
                        self.update_tray()?;
                        timer(self.dock, 10, 10000);
                    }
                    tray::click(x, self.power.is_some())
                }
                WM_RBUTTONUP => return self.context(None),
                WM_MOUSEWHEEL => tray::volume((w >> 16) as i16 > 0),
                CLOSE | WM_CLOSE => return Ok(false),
                SYSTEM => {
                    self.sync(true)?;
                }
                _ => {
                    // SAFETY: Dispatch an unhandled message on the owning thread.
                    unsafe {
                        DispatchMessageW(m);
                    }
                }
            }
            return Ok(true);
        }
        if h == self.panel {
            // SAFETY: The panel is valid throughout message dispatch; mouse coordinates are signed client pixels.
            unsafe {
                let d = GetDpiForWindow(h) as f32 / 96.;
                let x = ((l as i16) as f32 / d) as i32;
                let y = (((l >> 16) as i16) as f32 / d) as i32;
                let before = self.c.clone();
                match msg {
                    WM_PAINT => {
                        self.ui.paint(h, &self.c);
                        return Ok(true);
                    }
                    WM_LBUTTONDOWN => self.ui.click(h, x, y, &mut self.c, self.screens.len()),
                    WM_MOUSEMOVE if self.ui.drag.is_some() => self.ui.slide(x, &mut self.c),
                    WM_CAPTURECHANGED => {
                        self.ui.drag = None;
                        if self.dirty {
                            self.save()
                        }
                    }
                    WM_LBUTTONUP if self.ui.drag.is_some() => {
                        self.ui.drag = None;
                        ReleaseCapture();
                        if self.dirty {
                            self.save()
                        }
                    }
                    CLOSE | WM_CLOSE => {
                        show(h, false);
                        self.ui.open = false
                    }
                    WM_KEYDOWN if w == VK_ESCAPE as usize => {
                        show(h, false);
                        self.ui.open = false
                    }
                    _ => {
                        DispatchMessageW(m);
                        return Ok(true);
                    }
                }
                if before != self.c {
                    if before.monitor != self.c.monitor {
                        self.session.end()?;
                        self.wallpaper = None;
                    }
                    self.dirty = true;
                    if self.ui.drag.is_none() {
                        self.save()
                    }
                    self.collapsed = false;
                    self.sync(true)?;
                } else if !self.ui.open {
                    self.render()?
                }
                if !self.ui.open && self.c.auto_hide {
                    timer(self.dock, 3, 1000)
                }
                InvalidateRect(h, null(), 0);
                return Ok(true);
            }
        }
        // SAFETY: The message loop owns the HWNDs for its lifetime. These calls do not expose Rust state to callbacks.
        unsafe {
            match msg {
                WM_HOTKEY if w == 2 => {
                    if !self.hidden {
                        self.open_settings()?
                    }
                }
                n if n == WM_APP_OPTIONS + 1 => {
                    if !self.hidden {
                        self.keep_native = false;
                        self.preview = false;
                        self.sync(true)?
                    }
                }
                WM_APP_OPTIONS => {
                    if !self.hidden {
                        self.open_settings()?
                    }
                }
                CLOSE | WM_CLOSE | WM_HOTKEY => return Ok(false),
                WM_TIMECHANGE | WM_POWERBROADCAST => {
                    self.power = tray::battery();
                    self.update_tray()?;
                }
                SYSTEM => {
                    self.wallpaper = None;
                    let s = screens();
                    if !s.is_empty() {
                        self.screens = s
                    }
                    (self.solid, self.motion_off) = preferences();
                    self.sync(true)?;
                }
                REFRESH => {
                    if !self.preview || self.c.fullscreen {
                        if w == EVENT_SYSTEM_FOREGROUND as usize {
                            KillTimer(h, 2);
                            self.sync(false)?;
                        } else {
                            timer(h, 2, 55)
                        }
                    }
                }
                WM_TIMER => match w {
                    10 => {
                        KillTimer(h, 10);
                        self.session.revealing = false;
                        self.session.enforce()?;
                        self.bg = None;
                        self.render()?;
                        self.update_tray()?
                    }
                    1 => self.render()?,
                    4 => {
                        KillTimer(h, 4);
                        if !self.hidden && !self.preview {
                            self.power = tray::battery();
                            self.update_tray()?;
                        }
                    }
                    2 => {
                        KillTimer(h, 2);
                        self.session.enforce()?;
                        self.sync(false)?
                    }
                    3 => {
                        KillTimer(h, 3);
                        if self.c.auto_hide && !self.preview && !self.ui.open && !self.hidden {
                            self.collapsed = true;
                            self.hover = None;
                            self.render()?
                        }
                    }
                    _ => {}
                },
                WM_MOUSEMOVE => {
                    watch_leave(h);
                    KillTimer(h, 3);
                    if self.collapsed {
                        self.collapsed = false;
                        self.render()?
                    } else {
                        let hit = self.hit(l);
                        if hit != self.hover {
                            self.hover = hit;
                            self.render()?
                        }
                    }
                }
                MOUSE_LEAVE => {
                    self.hover = None;
                    self.render()?;
                    if self.c.auto_hide {
                        timer(h, 3, 650)
                    }
                }
                WM_MOUSEWHEEL => {
                    if self.items.len() > self.capacity {
                        if (w >> 16) as i16 > 0 {
                            self.offset = self.offset.saturating_sub(1)
                        } else {
                            self.offset += 1
                        }
                        self.hover = None;
                        self.render()?
                    } else if self.preview {
                        self.scene = (self.scene + 1) % 5;
                        self.bg = None;
                        self.render()?
                    }
                }
                WM_LBUTTONUP | WM_MBUTTONUP => {
                    if let Some(i) = self.hit(l) {
                        let e = &self.items[i];
                        if e.windows.is_empty() || msg == WM_MBUTTONUP && !e.path.starts_with('#') {
                            self.launch(&e.path)
                        } else {
                            let target = e.windows[0];
                            focus(target, foreground() == target)
                        }
                    } else if self.preview {
                        self.scene = (self.scene + 1) % 5;
                        self.bg = None;
                        self.render()?
                    }
                }
                WM_RBUTTONUP => return self.context(self.hit(l)),
                WM_KEYDOWN if w == VK_ESCAPE as usize => return Ok(false),
                _ => {
                    TranslateMessage(m);
                    DispatchMessageW(m);
                }
            }
        }
        Ok(true)
    }
}
unsafe extern "system" fn proc(h: HWND, m: u32, w: usize, l: isize) -> isize {
    // SAFETY: Standard window procedure. Forward borrowed parameters only during this call. State changes are deferred to the outer loop.
    unsafe {
        match m {
            WM_CLOSE => {
                PostMessageW(h, CLOSE, 0, 0);
                0
            }
            WM_DISPLAYCHANGE | WM_SETTINGCHANGE | WM_DPICHANGED | WM_THEMECHANGED => {
                PostMessageW(h, SYSTEM, 0, 0);
                0
            }
            WM_ERASEBKGND => 1,
            _ => DefWindowProcW(h, m, w, l),
        }
    }
}
fn run() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let has = |s: &str| args.iter().any(|a| a == s);
    std::fs::create_dir_all(folder())?;
    // SAFETY: Initialization precedes HWND creation. All windows, message buffers and COM resources stay on this thread until shutdown.
    unsafe {
        check(
            SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2),
            "DPI awareness",
        );
        let hr = CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
        if hr < 0 {
            return Err(format!("COM initialization failed {hr:x}").into());
        }
        if args.iter().any(|v| {
            !matches!(
                v.as_str(),
                "--gallery"
                    | "--settings"
                    | "--startup"
                    | "--native"
                    | "--native-worker"
                    | "--preview"
                    | "--studio"
                    | "--dock"
                    | "--restore"
                    | "--exit"
                    | "--diagnose"
                    | "--proof"
                    | "--worker"
            )
        }) {
            return Err("Unknown argument".into());
        }
        if has("--gallery") {
            gallery()?;
            CoUninitialize();
            return Ok(());
        }
        if has("--startup") {
            startup(Some(true))?;
            CoUninitialize();
            return Ok(());
        }
        let proof = has("--proof") || has("--diagnose");
        let name = wide(CLASS);
        let existing = FindWindowW(name.as_ptr(), wide("Lumen Dock").as_ptr());
        if has("--restore") || has("--exit") {
            explorer::stop()?;
            if !existing.is_null() {
                if PostMessageW(existing, WM_CLOSE, 0, 0) == 0 {
                    return Err(io::Error::last_os_error().into());
                }
            } else {
                native::recover(None)?
            }
            if has("--restore") {
                startup(Some(false))?;
            }
            CoUninitialize();
            return Ok(());
        }
        if has("--native-worker") {
            explorer::worker(has("--settings"))?;
            CoUninitialize();
            return Ok(());
        }
        let native_mode =
            !proof && !has("--worker") && !has("--dock") && !has("--preview") && !has("--studio");
        if native_mode && existing.is_null() {
            native::recover(None)?;
            explorer::start(has("--settings"))?;
            CoUninitialize();
            return Ok(());
        }
        if !proof && explorer::running() {
            return Err("Exit native glass before launching the separate dock.".into());
        }
        if !proof && !existing.is_null() {
            if has("--dock") {
                check(
                    PostMessageW(existing, WM_APP_OPTIONS + 1, 0, 0),
                    "Activate request",
                );
            }
            if has("--settings") {
                check(
                    PostMessageW(existing, WM_APP_OPTIONS, 0, 0),
                    "Settings request",
                );
            }
            CoUninitialize();
            return Ok(());
        }
        if !proof && !has("--worker") {
            native::supervise(&args)?;
            CoUninitialize();
            return Ok(());
        }
        let _lock = if !proof {
            let handle = native::take_lock()?;
            native::recover(None)?;
            Some(handle)
        } else {
            None
        };
        let instance = GetModuleHandleW(null());
        let class = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: instance,
            lpszClassName: name.as_ptr(),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            return Err(io::Error::last_os_error().into());
        }
        let make = |ex, style, s: &str| -> io::Result<HWND> {
            let h = CreateWindowExW(
                ex,
                name.as_ptr(),
                wide(s).as_ptr(),
                style,
                0,
                0,
                1,
                1,
                null_mut(),
                null_mut(),
                instance,
                null(),
            );
            if h.is_null() {
                Err(io::Error::last_os_error())
            } else {
                Ok(h)
            }
        };
        let dock = make(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
            WS_POPUP,
            if proof { "Lumen proof" } else { "Lumen Dock" },
        )?;
        let tray = make(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
            WS_POPUP,
            "Lumen Tray",
        )?;
        let panel = make(WS_EX_TOOLWINDOW, WS_CAPTION | WS_SYSMENU, "Lumen Settings")?;
        let dark = 1i32;
        let hr = DwmSetWindowAttribute(
            panel,
            DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
            (&dark as *const i32).cast(),
            4,
        );
        if hr < 0 {
            log(&format!("Dark caption {hr:x}"))
        }
        let hot = !proof
            && RegisterHotKey(
                dock,
                1,
                MOD_ALT | MOD_SHIFT | MOD_CONTROL | MOD_NOREPEAT,
                0x51,
            ) != 0;
        if !proof {
            check(
                RegisterHotKey(
                    dock,
                    2,
                    MOD_ALT | MOD_SHIFT | MOD_CONTROL | MOD_NOREPEAT,
                    0x4c,
                ),
                "Settings shortcut",
            );
        }
        if !proof && !hot {
            log(
                "Ctrl+Alt+Shift+Q is unavailable. Use right-click > Exit Lumen or lumen.exe --exit.",
            )
        }
        let c = Config::load(&folder().join("config.json"))?;
        let (solid, motion_off) = preferences();
        let screens = screens();
        if screens.is_empty() {
            return Err("No display found".into());
        }
        let mut app = App {
            tray,
            power: tray::battery(),
            session: Default::default(),
            proof,
            canvas: None,
            wallpaper: None,
            tray_excluded: false,
            dock,
            panel,
            ui: Default::default(),
            preview: has("--studio") && !proof,
            keep_native: has("--preview") || has("--settings") && !has("--dock"),
            scene: 0,
            screens,
            c,
            items: vec![],
            icons: HashMap::new(),
            active: null_mut(),
            hover: None,
            anim: vec![],
            width: 0.,
            opacity: 0.18,
            last: Instant::now(),
            animating: false,
            collapsed: false,
            hidden: false,
            solid,
            motion_off,
            excluded: false,
            bg: None,
            offset: 0,
            capacity: 0,
            center: 0.,
            dirty: false,
        };
        if proof {
            let r = app.screen().bounds;
            app.canvas = Some(surface::wallpaper(
                (r.right - r.left) as usize,
                (r.bottom - r.top) as usize,
                300,
            )?);
            app.wallpaper = app.canvas.clone();
            app.sync(true)?;
            if IsWindowVisible(dock) != 0 || IsWindowVisible(tray) != 0 {
                return Err("Offscreen test failed".into());
            }
            let result = app.canvas.as_ref().ok_or("Missing proof surface")?;
            let wall = app.wallpaper.as_ref().ok_or("Missing wallpaper")?;
            let mut dock_box = RECT::default();
            let mut tray_box = RECT::default();
            if GetWindowRect(dock, &mut dock_box) == 0 || GetWindowRect(tray, &mut tray_box) == 0 {
                return Err(io::Error::last_os_error().into());
            }
            let left = (dock_box.right - r.left) as usize;
            let right = (tray_box.left - r.left) as usize;
            if left >= right
                || right > result.w
                || (0..result.h).any(|y| {
                    let i = y * result.w;
                    result.data[i + left..i + right] != wall.data[i + left..i + right]
                })
            {
                return Err("Unexpected content between capsules".into());
            }
            result.save("Desktop-proof.png")?;
            if has("--diagnose") {
                let before = app.width;
                app.canvas = app.wallpaper.clone();
                app.hover = Some(1);
                app.render()?;
                app.update_tray()?;
                app.canvas.as_ref().unwrap().save("Hover-proof.png")?;
                if app.items.len() > 2 && app.items.len() <= app.capacity {
                    app.items.pop();
                    app.anim.pop();
                    app.hover = None;
                    app.canvas = app.wallpaper.clone();
                    app.render()?;
                    if (before - app.width - pitch(&app.c)).abs() > 0.1 {
                        return Err("Resize test failed".into());
                    }
                    app.update_tray()?;
                    app.canvas.as_ref().unwrap().save("Resize-proof.png")?;
                }
            }
            DestroyWindow(tray);
            DestroyWindow(panel);
            DestroyWindow(dock);
            CoUninitialize();
            return Ok(());
        }
        let hooks = Hooks::new(dock);
        app.sync(true)?;
        if has("--settings") && !app.hidden {
            app.open_settings()?
        }
        if app.c.auto_hide {
            timer(dock, 3, 1400)
        }
        let mut m = MSG::default();
        loop {
            let result = GetMessageW(&mut m, null_mut(), 0, 0);
            if result < 0 {
                return Err(io::Error::last_os_error().into());
            }
            if result == 0 || !app.handle(&m)? {
                break;
            }
        }
        if app.dirty {
            app.save()
        }
        drop(hooks);
        app.session.end()?;
        DestroyWindow(tray);
        if hot {
            UnregisterHotKey(dock, 1);
        }
        DestroyWindow(panel);
        DestroyWindow(dock);
        CoUninitialize();
    }
    Ok(())
}
fn main() {
    std::panic::set_hook(Box::new(|p| log(&p.to_string())));
    if let Err(e) = run() {
        log(&e.to_string());
        std::process::exit(1)
    }
}
