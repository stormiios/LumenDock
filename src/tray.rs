use super::*;
use windows_sys::Win32::System::{Power::*, SystemInformation::GetLocalTime};

pub fn battery() -> Option<u8> {
    let mut power = SYSTEM_POWER_STATUS::default();
    // SAFETY: Windows fills the local fixed-size power information buffer.
    unsafe {
        if !check(GetSystemPowerStatus(&mut power), "Battery") {
            return None;
        }
    }
    (power.BatteryFlag & 128 == 0 && power.BatteryLifePercent <= 100)
        .then_some(power.BatteryLifePercent)
}
pub fn width(battery: bool) -> f32 {
    if battery { 246. } else { 208. }
}
pub fn capacity(avail: f32, tw: f32, stride: f32) -> usize {
    ((avail - 2. * (tw + 34.) - 24.) / stride).floor().max(1.) as usize
}
pub fn position(r: RECT, c: &Config, d: f32, w: f32) -> POINT {
    POINT {
        x: r.right - px(w + 34., d),
        y: r.bottom - px((c.values[6] + c.values[9] + 16) as f32, d),
    }
}
pub fn frame(
    c: &Config,
    d: f32,
    power: Option<u8>,
    sample: Option<&Frame>,
    solid: bool,
) -> io::Result<(Frame, u32)> {
    let w = width(power.is_some());
    let mut f = Frame::new(
        px(w + 32., d) as usize,
        px((c.values[6] + 32) as f32, d) as usize,
    );
    f.material(c, d, w, sample, solid);
    // SAFETY: GetLocalTime initializes the entire provided structure.
    let mut now = SYSTEMTIME::default();
    unsafe { GetLocalTime(&mut now) }
    let time = format!("{:02}:{:02}", now.wHour, now.wMinute);
    let date = format!("{:02}.{:02}.{}", now.wDay, now.wMonth, now.wYear);
    let x = w - 33.;
    let light = solid || c.values[1] < 60;
    let mut labels = vec![
        (45., 0., 14, "\u{e70e}", true),
        (80., 0., 17, "\u{e774}", true),
        (114., 0., 17, "\u{e767}", true),
        (x, -8., 13, time.as_str(), false),
        (x, 8., 12, date.as_str(), false),
    ];
    let pct;
    if let Some(p) = power {
        pct = format!("{p}%");
        labels.push((150., 0., 12, pct.as_str(), false))
    }
    let line = if light {
        [49, 49, 49, 49]
    } else {
        [0, 0, 0, 49]
    };
    f.rect(
        (x - 43. - (w + 32.) / 2.) * d,
        0.,
        0.5 * d,
        10. * d,
        0.5 * d,
        line,
    );
    surface::lettering(&mut f, &labels, d, light)?;
    Ok((
        f,
        60035 - now.wSecond as u32 * 1000 - now.wMilliseconds as u32,
    ))
}
fn send(keys: &[(u16, u32)]) {
    let input: Vec<_> = keys
        .iter()
        .map(|&(key, flags)| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: key,
                    dwFlags: flags,
                    ..Default::default()
                },
            },
        })
        .collect();
    // SAFETY: The INPUT array is alive for the call. Each synthesized key-down has a matching key-up.
    unsafe {
        check(
            (SendInput(
                input.len() as u32,
                input.as_ptr(),
                size_of::<INPUT>() as i32,
            ) == input.len() as u32) as i32,
            "Tray shortcut",
        );
    }
}
pub fn shortcut(key: u16) {
    send(&[
        (VK_LWIN, 0),
        (key, 0),
        (key, KEYEVENTF_KEYUP),
        (VK_LWIN, KEYEVENTF_KEYUP),
    ]);
}
pub fn volume(up: bool) {
    let key = if up { VK_VOLUME_UP } else { VK_VOLUME_DOWN };
    send(&[(key, 0), (key, KEYEVENTF_KEYUP)])
}
pub fn click(x: f32, power: bool) {
    if x < 62. {
        shortcut(b'B' as u16)
    } else if x < 97. {
        if !launch("ms-settings:network-status") {
            notice("Network settings could not open")
        }
    } else if x < width(power) - 76. {
        shortcut(b'A' as u16)
    } else {
        shortcut(b'N' as u16)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn separated_at_various_scales() {
        let c = Config::default();
        for size in [720., 1024., 1280., 1920., 2560.] {
            for battery in [false, true] {
                let tw = width(battery);
                let n = capacity(size, tw, pitch(&c));
                let right = (size + config::width(n, &c)) / 2.;
                assert!(right + 12. < size - tw - 18.);
            }
        }
    }
    #[test]
    fn tray_inset() {
        let c = Config::default();
        let r = RECT {
            left: 0,
            right: 2560,
            top: 0,
            bottom: 1440,
        };
        let p = position(r, &c, 1., 208.);
        assert_eq!(p.x + 16 + 208, 2542);
        assert_eq!(p.y + 16 + 54, 1428);
    }
}
