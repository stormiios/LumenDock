fn polish_v4(
    layout: Layout,
    finish: Finish,
    hover: Option<(i32, f32)>,
    wallpaper: Option<&WallpaperBand>,
) -> Frame {
    let d = layout.scale as f32 / 96.;
    let margin = px(12., d);
    let mut canvas = Frame::new(layout.w as usize, (layout.h + 2 * margin) as usize);
    let (_, rim, tint) = finish.optical();
    let wallpaper = wallpaper.filter(|band| usable_wallpaper(band, layout));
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
        for y in 0..canvas.h {
            let dy = y as f32 + 0.5 - margin as f32 - half;
            for x in (l - margin).max(0)..(r + margin).min(layout.w) {
                let xx = x as f32 + 0.5;
                let dx = xx - xx.clamp(l as f32 + half, r as f32 - half);
                let normal = if dx == 0. { dy.abs() } else { dx.hypot(dy) };
                let z = rad - normal;
                let depth = z / d;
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
                    canvas.data[y * canvas.w + x as usize] = pixel;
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
                let mut pixel = [
                    value,
                    value,
                    value,
                    ((light + shadow * (1. - light)).clamp(0., 1.) * 255.).round() as u8,
                ];
                // Existing local wallpaper band only. The 0.4..5.8 DIP rim is
                // the sole sampling region; no clamped or extrapolated pixels.
                if let Some(band) = wallpaper.filter(|_| (0.4..5.8).contains(&depth)) {
                    let smooth = |v: f32| {
                        let v = v.clamp(0., 1.);
                        v * v * (3. - 2. * v)
                    };
                    let lens = (1. - depth / 5.8).powi(2);
                    let offset = (8.8 + 1.3 * end) * d * lens;
                    let sx = (layout.left - band.origin.0 + x) as f32 - side * offset;
                    let sy = (layout.top - band.origin.1 - margin + y as i32) as f32 + top * offset;
                    // Refuse incomplete source coordinates instead of smearing the edge.
                    let p = &band.pixels;
                    let in_bounds = |x: f32, y: f32| {
                        x >= 0. && y >= 0. && x < (p.w - 1) as f32 && y < (p.h - 1) as f32
                    };
                    if in_bounds(sx, sy) {
                        let mut color = p.at(sx, sy);
                        // Soft shoulder only: a small tangential secondary tap.
                        // Keeping the strongest outer refraction single-tap preserves detail.
                        let tap = 0.8 * d;
                        let tx = sx + top * tap;
                        let ty = sy + side * tap;
                        if depth > 2. && in_bounds(tx, ty) {
                            let extra = p.data[ty.round() as usize * p.w + tx.round() as usize];
                            for c in 0..3 {
                                color[c] =
                                    ((u16::from(color[c]) * 3 + u16::from(extra[c]) + 2) / 4) as u8;
                            }
                        }
                        let luma = (18. * color[0] as f32
                            + 183. * color[1] as f32
                            + 54. * color[2] as f32)
                            / 65025.;
                        // Dark wallpaper benefits from more white specular separation;
                        // bright wallpaper needs a thinner reflection and a soft shoulder.
                        let adapt = 1.12 - 0.42 * luma;
                        let light = (rim_light * adapt * (0.94 + 0.12 * key)
                            + glow
                            + inside * tint.max(0.))
                        .clamp(0., 1.);
                        let shadow = (shadow + 0.044 * shoulder * luma).clamp(0., 1.);
                        let value = (light * 255.).round() as u8;
                        pixel = [
                            value,
                            value,
                            value,
                            ((light + shadow * (1. - light)).clamp(0., 1.) * 255.).round() as u8,
                        ];
                        let blend = (0.81 + 0.09 * end)
                            * smooth((depth - 0.4) / 1.0)
                            * (1. - smooth((depth - 2.5) / 3.3));
                        let transmission = [color[0], color[1], color[2]]
                            .map(|c| (c as f32 * blend * 0.94).round() as u8);
                        pixel = glass::over(
                            [
                                transmission[0],
                                transmission[1],
                                transmission[2],
                                (blend * 255.).round() as u8,
                            ],
                            pixel,
                        );
                    }
                }
                canvas.data[y * canvas.w + x as usize] = pixel;
            }
        }
    }
    canvas
}
