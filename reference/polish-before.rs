fn polish_before(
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
        for y in 0..canvas.h {
            let dy = y as f32 + 0.5 - margin as f32 - half;
            for x in (l - margin).max(0)..(r + margin).min(layout.w) {
                let xx = x as f32 + 0.5;
                let dx = xx - xx.clamp(l as f32 + half, r as f32 - half);
                let normal = dx.hypot(dy);
                let z = rad - normal;
                let depth = z / d;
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
                let light = rim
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
                let light = (light + glow + inside * tint.max(0.)).clamp(0., 1.);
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
                // Bounded wallpaper-only lens. No live application capture, and
                // the icon/text zone remains untouched by the sampled material.
                if let Some(band) = wallpaper.filter(|_| (0.4..5.8).contains(&depth)) {
                    let smooth = |v: f32| {
                        let v = v.clamp(0., 1.);
                        v * v * (3. - 2. * v)
                    };
                    let lens = (1. - depth / 5.8).powi(2);
                    let offset = (6.8 + 1.0 * end) * d * lens;
                    let sample_x = (layout.left - band.origin.0 + x) as f32 - side * offset;
                    let sample_y =
                        (layout.top - band.origin.1 - margin + y as i32) as f32 + top * offset;
                    let color = band.pixels.at(sample_x, sample_y);
                    let blend = (0.74 + 0.08 * end)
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
                canvas.data[y * canvas.w + x as usize] = pixel;
            }
        }
    }
    canvas
}

