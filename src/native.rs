//! A temporary, journalled Windows auto-hide session. Explorer remains running.
use super::*;
use std::{fs, process::Command};
fn journal() -> std::path::PathBuf {
    folder().join("autohide-session.json")
}
fn query() -> io::Result<(APPBARDATA, u32)> {
    // SAFETY: FindWindow returns a borrowed shell HWND. The structure lives through both shell calls.
    unsafe {
        let h = FindWindowW(wide("Shell_TrayWnd").as_ptr(), null());
        if h.is_null() {
            return Err(io::Error::other("Windows taskbar is not available"));
        }
        let mut data = APPBARDATA {
            cbSize: size_of::<APPBARDATA>() as u32,
            hWnd: h,
            ..Default::default()
        };
        let state = SHAppBarMessage(ABM_GETSTATE, &mut data) as u32;
        Ok((data, state))
    }
}
fn bar_visibility(visible: bool) -> io::Result<()> {
    let h = query()?.0.hWnd;
    // SAFETY: Only the shell's validated primary taskbar is targeted. Asynchronous requests avoid blocking Explorer's UI thread.
    unsafe {
        let mut pid = 0;
        let mut shell = 0;
        GetWindowThreadProcessId(h, &mut pid);
        GetWindowThreadProcessId(GetShellWindow(), &mut shell);
        if shell == 0 || pid != shell {
            return Err(io::Error::other("Taskbar owner changed"));
        }
        if (IsWindowVisible(h) != 0) == visible {
            return Ok(());
        }
        if ShowWindowAsync(h, if visible { SW_SHOWNOACTIVATE } else { SW_HIDE }) == 0 {
            return Err(io::Error::last_os_error());
        }
        for _ in 0..25 {
            if (IsWindowVisible(h) != 0) == visible {
                return Ok(());
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
    Err(io::Error::other("Taskbar visibility request timed out"))
}
fn toggle(enabled: bool) -> io::Result<()> {
    let (mut data, state) = query()?;
    if (state & ABS_AUTOHIDE != 0) == enabled {
        return Ok(());
    }
    data.lParam = (if enabled {
        state | ABS_AUTOHIDE
    } else {
        state & !ABS_AUTOHIDE
    }) as isize;
    // SAFETY: Only the documented auto-hide state is changed for the system taskbar.
    unsafe {
        if SHAppBarMessage(ABM_SETSTATE, &mut data) == 0 {
            return Err(io::Error::other("Windows refused the auto-hide request"));
        }
    }
    for _ in 0..10 {
        if (query()?.1 & ABS_AUTOHIDE != 0) == enabled {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    Err(io::Error::other(
        "Windows did not confirm the taskbar state",
    ))
}
#[derive(serde::Serialize, serde::Deserialize)]
struct Backup {
    worker: u32,
    original: u32,
    #[serde(default)]
    was_visible: bool,
}
pub fn recover(pid: Option<u32>) -> io::Result<()> {
    let path = journal();
    let bytes = match fs::read(&path) {
        Ok(b) => b,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    let record: Backup = serde_json::from_slice(&bytes)?;
    if pid.is_some_and(|id| id != record.worker) {
        return Ok(());
    }
    if record.was_visible {
        bar_visibility(true)?;
    }
    toggle(record.original & ABS_AUTOHIDE != 0)?;
    fs::remove_file(path)
}
#[derive(Default)]
pub struct Session {
    pub active: bool,
    pub revealing: bool,
    managed: bool,
}
impl Session {
    pub fn begin(&mut self, dock: HWND, tray: HWND) -> io::Result<()> {
        if self.active {
            return Ok(());
        }
        // SAFETY: Both handles belong to the UI thread. Do not change Windows before both real popups are visible.
        unsafe {
            if IsWindowVisible(dock) == 0 || IsWindowVisible(tray) == 0 {
                return Err(io::Error::other("Capsule readiness check failed"));
            }
        }
        let (data, original) = query()?;
        // SAFETY: Both windows are checked on the same monitor. Leave another display's taskbar intact.
        let was_visible = unsafe {
            IsWindowVisible(data.hWnd) != 0
                && MonitorFromWindow(data.hWnd, MONITOR_DEFAULTTONEAREST)
                    == MonitorFromWindow(dock, MONITOR_DEFAULTTONEAREST)
        };
        if !was_visible {
            return Err(io::Error::other(
                "Replacement requires the primary taskbar display. Use preview on other displays.",
            ));
        }
        {
            let backup = Backup {
                worker: std::process::id(),
                original,
                was_visible,
            };
            let temp = journal().with_extension("tmp");
            let mut file = fs::File::create(&temp)?;
            file.write_all(&serde_json::to_vec(&backup)?)?;
            file.sync_all()?;
            drop(file);
            fs::rename(temp, journal())?;
            toggle(true)?;
            bar_visibility(false)?;
        }
        self.managed = true;
        self.active = true;
        Ok(())
    }
    pub fn enforce(&self) -> io::Result<()> {
        if self.active && self.managed && !self.revealing {
            bar_visibility(false)?;
        }
        Ok(())
    }
    pub fn reveal(&mut self) -> io::Result<()> {
        if self.managed {
            bar_visibility(true)?;
            self.revealing = true
        }
        Ok(())
    }
    pub fn end(&mut self) -> io::Result<()> {
        recover(Some(std::process::id()))?;
        self.active = false;
        self.managed = false;
        self.revealing = false;
        Ok(())
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        if let Err(e) = self.end() {
            log(&format!("Auto-hide rollback: {e}"))
        }
    }
}
pub fn supervise(args: &[String]) -> io::Result<()> {
    let mut child = Command::new(std::env::current_exe()?)
        .args(args)
        .arg("--worker")
        .spawn()?;
    let result = child.wait();
    recover(Some(child.id()))?;
    if !result?.success() {
        return Err(io::Error::other("Glass worker failed"));
    }
    Ok(())
}
pub fn take_lock() -> io::Result<HANDLE> {
    // SAFETY: The unnamed security descriptor uses user defaults. A process-lifetime named object excludes duplicate workers.
    unsafe {
        let lock = CreateMutexW(null(), 0, wide("Local\\Lumen.Dual.02").as_ptr());
        if lock.is_null() {
            return Err(io::Error::last_os_error());
        }
        if GetLastError() == ERROR_ALREADY_EXISTS {
            CloseHandle(lock);
            return Err(io::Error::other("Already running"));
        }
        Ok(lock)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn state_journal_roundtrip() {
        for original in [0, 1, 2, 3] {
            let v = Backup {
                original,
                worker: 37,
                was_visible: true,
            };
            let b: Backup = serde_json::from_slice(&serde_json::to_vec(&v).unwrap()).unwrap();
            assert_eq!(b.original, original);
            assert_eq!(b.worker, 37)
        }
    }
}
