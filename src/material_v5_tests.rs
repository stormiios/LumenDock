use super::*;
fn fixture(scale: u32, pattern: usize) -> (Layout, WallpaperBand) {
    let d = scale as f32 / 96.;
    let p = |v| px(v, d);
    let layout = Layout {
        left: 0,
        top: p(32.),
        w: p(720.),
        h: p(48.),
        scale,
        apps: (p(96.), p(414.)),
        tray: (p(500.), p(706.)),
    };
    let mut pixels = Frame::new(layout.w as usize, p(112.) as usize);
    for (i, c) in pixels.data.iter_mut().enumerate() {
        let x = (i % layout.w as usize) as f32 / d;
        let y = (i / layout.w as usize) as f32 / d;
        *c = match pattern {
            0 => {
                if ((x + y * 0.6) / 10.).floor() as i32 % 2 == 0 {
                    [11, 13, 18, 255]
                } else {
                    [51, 66, 82, 255]
                }
            }
            1 => {
                if ((x + y * 0.6) / 10.).floor() as i32 % 2 == 0 {
                    [195, 203, 221, 255]
                } else {
                    [242, 245, 250, 255]
                }
            }
            2 => {
                if ((x / 8.).floor() as i32 + (y / 8.).floor() as i32) % 2 == 0 {
                    [34, 45, 54, 255]
                } else {
                    [220, 202, 174, 255]
                }
            }
            3 => {
                if y >= 43. {
                    [12, 205, 12, 255]
                } else {
                    [12, 12, 150, 255]
                }
            }
            4 => {
                if x >= 109. {
                    [12, 205, 12, 255]
                } else {
                    [12, 12, 150, 255]
                }
            }
            5 => [12, 12, 12, 255],
            _ => [238, 238, 238, 255],
        };
    }
    let band = WallpaperBand {
        pixels,
        origin: (0, 0),
        monitor: (0, 0, layout.w, p(112.)),
    };
    (layout, band)
}
fn depth(layout: Layout, x: usize, y: usize) -> f32 {
    let d = layout.scale as f32 / 96.;
    let half = (layout.h - px(3., d)) as f32 / 2.;
    let rad = half - 0.45;
    let y = y as f32 + 0.5 - px(12., d) as f32 - half;
    let x = x as f32 + 0.5;
    [layout.apps, layout.tray]
        .iter()
        .map(|&(l, r)| {
            let dx = x - x.clamp(l as f32 + half, r as f32 - half);
            (rad - dx.hypot(y)) / d
        })
        .fold(f32::NEG_INFINITY, f32::max)
}
#[test]
fn v5_crosses_actual_top_and_corner_wallpaper_features() {
    for scale in [96, 120, 144, 192] {
        let d = scale as f32 / 96.;
        let p = |v| px(v, d) as usize;
        for (pattern, x, y) in [(3, 180., 17.), (4, 100., 34.)] {
            let (layout, band) = fixture(scale, pattern);
            let old = polish_v4(layout, Finish::default(), None, Some(&band));
            let new = polish(layout, Finish::default(), None, Some(&band));
            let i = p(y) * new.w + p(x);
            let a = old.data[i];
            let b = new.data[i];
            // A genuine green source feature is beyond V4's displacement reach.
            // Strong green transfer and corresponding red loss requires reaching it.
            assert!(
                b[1] > a[1] + 40,
                "DPI {scale} pattern {pattern}: {a:?} -> {b:?}"
            );
            assert!(
                b[1] > b[2] + 30,
                "DPI {scale} pattern {pattern}: {a:?} -> {b:?}"
            );
            println!("DPI {scale} feature {pattern}: {a:?} -> {b:?}");
        }
    }
}
#[test]
fn v5_optics_valid_source_only_protected_core() {
    for scale in [96, 120, 144, 192] {
        let d = scale as f32 / 96.;
        for pattern in 0..3 {
            let (layout, mut band) = fixture(scale, pattern);
            for layout in [
                layout,
                Layout {
                    apps: (px(96., d), px(150., d)),
                    ..layout
                },
                Layout {
                    h: px(38., d),
                    ..layout
                },
            ] {
                let width = lens_width(((layout.h - px(3., d)) as f32 / 2. - 0.45) / d);
                assert!(width <= LENS_WIDTH_DIP);
                for finish in Finish::ALL {
                    for hover in [None, Some((px(125., d), 0.7))] {
                        let a = polish_v4(layout, finish, hover, Some(&band));
                        let b = polish(layout, finish, hover, Some(&band));
                        let plain = polish(layout, finish, hover, None);
                        let old_plain = polish_v4(layout, finish, hover, None);
                        assert_eq!(plain.data, old_plain.data);
                        assert_eq!((a.w, a.h), (b.w, b.h));
                        let mut changed = 0;
                        for (i, (a, b)) in a.data.iter().zip(&b.data).enumerate() {
                            assert!(b[..3].iter().all(|c| *c <= b[3]));
                            if *b != plain.data[i] {
                                let z = depth(layout, i % plain.w, i / plain.w);
                                assert!(
                                    (0.4..width).contains(&z),
                                    "V5 lens leaked to depth {z}; width {width}"
                                );
                            }
                            if a != b {
                                changed += 1;
                                let z = depth(layout, i % plain.w, i / plain.w);
                                assert!(
                                    (0.4..width.max(5.8)).contains(&z),
                                    "unexpected depth {z} width {width}"
                                );
                            }
                        }
                        assert!(changed > 100);
                    }
                }
                let plain = polish(layout, Finish::default(), None, None);
                band.origin.0 += 1;
                assert_eq!(
                    polish(layout, Finish::default(), None, Some(&band)).data,
                    plain.data
                );
                band.origin.0 -= 1;
                let last = band.pixels.data.pop().unwrap();
                assert_eq!(
                    polish(layout, Finish::default(), None, Some(&band)).data,
                    plain.data
                );
                band.pixels.data.push(last);
            }
        }
    }
}
#[test]
fn source_luma_brightens_adaptive_rim() {
    let (layout, dark) = fixture(96, 5);
    let (_, bright) = fixture(96, 6);
    let a = polish(layout, Finish::default(), None, Some(&dark));
    let b = polish(layout, Finish::default(), None, Some(&bright));
    let i = 13 * a.w + 180;
    assert!(
        b.data[i][3] > a.data[i][3] + 4,
        "{:?} -> {:?}",
        a.data[i],
        b.data[i]
    );
    assert_eq!(a.data[34 * a.w + 180], b.data[34 * b.w + 180]);
    println!(
        "adaptive alpha dark {} bright {}",
        a.data[i][3], b.data[i][3]
    );
}
#[test]
#[ignore = "manual synthetic proof and interleaved CPU rendering benchmark"]
fn v5_material_proof() {
    let path = std::env::var("LUMEN_MATERIAL_PROOF").expect("proof path");
    let mut output = Frame::new(1440, 336);
    for pattern in 0..3 {
        let (layout, band) = fixture(96, pattern);
        let old = polish_v4(layout, Finish::default(), None, Some(&band));
        let new = polish(layout, Finish::default(), None, Some(&band));
        for (i, p) in band.pixels.data.iter().enumerate() {
            let x = (i % 720) as f32 + 0.5;
            let y = (i / 720) as f32 + 0.5;
            let half = 22.5;
            let dy = y - (32. + half);
            let mut base = *p;
            for (l, r) in [layout.apps, layout.tray] {
                let dx = x - x.clamp(l as f32 + half, r as f32 - half);
                if dx.hypot(dy) < half {
                    let opacity = Finish::default().optical().0;
                    let v = (27 * opacity as u16 / 255) as u8;
                    base = glass::over(base, [v, v, v, opacity]);
                }
            }
            for (column, frame) in [&old, &new].into_iter().enumerate() {
                let yy = i / 720;
                let p = if (20..92).contains(&yy) {
                    glass::over(base, frame.data[(yy - 20) * 720 + i % 720])
                } else {
                    base
                };
                output.data[(pattern * 112 + yy) * 1440 + column * 720 + i % 720] = p;
            }
        }
    }
    output.save(&path).unwrap();
    for scale in [96, 120, 144, 192] {
        let (layout, band) = fixture(scale, 2);
        let d = scale as f32 / 96.;
        let hover = Some((px(180., d), 0.7));
        for sampled in [true, false] {
            let source = sampled.then_some(&band);
            let mut o = Vec::new();
            let mut n = Vec::new();
            for i in 0..30 {
                if i % 2 == 0 {
                    let t = Instant::now();
                    std::hint::black_box(polish_v4(layout, Finish::default(), hover, source));
                    o.push(t.elapsed().as_secs_f64() * 1000.);
                    let t = Instant::now();
                    std::hint::black_box(polish(layout, Finish::default(), hover, source));
                    n.push(t.elapsed().as_secs_f64() * 1000.);
                } else {
                    let t = Instant::now();
                    std::hint::black_box(polish(layout, Finish::default(), hover, source));
                    n.push(t.elapsed().as_secs_f64() * 1000.);
                    let t = Instant::now();
                    std::hint::black_box(polish_v4(layout, Finish::default(), hover, source));
                    o.push(t.elapsed().as_secs_f64() * 1000.);
                }
            }
            o.sort_by(f64::total_cmp);
            n.sort_by(f64::total_cmp);
            println!(
                "{scale} DPI sampled={sampled} median {:.3} -> {:.3} ms",
                (o[14] + o[15]) / 2.,
                (n[14] + n[15]) / 2.
            );
        }
    }
}
