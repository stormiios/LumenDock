use super::*;
// Preserve the original V4-vs-V3 tests against the archived implementation.
use super::polish_v4 as polish;
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/reference/polish-before.rs"
));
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
            0 => [12, 15, 18, 255],
            1 => [228, 232, 238, 255],
            _ => {
                if ((x / 9.).floor() as i32 + (y / 9.).floor() as i32) % 2 == 0 {
                    [32, 42, 48, 255]
                } else {
                    [220, 202, 174, 255]
                }
            }
        };
    }
    let band = WallpaperBand {
        pixels,
        origin: (0, 0),
        monitor: (0, 0, layout.w, p(112.)),
    };
    (layout, band)
}
#[test]
fn material_v4_exact_band_bounds_and_fallback() {
    for scale in [96, 120, 144, 192] {
        for pattern in 0..3 {
            let (layout, mut band) = fixture(scale, pattern);
            let d = scale as f32 / 96.;
            let margin = px(12., d);
            let half = (layout.h - px(3., d)) as f32 / 2.;
            let rad = half - 0.45;
            for finish in Finish::ALL {
                for hover in [None, Some((px(180., d), 0.7))] {
                    let old = polish_before(layout, finish, hover, Some(&band));
                    let new = polish(layout, finish, hover, Some(&band));
                    let plain = polish(layout, finish, hover, None);
                    let old_plain = polish_before(layout, finish, hover, None);
                    assert_eq!(plain.data, old_plain.data);
                    assert_eq!((old.w, old.h), (new.w, new.h));
                    let mut changed = 0;
                    for (i, (a, b)) in old.data.iter().zip(&new.data).enumerate() {
                        assert!(b[..3].iter().all(|c| *c <= b[3]));
                        if a != b {
                            changed += 1;
                            let x = (i % new.w) as f32 + 0.5;
                            let y = (i / new.w) as f32 + 0.5 - margin as f32 - half;
                            assert!([layout.apps, layout.tray].iter().any(|&(l, r)| {
                                let dx = x - x.clamp(l as f32 + half, r as f32 - half);
                                let depth = (rad - dx.hypot(y)) / d;
                                (0.4..5.8).contains(&depth)
                            }));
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
            band.pixels.data.pop();
            assert_eq!(
                polish(layout, Finish::default(), None, Some(&band)).data,
                plain.data
            );
        }
    }
}
#[test]
#[ignore = "manual synthetic proof and alternating throughput; no wallpaper reads or windows"]
fn material_v4_proof() {
    let path = std::env::var("LUMEN_MATERIAL_PROOF").expect("proof path");
    let mut output = Frame::new(1440, 336);
    for pattern in 0..3 {
        let (layout, band) = fixture(96, pattern);
        let old = polish_before(layout, Finish::default(), None, Some(&band));
        let new = polish(layout, Finish::default(), None, Some(&band));
        for (i, p) in band.pixels.data.iter().enumerate() {
            let x = (i % 720) as f32 + 0.5;
            let y = (i / 720) as f32 + 0.5;
            let half = 22.5;
            let dy = y - (32. + half);
            let mut base = *p;
            // Approximate native tint only, same for both, no native controls.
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
        let mut o = Vec::new();
        let mut n = Vec::new();
        for i in 0..20 {
            if i % 2 == 0 {
                let t = Instant::now();
                std::hint::black_box(polish_before(layout, Finish::default(), hover, Some(&band)));
                o.push(t.elapsed().as_secs_f64() * 1000.);
                let t = Instant::now();
                std::hint::black_box(polish(layout, Finish::default(), hover, Some(&band)));
                n.push(t.elapsed().as_secs_f64() * 1000.);
            } else {
                let t = Instant::now();
                std::hint::black_box(polish(layout, Finish::default(), hover, Some(&band)));
                n.push(t.elapsed().as_secs_f64() * 1000.);
                let t = Instant::now();
                std::hint::black_box(polish_before(layout, Finish::default(), hover, Some(&band)));
                o.push(t.elapsed().as_secs_f64() * 1000.);
            }
        }
        o.sort_by(f64::total_cmp);
        n.sort_by(f64::total_cmp);
        println!(
            "{scale} DPI median {:.3} -> {:.3} ms",
            (o[9] + o[10]) / 2.,
            (n[9] + n[10]) / 2.
        );
    }
}
#[test]
fn narrow_gap_fast_path_preserves_baseline() {
    for scale in [96, 120, 144, 192] {
        let (mut layout, _) = fixture(scale, 2);
        let d = scale as f32 / 96.;
        layout.tray.0 = layout.apps.1 + px(4., d);
        for finish in Finish::ALL {
            for hover in [None, Some((px(180., d), 0.7))] {
                assert_eq!(
                    polish(layout, finish, hover, None).data,
                    polish_before(layout, finish, hover, None).data
                );
            }
        }
    }
}
