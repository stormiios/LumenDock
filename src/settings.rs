use super::*;

pub const W: i32 = 460;
pub const H: i32 = 544;
#[derive(Default)]
pub struct Panel {
    pub behavior: bool,
    pub drag: Option<usize>,
    pub start: bool,
    pub open: bool,
}
impl Panel {
    pub fn open(&mut self, h: HWND, s: &Screen) {
        self.start = startup(None).unwrap_or_else(|e| {
            notice(&e.to_string());
            false
        });
        self.open = true;
        let r = s.work;
        let d = s.dpi;
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: px(W as f32, d),
            bottom: px(H as f32, d),
        };
        // SAFETY: Settings HWND belongs to this thread. Compute the nonclient margins using its matching style.
        unsafe {
            check(
                AdjustWindowRectExForDpi(
                    &mut rect,
                    WS_CAPTION | WS_SYSMENU,
                    0,
                    WS_EX_TOOLWINDOW,
                    (d * 96.) as u32,
                ),
                "Panel size",
            );
            let w = rect.right - rect.left;
            let height = rect.bottom - rect.top;
            check(
                SetWindowPos(
                    h,
                    HWND_TOP,
                    (r.left + r.right - w) / 2,
                    r.top + ((r.bottom - r.top - height - 120) / 2).max(0),
                    w,
                    height,
                    SWP_SHOWWINDOW,
                ),
                "Open settings",
            );
            SetForegroundWindow(h);
            InvalidateRect(h, null(), 0);
        }
    }
    pub fn click(&mut self, h: HWND, x: i32, y: i32, c: &mut Config, monitors: usize) {
        if (63..102).contains(&y) {
            self.behavior = x >= 230;
            return;
        }
        if y >= 488 {
            if x < 205 {
                *c = Config::default();
                if let Err(e) = startup(Some(false)) {
                    notice(&e.to_string())
                } else {
                    self.start = false
                }
            }
            if x >= 330 {
                self.open = false;
                show(h, false)
            }
            return;
        }
        if self.behavior {
            if (118..406).contains(&y) && x >= 24 {
                match (y - 118) / 48 {
                    0 => match startup(Some(!self.start)) {
                        Ok(v) => self.start = v,
                        Err(e) => notice(&e.to_string()),
                    },
                    1 => c.auto_hide = !c.auto_hide,
                    2 => c.fullscreen = !c.fullscreen,
                    3 => c.reduced = !c.reduced,
                    4 => c.sampled = !c.sampled,
                    _ => c.monitor = (c.monitor.min(monitors) + 1) % monitors.max(1),
                }
            }
        } else if (116..172).contains(&y) && (20..440).contains(&x) {
            c.preset(((x - 20) / 84) as usize)
        } else if (181..471).contains(&y) && (193..=400).contains(&x) {
            self.drag = Some(((y - 181) / 29) as usize);
            // SAFETY: Mouse capture belongs to our visible panel until release or capture change.
            unsafe {
                SetCapture(h);
            }
            self.slide(x, c)
        }
    }
    pub fn slide(&self, x: i32, c: &mut Config) {
        if let Some(i) = self.drag {
            let (_, a, b) = FIELDS[i];
            c.values[i] = a + ((x - 202).clamp(0, 186) * (b - a) + 93) / 186;
            c.validate()
        }
    }
    pub fn paint(&self, h: HWND, c: &Config) {
        let mut ps = PAINTSTRUCT::default();
        // SAFETY: BeginPaint/EndPaint are paired, compatible DC and bitmap are scoped and every selected object is restored before deletion.
        unsafe {
            let dst = BeginPaint(h, &mut ps);
            if dst.is_null() {
                check(0, "BeginPaint");
                return;
            }
            let d = GetDpiForWindow(h) as f32 / 96.;
            let sc = |v: i32| px(v as f32, d);
            let dc = CreateCompatibleDC(dst);
            let bmp = CreateCompatibleBitmap(dst, sc(W), sc(H));
            if dc.is_null() || bmp.is_null() {
                check(0, "Panel buffer");
                if !dc.is_null() {
                    DeleteDC(dc);
                }
                if !bmp.is_null() {
                    DeleteObject(bmp);
                }
                EndPaint(h, &ps);
                return;
            }
            let old = SelectObject(dc, bmp);
            let pen = SelectObject(dc, GetStockObject(NULL_PEN));
            SetBkMode(dc, TRANSPARENT as i32);
            let rect = |x, y, w, ht, r, col| {
                let brush = CreateSolidBrush(col);
                let prev = SelectObject(dc, brush);
                RoundRect(
                    dc,
                    sc(x),
                    sc(y),
                    sc(x + w) + 1,
                    sc(y + ht) + 1,
                    sc(r),
                    sc(r),
                );
                SelectObject(dc, prev);
                DeleteObject(brush);
            };
            let label = |x, y, w, ht, s: &str, sz, weight, col, align| {
                let font = CreateFontW(
                    -sc(sz),
                    0,
                    0,
                    0,
                    weight,
                    0,
                    0,
                    0,
                    1,
                    0,
                    0,
                    5,
                    0,
                    wide("Segoe UI Variable Text").as_ptr(),
                );
                let prev = SelectObject(dc, font);
                SetTextColor(dc, col);
                let mut boxr = RECT {
                    left: sc(x),
                    top: sc(y),
                    right: sc(x + w),
                    bottom: sc(y + ht),
                };
                DrawTextW(
                    dc,
                    wide(s).as_ptr(),
                    -1,
                    &mut boxr,
                    DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | align,
                );
                SelectObject(dc, prev);
                DeleteObject(font);
            };
            let (bg, card, on, fg, muted, accent) =
                (0x1b1917, 0x282523, 0x403b36, 0xfaf8f6, 0xb8afa8, 0xffddab);
            rect(0, 0, W, H, 0, bg);
            label(24, 10, 230, 44, "Lumen", 25, 600, fg, DT_LEFT);
            label(
                245,
                12,
                190,
                40,
                "LIQUID GLASS    /    01",
                11,
                600,
                muted,
                DT_RIGHT,
            );
            rect(20, 63, 420, 39, 17, card);
            for (i, t) in ["Appearance", "Behavior"].iter().enumerate() {
                let x = 23 + i as i32 * 209;
                let sel = self.behavior == (i == 1);
                if sel {
                    rect(x, 66, 205, 33, 13, on)
                }
                label(
                    x,
                    65,
                    205,
                    34,
                    t,
                    14,
                    600,
                    if sel { fg } else { muted },
                    DT_CENTER,
                )
            }
            if !self.behavior {
                for (i, t) in ["Clear", "Smoky", "Obsidian", "Silver", "Minimal"]
                    .iter()
                    .enumerate()
                {
                    let x = 20 + 84 * i as i32;
                    let mut preset = c.clone();
                    preset.preset(i);
                    let sel = preset.values == c.values;
                    rect(x, 116, 80, 54, 17, if sel { on } else { card });
                    rect(
                        x + 23,
                        127,
                        34,
                        10,
                        10,
                        [0xc5bcb2, 0x766c61, 0x090807, 0xf5f1ee, 0x99918a][i],
                    );
                    label(
                        x,
                        139,
                        80,
                        25,
                        t,
                        12,
                        500,
                        if sel { accent } else { fg },
                        DT_CENTER,
                    )
                }
                for (i, (t, a, b)) in FIELDS.iter().enumerate() {
                    let y = 195 + 29 * i as i32;
                    let v = c.values[i];
                    let n = 186 * (v - a) / (b - a);
                    label(25, y - 14, 172, 28, t, 13, 400, fg, DT_LEFT);
                    rect(202, y - 2, 186, 4, 4, on);
                    if n > 0 {
                        rect(202, y - 2, n, 4, 4, accent)
                    }
                    rect(196 + n, y - 6, 12, 12, 12, fg);
                    label(
                        393,
                        y - 14,
                        40,
                        28,
                        &v.to_string(),
                        13,
                        500,
                        muted,
                        DT_RIGHT,
                    );
                }
            } else {
                let values = [self.start, c.auto_hide, c.fullscreen, c.reduced, c.sampled];
                for (i, t) in [
                    "Start with Windows",
                    "Auto-hide dock",
                    "Hide during fullscreen",
                    "Reduce motion",
                    "Sample desktop for optical glass",
                    "Display",
                ]
                .iter()
                .enumerate()
                {
                    let y = 118 + 48 * i as i32;
                    label(25, y, 313, 48, t, 14, 400, fg, DT_LEFT);
                    if i < 5 {
                        let v = values[i];
                        rect(392, y + 13, 40, 22, 22, if v { accent } else { on });
                        rect(
                            if v { 412 } else { 395 },
                            y + 16,
                            16,
                            16,
                            16,
                            if v { bg } else { fg },
                        )
                    } else {
                        label(
                            331,
                            y,
                            102,
                            48,
                            &format!("Monitor  {}", c.monitor.saturating_add(1)),
                            13,
                            600,
                            accent,
                            DT_RIGHT,
                        )
                    }
                }
                label(
                    25,
                    415,
                    415,
                    23,
                    "Sampling reads the strip behind the dock on desktop events.",
                    13,
                    400,
                    muted,
                    DT_LEFT,
                );
                label(
                    25,
                    438,
                    415,
                    23,
                    "It can look stale and excludes the dock from screen captures.",
                    13,
                    400,
                    muted,
                    DT_LEFT,
                );
            }
            rect(24, 479, 412, 1, 0, on);
            label(
                25,
                491,
                185,
                38,
                "Reset to defaults",
                13,
                500,
                muted,
                DT_LEFT,
            );
            rect(334, 493, 102, 34, 16, accent);
            label(334, 491, 102, 36, "Done", 14, 600, bg, DT_CENTER);
            check(
                BitBlt(dst, 0, 0, sc(W), sc(H), dc, 0, 0, SRCCOPY),
                "Panel paint",
            );
            SelectObject(dc, pen);
            SelectObject(dc, old);
            DeleteObject(bmp);
            DeleteDC(dc);
            EndPaint(h, &ps);
        }
    }
}
