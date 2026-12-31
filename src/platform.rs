use super::*;
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const VALUE: &str = "LumenDock.Portable";
pub fn startup(enable: Option<bool>) -> io::Result<bool> {
    let key = wide(RUN);
    let name = wide(VALUE);
    let expected = wide(&format!(
        "\"{}\" --native",
        std::env::current_exe()?.display()
    ));
    let mut data = vec![0u16; 32768];
    let mut len = (data.len() * 2) as u32;
    // SAFETY: HKEY_CURRENT_USER is predefined, strings are terminated, sizes are in bytes. Only our matching command may be removed.
    unsafe {
        let status = RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            data.as_mut_ptr().cast(),
            &mut len,
        );
        let exists = status == ERROR_SUCCESS;
        if !exists && status != ERROR_FILE_NOT_FOUND {
            return Err(io::Error::from_raw_os_error(status as i32));
        }
        if exists && data[..len as usize / 2] != expected {
            return Err(io::Error::other(
                "A different startup command already owns LumenDock.Portable. Left unchanged.",
            ));
        }
        let Some(want) = enable else {
            return Ok(exists);
        };
        if exists == want {
            return Ok(exists);
        }
        let status = if want {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                REG_SZ,
                expected.as_ptr().cast(),
                (expected.len() * 2) as u32,
            )
        } else {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr())
        };
        if status != ERROR_SUCCESS {
            return Err(io::Error::from_raw_os_error(status as i32));
        }
        Ok(want)
    }
}
pub fn preferences() -> (bool, bool) {
    let mut contrast = HIGHCONTRASTW {
        cbSize: size_of::<HIGHCONTRASTW>() as u32,
        ..Default::default()
    };
    let mut motion = 1i32;
    let mut transparent = 1u32;
    let mut bytes = 4;
    // SAFETY: Win32 writes only the documented output structures and the single DWORD.
    unsafe {
        check(
            SystemParametersInfoW(
                SPI_GETHIGHCONTRAST,
                contrast.cbSize,
                (&mut contrast as *mut HIGHCONTRASTW).cast(),
                0,
            ),
            "High contrast",
        );
        check(
            SystemParametersInfoW(
                SPI_GETCLIENTAREAANIMATION,
                0,
                (&mut motion as *mut i32).cast(),
                0,
            ),
            "Motion",
        );
        let code = RegGetValueW(
            HKEY_CURRENT_USER,
            wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize").as_ptr(),
            wide("EnableTransparency").as_ptr(),
            RRF_RT_REG_DWORD,
            null_mut(),
            (&mut transparent as *mut u32).cast(),
            &mut bytes,
        );
        if code != 0 && code != ERROR_FILE_NOT_FOUND {
            log(&format!("Transparency preference {code}"))
        }
    }
    (
        transparent == 0 || contrast.dwFlags & HCF_HIGHCONTRASTON != 0,
        motion == 0,
    )
}
pub fn notice(s: &str) {
    log(s);
    // SAFETY: Both nul-terminated strings live through the modal call.
    unsafe {
        MessageBoxW(
            null_mut(),
            wide(s).as_ptr(),
            wide("Lumen").as_ptr(),
            MB_ICONWARNING,
        );
    }
}
pub fn timer(h: HWND, id: usize, ms: u32) {
    // SAFETY: Window-owned UI timer, no function pointer or borrowed state.
    unsafe {
        check((SetTimer(h, id, ms, None) != 0) as i32, "SetTimer");
    }
}
pub fn menu(h: HWND, entries: &[(u32, String)]) -> u32 {
    // SAFETY: All menu strings are copied by Win32. DestroyMenu releases the locally created popup after tracking.
    unsafe {
        let m = CreatePopupMenu();
        if m.is_null() {
            check(0, "CreatePopupMenu");
            return 0;
        }
        for (id, s) in entries {
            check(
                AppendMenuW(
                    m,
                    if *id == 0 { MF_SEPARATOR } else { MF_STRING },
                    *id as usize,
                    wide(&s.replace('&', "&&")).as_ptr(),
                ),
                "AppendMenu",
            );
        }
        let mut p = POINT::default();
        GetCursorPos(&mut p);
        SetForegroundWindow(h);
        let cmd = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, p.x, p.y, 0, h, null()) as u32;
        DestroyMenu(m);
        cmd
    }
}
pub fn title(h: HWND) -> String {
    let mut b = [0u16; 128];
    // SAFETY: Output capacity matches the local buffer.
    let n = unsafe { GetWindowTextW(h, b.as_mut_ptr(), 128) };
    String::from_utf16_lossy(&b[..n as usize])
}
pub fn show(h: HWND, visible: bool) {
    // SAFETY: ShowWindow returns the prior visibility; this handle is owned by our UI thread.
    unsafe {
        ShowWindow(h, if visible { SW_SHOWNOACTIVATE } else { SW_HIDE });
    }
}
pub fn foreground() -> HWND {
    // SAFETY: Returns a borrowed, nullable opaque window handle.
    unsafe { GetForegroundWindow() }
}
pub fn watch_leave(h: HWND) {
    let mut t = TRACKMOUSEEVENT {
        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
        dwFlags: TME_LEAVE,
        hwndTrack: h,
        dwHoverTime: 0,
    };
    // SAFETY: The system copies the request during this call.
    unsafe {
        check(TrackMouseEvent(&mut t), "TrackMouseEvent");
    }
}
