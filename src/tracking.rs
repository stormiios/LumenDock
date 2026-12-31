use super::*;
use std::sync::atomic::{AtomicIsize, Ordering};
static TARGET: AtomicIsize = AtomicIsize::new(0);
pub const REFRESH: u32 = WM_APP + 3;
pub struct Hooks(Vec<HWINEVENTHOOK>);
impl Hooks {
    pub fn new(h: HWND) -> Self {
        TARGET.store(h as isize, Ordering::Relaxed);
        let mut hooks = Vec::new();
        for (a, b) in [
            (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
            (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
            (EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE),
            (EVENT_SYSTEM_MOVESIZEEND, EVENT_SYSTEM_MOVESIZEEND),
            (EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED),
        ] {
            // SAFETY: Static callback, out-of-context delivery to this thread. Hooks are released in Drop.
            unsafe {
                let hook = SetWinEventHook(
                    a,
                    b,
                    null_mut(),
                    Some(event),
                    0,
                    0,
                    WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
                );
                if hook.is_null() {
                    check(0, "SetWinEventHook");
                } else {
                    hooks.push(hook)
                }
            }
        }
        Self(hooks)
    }
}
impl Drop for Hooks {
    fn drop(&mut self) {
        TARGET.store(0, Ordering::Relaxed);
        for h in self.0.drain(..) {
            // SAFETY: Each hook belongs to this thread and is unhooked once.
            unsafe {
                check(UnhookWinEvent(h), "UnhookWinEvent");
            }
        }
    }
}
unsafe extern "system" fn event(
    _: HWINEVENTHOOK,
    e: u32,
    h: HWND,
    obj: i32,
    child: i32,
    _: u32,
    _: u32,
) {
    let target = TARGET.load(Ordering::Relaxed) as HWND;
    if target.is_null() || h.is_null() || (e != EVENT_SYSTEM_FOREGROUND && (obj != 0 || child != 0))
    {
        return;
    }
    // SAFETY: Win32 validates these opaque handles. We post only an integer notification to avoid reentrant mutation.
    unsafe {
        if e == EVENT_SYSTEM_FOREGROUND || e == EVENT_OBJECT_DESTROY || GetAncestor(h, GA_ROOT) == h
        {
            check(PostMessageW(target, REFRESH, e as usize, 0), "Post refresh");
        }
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub path: String,
    pub windows: Vec<HWND>,
    pub pinned: bool,
}
impl Item {
    pub fn new(path: String) -> Self {
        Self {
            path,
            windows: vec![],
            pinned: true,
        }
    }
}
pub fn items(c: &Config, preview: bool) -> Vec<Item> {
    let mut items = vec![Item::new(String::new())];
    items.extend(
        if preview {
            preview_paths(c)
        } else {
            c.pins.clone()
        }
        .into_iter()
        .map(Item::new),
    );
    if !preview {
        // SAFETY: EnumWindows invokes enumerate synchronously on this thread with our exclusive vector pointer.
        unsafe {
            check(
                EnumWindows(Some(enumerate), (&mut items as *mut Vec<Item>) as isize),
                "EnumWindows",
            );
        }
        let pins = items.iter().take_while(|v| v.pinned).count();
        items[pins..].sort_by_cached_key(|v| v.path.to_lowercase());
    }
    items
}
unsafe extern "system" fn enumerate(h: HWND, param: isize) -> i32 {
    // SAFETY: param is valid only during EnumWindows. Handles are checked by Windows, buffers have explicit capacities.
    unsafe {
        if IsWindowVisible(h) == 0 || GetWindowTextLengthW(h) == 0 || h == GetShellWindow() {
            return 1;
        }
        let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
        if ex & WS_EX_APPWINDOW == 0
            && (!GetWindow(h, GW_OWNER).is_null()
                || ex & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE) != 0)
        {
            return 1;
        }
        let mut cloaked = 0u32;
        let hr = DwmGetWindowAttribute(
            h,
            DWMWA_CLOAKED as u32,
            (&mut cloaked as *mut u32).cast(),
            4,
        );
        if hr < 0 {
            log(&format!("DWM cloak lookup {hr:x}"))
        }
        if cloaked != 0 {
            return 1;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(h, &mut pid);
        if pid == 0 || pid == GetCurrentProcessId() {
            return 1;
        }
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        let mut buf = [0u16; 4096];
        let mut n = buf.len() as u32;
        let path = if process.is_null() {
            check(0, "Window process unavailable");
            format!("#{}", h as usize)
        } else {
            let ok = QueryFullProcessImageNameW(process, 0, buf.as_mut_ptr(), &mut n);
            check(ok, "Query process image");
            CloseHandle(process);
            if ok == 0 {
                format!("#{}", h as usize)
            } else {
                String::from_utf16_lossy(&buf[..n as usize])
            }
        };
        let items = &mut *(param as *mut Vec<Item>);
        if let Some(a) = items
            .iter_mut()
            .find(|a| a.path.eq_ignore_ascii_case(&path))
        {
            a.windows.push(h)
        } else {
            items.push(Item {
                path,
                windows: vec![h],
                pinned: false,
            })
        }
        1
    }
}
#[derive(PartialEq, Debug)]
pub enum Action {
    Restore,
    Minimize,
    Focus,
}
pub fn action(minimized: bool, active: bool) -> Action {
    if minimized {
        Action::Restore
    } else if active {
        Action::Minimize
    } else {
        Action::Focus
    }
}
pub fn focus(h: HWND, active: bool) {
    // SAFETY: Only a still-existing top-level HWND is acted on, using nonblocking show requests.
    unsafe {
        if IsWindow(h) == 0 {
            return;
        }
        match action(IsIconic(h) != 0, active) {
            Action::Minimize => {
                check(ShowWindowAsync(h, SW_MINIMIZE), "Minimize");
                return;
            }
            Action::Restore => {
                check(ShowWindowAsync(h, SW_RESTORE), "Restore");
            }
            Action::Focus => {}
        }
        if SetForegroundWindow(h) == 0 {
            log("Windows refused foreground activation")
        }
    }
}
pub fn launch(path: &str) -> bool {
    // SAFETY: All strings and input arrays remain alive for their calls. Ctrl+Esc opens Start.
    unsafe {
        if path.is_empty() {
            let inputs = [
                (VK_CONTROL, 0),
                (VK_ESCAPE, 0),
                (VK_ESCAPE, KEYEVENTF_KEYUP),
                (VK_CONTROL, KEYEVENTF_KEYUP),
            ]
            .map(|(key, flags)| INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: key,
                        dwFlags: flags,
                        ..Default::default()
                    },
                },
            });
            return check(
                (SendInput(4, inputs.as_ptr(), size_of::<INPUT>() as i32) == 4) as i32,
                "Start",
            );
        }
        let code = ShellExecuteW(
            null_mut(),
            null(),
            wide(path).as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        ) as isize;
        if code <= 32 {
            log(&format!("ShellExecute {code}: {path}"));
            false
        } else {
            true
        }
    }
}
pub struct Screen {
    pub work: RECT,
    pub bounds: RECT,
    pub dpi: f32,
    pub primary: bool,
}
pub fn screens() -> Vec<Screen> {
    unsafe extern "system" fn collect(m: HMONITOR, _: HDC, _: *mut RECT, p: isize) -> i32 {
        let mut mi = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let (mut x, mut y) = (96, 96);
        // SAFETY: The system supplies a monitor, and p points to the live vector in screens.
        unsafe {
            if check(GetMonitorInfoW(m, &mut mi), "GetMonitorInfo") {
                if GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y) < 0 {
                    log("Monitor DPI unavailable");
                    x = 96
                }
                (*(p as *mut Vec<Screen>)).push(Screen {
                    work: mi.rcWork,
                    bounds: mi.rcMonitor,
                    dpi: x as f32 / 96.,
                    primary: mi.dwFlags & 1 != 0,
                })
            }
        }
        1
    }
    let mut v = Vec::<Screen>::new();
    // SAFETY: Synchronous enumeration with a pointer to the vector above, no concurrent access.
    unsafe {
        check(
            EnumDisplayMonitors(
                null_mut(),
                null(),
                Some(collect),
                (&mut v as *mut Vec<Screen>) as isize,
            ),
            "Monitor enumeration",
        );
    }
    v.sort_by_key(|m| (!m.primary, m.bounds.left, m.bounds.top));
    v
}
pub fn fullscreen(h: HWND, b: RECT) -> bool {
    let mut r = RECT::default();
    // SAFETY: RECT storage is local, opaque foreground handle may become invalid and is checked.
    unsafe {
        if h.is_null() || h == GetShellWindow() {
            return false;
        }
        let mut class = [0u16; 64];
        let len = GetClassNameW(h, class.as_mut_ptr(), 64);
        !matches!(
            String::from_utf16_lossy(&class[..len as usize]).as_str(),
            "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
        ) && (IsZoomed(h) == 0 || GetWindowLongW(h, GWL_STYLE) as u32 & WS_CAPTION == 0)
            && IsIconic(h) == 0
            && GetWindowRect(h, &mut r) != 0
            && r.left <= b.left
            && r.right >= b.right
            && r.top <= b.top
            && r.bottom >= b.bottom
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn window_actions() {
        assert_eq!(action(true, false), Action::Restore);
        assert_eq!(action(false, true), Action::Minimize);
        assert_eq!(action(false, false), Action::Focus)
    }
}
