use super::*;
pub struct Dib {
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
    w: usize,
    h: usize,
}
impl Dib {
    fn new(w: usize, h: usize) -> io::Result<Self> {
        let mut info = BITMAPINFO::default();
        info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = w as i32;
        info.bmiHeader.biHeight = -(h as i32);
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        // SAFETY: Dimensions come from bounded screen rectangles. The top-down 32-bit DIB owns w*h*4 bytes until Drop.
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            if dc.is_null() {
                return Err(io::Error::last_os_error());
            }
            let mut bits = null_mut();
            let bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if bmp.is_null() {
                let e = io::Error::last_os_error();
                DeleteDC(dc);
                return Err(e);
            }
            let old = SelectObject(dc, bmp);
            if old.is_null() {
                DeleteObject(bmp);
                DeleteDC(dc);
                return Err(io::Error::other("DIB selection failed"));
            }
            Ok(Self {
                dc,
                bmp,
                old,
                bits: bits.cast(),
                w,
                h,
            })
        }
    }
    fn read(&self) -> Frame {
        // SAFETY: The GDI writes are flushed before copying the complete DIB into Rust storage.
        unsafe {
            check(GdiFlush(), "GdiFlush");
            Frame {
                w: self.w,
                h: self.h,
                data: std::slice::from_raw_parts(self.bits.cast(), self.w * self.h).to_vec(),
            }
        }
    }
}
impl Drop for Dib {
    fn drop(&mut self) {
        // SAFETY: Restore the original bitmap before releasing our two owned handles.
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bmp);
            DeleteDC(self.dc);
        }
    }
}
pub fn present(hwnd: HWND, pos: POINT, f: &Frame, a: u8) -> io::Result<()> {
    let b = Dib::new(f.w, f.h)?;
    // SAFETY: Matching allocation sizes, independent storage and all arguments remain valid through the synchronous call.
    unsafe {
        std::ptr::copy_nonoverlapping(f.data.as_ptr().cast(), b.bits, f.data.len() * 4);
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: a,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        if UpdateLayeredWindow(
            hwnd,
            null_mut(),
            &pos,
            &SIZE {
                cx: f.w as i32,
                cy: f.h as i32,
            },
            b.dc,
            &POINT::default(),
            0,
            &blend,
            ULW_ALPHA,
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}
pub fn sample(pos: POINT, w: usize, h: usize) -> io::Result<Frame> {
    let b = Dib::new(w, h)?;
    // SAFETY: Screen DC is borrowed on the UI thread only for this one bounded rectangle and released immediately.
    unsafe {
        let dc = GetDC(null_mut());
        if dc.is_null() {
            return Err(io::Error::last_os_error());
        }
        let ok = BitBlt(
            b.dc,
            0,
            0,
            w as i32,
            h as i32,
            dc,
            pos.x,
            pos.y,
            SRCCOPY | CAPTUREBLT,
        );
        let e = io::Error::last_os_error();
        ReleaseDC(null_mut(), dc);
        if ok == 0 {
            return Err(e);
        }
    }
    let mut f = b.read();
    for p in &mut f.data {
        p[3] = 255
    }
    Ok(f)
}
pub fn icon(path: &str, hwnd: HWND) -> io::Result<Frame> {
    let b = Dib::new(64, 64)?;
    // SAFETY: Shell returns an owned icon. Window icons are borrowed and used only synchronously. No foreign pointer is dereferenced.
    unsafe {
        let mut info = SHFILEINFOW::default();
        let mut handle = 0;
        if !hwnd.is_null() {
            SendMessageTimeoutW(
                hwnd,
                WM_GETICON,
                ICON_BIG as usize,
                144,
                SMTO_ABORTIFHUNG | SMTO_BLOCK,
                35,
                &mut handle,
            );
        }
        let owned = handle == 0;
        let mut extracted = null_mut();
        if owned
            && SHDefExtractIconW(wide(path).as_ptr(), 0, 0, &mut extracted, null_mut(), 64) == 0
            && !extracted.is_null()
        {
            handle = extracted as usize
        } else if owned {
            let mut ok = SHGetFileInfoW(
                wide(path).as_ptr(),
                0,
                &mut info,
                size_of::<SHFILEINFOW>() as u32,
                SHGFI_ICON | SHGFI_LARGEICON,
            );
            if ok == 0 {
                log(&format!("No shell icon for {path}"));
                ok = SHGetFileInfoW(
                    wide("fallback.exe").as_ptr(),
                    128,
                    &mut info,
                    size_of::<SHFILEINFOW>() as u32,
                    SHGFI_ICON | SHGFI_USEFILEATTRIBUTES,
                )
            }
            if ok == 0 {
                return Err(io::Error::other("Shell icon unavailable"));
            }
            handle = info.hIcon as usize
        }
        std::ptr::write_bytes(b.bits, 0, 64 * 64 * 4);
        let ok = DrawIconEx(
            b.dc,
            0,
            0,
            handle as HICON,
            64,
            64,
            0,
            null_mut(),
            DI_NORMAL,
        );
        if owned {
            DestroyIcon(handle as HICON);
        }
        if ok == 0 {
            return Err(io::Error::other("DrawIconEx failed"));
        }
        let mut f = b.read();
        if f.data.iter().all(|p| p[3] == 0) {
            for p in &mut f.data {
                if *p != [0; 4] {
                    p[3] = 255
                }
            }
        }
        Ok(f)
    }
}

/// Rasterize a grayscale glyph mask into the capsule. GDI's text calls do not preserve DIB alpha.
pub fn lettering(
    f: &mut Frame,
    labels: &[(f32, f32, i32, &str, bool)],
    d: f32,
    light: bool,
) -> io::Result<()> {
    let d = d * 2.;
    let b = Dib::new(f.w * 2, f.h * 2)?;
    // SAFETY: The mask owns its bits, GDI has exclusive access until GdiFlush in read(), fonts are restored before deletion.
    unsafe {
        std::ptr::write_bytes(b.bits, 0, f.data.len() * 16);
        SetTextColor(b.dc, 0xffffff);
        SetBkMode(b.dc, TRANSPARENT as i32);
        for &(x, y, sz, text, symbol) in labels {
            let font = CreateFontW(
                -px(sz as f32, d),
                0,
                0,
                0,
                if symbol { 400 } else { 550 },
                0,
                0,
                0,
                1,
                0,
                0,
                ANTIALIASED_QUALITY as u32,
                0,
                wide(if symbol {
                    "Segoe Fluent Icons"
                } else {
                    "Segoe UI"
                })
                .as_ptr(),
            );
            if font.is_null() {
                return Err(io::Error::last_os_error());
            }
            let old = SelectObject(b.dc, font);
            let center = px(x, d);
            let mid = f.h as i32 + px(y, d);
            let mut r = RECT {
                left: center - 100,
                top: mid - 50,
                right: center + 100,
                bottom: mid + 50,
            };
            let result = DrawTextW(
                b.dc,
                wide(text).as_ptr(),
                -1,
                &mut r,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_NOCLIP,
            );
            SelectObject(b.dc, old);
            DeleteObject(font);
            if result == 0 {
                return Err(io::Error::other("Tray glyph failed"));
            }
        }
    }
    let mask = b.read();
    for (i, dst) in f.data.iter_mut().enumerate() {
        let k = 2 * (i % f.w) + 2 * (i / f.w) * mask.w;
        let sum: u16 = [k, k + 1, k + mask.w, k + mask.w + 1]
            .into_iter()
            .map(|p| mask.data[p][1] as u16)
            .sum();
        let a = ((sum + 2) / 4) as u8;
        if a == 0 {
            continue;
        }
        let v = if light { a } else { a / 10 };
        *dst = glass::over(*dst, [v, v, v, a]);
    }
    Ok(())
}

/// Decode the user's wallpaper with Windows' image codecs. Only the bottom band is retained.
pub fn wallpaper(w: usize, h: usize, band: usize) -> io::Result<Frame> {
    use std::result::Result::Ok;
    use windows_sys::Win32::Graphics::GdiPlus::*;
    let b = Dib::new(w, band)?;
    let mut path = [0u16; 32768];
    // SAFETY: Each GDI+ handle is disposed before shutdown, including on codec failure. The system writes at most path.len() UTF-16 units.
    unsafe {
        if SystemParametersInfoW(
            SPI_GETDESKWALLPAPER,
            path.len() as u32,
            path.as_mut_ptr().cast(),
            0,
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        let mut token = 0;
        let input = GdiplusStartupInput {
            GdiplusVersion: 1,
            SuppressExternalCodecs: 1,
            ..Default::default()
        };
        if GdiplusStartup(&mut token, &input, null_mut()) != 0 {
            return Err(io::Error::other("GDI+ startup"));
        }
        let mut img = null_mut();
        let mut gfx = null_mut();
        let result = (|| {
            if GdipLoadImageFromFile(path.as_ptr(), &mut img) != 0
                || GdipCreateFromHDC(b.dc, &mut gfx) != 0
            {
                return Err(io::Error::other("Wallpaper codec"));
            }
            let (mut iw, mut ih) = (0, 0);
            if GdipGetImageWidth(img, &mut iw) != 0
                || GdipGetImageHeight(img, &mut ih) != 0
                || iw == 0
                || ih == 0
            {
                return Err(io::Error::other("Wallpaper size"));
            }
            let scale = (w as f64 / iw as f64).max(h as f64 / ih as f64);
            let sw = (w as f64 / scale).round() as i32;
            let sh = (h as f64 / scale).round() as i32;
            let bh = (band as f64 / scale).round() as i32;
            if GdipDrawImageRectRectI(
                gfx,
                img,
                0,
                0,
                w as i32,
                band as i32,
                (iw as i32 - sw) / 2,
                (ih as i32 - sh) / 2 + sh - bh,
                sw,
                bh,
                UnitPixel,
                null(),
                0,
                null_mut(),
            ) != 0
            {
                return Err(io::Error::other("Wallpaper draw"));
            }
            Ok(())
        })();
        if !gfx.is_null() {
            GdipDeleteGraphics(gfx);
        }
        if !img.is_null() {
            GdipDisposeImage(img);
        }
        GdiplusShutdown(token);
        result?;
    }
    let mut f = b.read();
    for p in &mut f.data {
        p[3] = 255
    }
    Ok(f)
}
