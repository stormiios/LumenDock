use crate::config::*;
pub type Color = [u8; 4];
#[derive(Clone)]
pub struct Frame {
    pub w: usize,
    pub h: usize,
    pub data: Vec<Color>,
}
fn mix(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0., 1.);
    std::array::from_fn(|i| (a[i] as f32 + (b[i] as f32 - a[i] as f32) * t + 0.5) as u8)
}
fn alpha(c: Color, t: f32) -> Color {
    mix([0; 4], c, t)
}
pub fn over(a: Color, b: Color) -> Color {
    let k = 255 - b[3] as u16;
    std::array::from_fn(|i| b[i].saturating_add(((a[i] as u16 * k + 127) / 255) as u8))
}
const WHITE: Color = [255; 4];
const BLACK: Color = [0, 0, 0, 255];
fn dist(x: f32, y: f32, w: f32, h: f32, r: f32) -> f32 {
    let a = x.abs() - w + r;
    let b = y.abs() - h + r;
    (a.max(0.).powi(2) + b.max(0.).powi(2)).sqrt() + a.max(b).min(0.) - r
}
impl Frame {
    /// Leave the last two physical rows for the shell's native taskbar reveal zone.
    pub fn reserve_edge(&mut self, edge: i32) {
        let first = (edge - 2).max(0) as usize;
        if first < self.h {
            self.data[first * self.w..].fill([0; 4]);
        }
    }
    pub fn new(w: usize, h: usize) -> Self {
        Self {
            w,
            h,
            data: vec![[0; 4]; w * h],
        }
    }
    pub fn background(w: usize, h: usize, mode: usize) -> Self {
        let mut f = Self::new(w, h);
        for (i, p) in f.data.iter_mut().enumerate() {
            let x = (i % w) as f32 / w as f32;
            let y = (i / w) as f32 / h as f32;
            let u = y + 0.72 * (x * 4.3 + 0.5).sin() - 0.32 * x;
            let v = (u * 4.2 + x * 2.6).sin() * 0.5 + 0.5;
            let a = mix([39, 23, 20, 255], [208, 139, 90, 255], v * v);
            let b = mix(
                [108, 70, 54, 255],
                [249, 229, 212, 255],
                (u * 5.).cos() * 0.5 + 0.5,
            );
            *p = match mode {
                1 => [10, 9, 8, 255],
                2 => [252, 252, 252, 255],
                3 => {
                    let l = (x * 48.).fract();
                    let k = (y * 18.).fract();
                    mix(
                        [40, 37, 32, 255],
                        [201, 217, 239, 255],
                        if l < 0.7 && k < 0.8 {
                            ((x * 102.).sin() + (y * 47.).cos()).abs() * 0.7
                        } else {
                            0.
                        },
                    )
                }
                4 => mix(
                    [187, 60, 92, 255],
                    mix([150, 121, 255, 255], [232, 220, 32, 255], v),
                    x * 1.5,
                ),
                _ => mix(a, b, (u * 3.7 + 0.8).sin() * 35. + 0.5),
            };
        }
        f
    }
    pub(crate) fn at(&self, x: f32, y: f32) -> Color {
        let x = x.clamp(0., (self.w - 1) as f32);
        let y = y.clamp(0., (self.h - 1) as f32);
        let j = x as usize;
        let k = y as usize;
        let row = |r: usize| {
            mix(
                self.data[r * self.w + j],
                self.data[r * self.w + (j + 1).min(self.w - 1)],
                x.fract(),
            )
        };
        mix(row(k), row((k + 1).min(self.h - 1)), y.fract())
    }
    pub fn blur(&mut self, r: usize) {
        if r == 0 {
            return;
        }
        let mut tmp = self.data.clone();
        for (len, lines, step, jump) in
            [(self.w, self.h, 1, self.w), (self.h, self.w, self.w, 1)].repeat(2)
        {
            for line in 0..lines {
                let start = line * jump;
                let mut sum = [0i32; 4];
                let add = |i: usize, sign: i32, s: &mut [i32; 4]| {
                    for (v, c) in s.iter_mut().zip(self.data[start + i * step]) {
                        *v += sign * c as i32
                    }
                };
                for i in 0..=2 * r {
                    add(i.saturating_sub(r).min(len - 1), 1, &mut sum)
                }
                for i in 0..len {
                    tmp[start + i * step] =
                        sum.map(|v| ((v + r as i32) / (2 * r + 1) as i32) as u8);
                    add(i.saturating_sub(r), -1, &mut sum);
                    add((i + r + 1).min(len - 1), 1, &mut sum);
                }
            }
            std::mem::swap(&mut tmp, &mut self.data);
        }
    }
    pub fn material(&mut self, c: &Config, d: f32, width: f32, sample: Option<&Self>, solid: bool) {
        let [opacity, tint, light, shadow, _, bend, height, _, radius, _] =
            c.values.map(|v| v as f32);
        let h = height * 0.5;
        let w = width * 0.5;
        let r = radius.min(h);
        let ink = mix([14, 10, 8, 255], [248, 242, 237, 255], tint / 100.);
        for i in 0..self.data.len() {
            let sx = (i % self.w) as f32;
            let sy = (i / self.w) as f32;
            let x = (sx + 0.5 - self.w as f32 * 0.5) / d;
            let y = (sy + 0.5 - self.h as f32 * 0.5) / d;
            if y.abs() > h + 17. || x.abs() > w + 17. {
                continue;
            }
            let z = -dist(x, y, w, h, r);
            let coverage = (z * d + 0.5).clamp(0., 1.);
            let s = dist(x, y - 3., w, h, r).max(0.);
            let base = over(
                self.data[i],
                alpha(
                    BLACK,
                    (-s * s / 68.).exp() * shadow * 0.0048 * (1. - coverage),
                ),
            );
            if coverage == 0. {
                self.data[i] = base;
                continue;
            }
            let nx = x - x.clamp(-w + r, w - r);
            let ny = y - y.clamp(-h + r, h - r);
            let mag = (nx * nx + ny * ny).sqrt().max(0.01);
            let top = -ny / mag;
            let side = nx / mag;
            let mut col = alpha(ink, opacity / 100.);
            if solid {
                col = [29, 27, 26, 255]
            } else if let Some(bg) = sample {
                let k = (1. - z / 10.).clamp(0., 1.).powi(3) * bend * d * 1.85;
                let src = bg.at(sx - side * k, sy + top * k);
                let l = (src[0] as f32 + src[1] as f32 * 2. + src[2] as f32) / 1020.;
                col = mix(src, ink, (opacity / 100.) * (1. - 0.42 * l));
            }
            if !solid {
                let gloss = (1. - z / 5.).max(0.).powi(3);
                let rim = (1. - (z * d - 0.53).abs() / 0.97).max(0.);
                let fresnel = 0.17
                    + 0.52 * (top * 0.86 - side * 0.5).abs().powi(3)
                    + 0.26 * top.max(0.)
                    + 0.10 * (x / w * 5.).cos();
                col = over(
                    col,
                    alpha(
                        BLACK,
                        0.18 * (-(z - 2.).powi(2) / 6.).exp() * (0.8 - top * 0.2),
                    ),
                );
                col = over(
                    col,
                    alpha(
                        WHITE,
                        (rim * fresnel * 0.78
                            + gloss * 0.16
                            + 0.075 * ((h - y) / (2. * h)).powi(3)
                            + 0.035 * (-(z - 4.).powi(2) / 5.).exp())
                            * light
                            / 67.,
                    ),
                );
            }
            self.data[i] = over(base, alpha(col, coverage));
        }
    }
    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, c: Color) {
        let x = x + self.w as f32 / 2.;
        let y = y + self.h as f32 / 2.;
        for j in (y - h - 1.) as usize..self.h.min((y + h + 2.) as usize) {
            for i in (x - w - 1.) as usize..self.w.min((x + w + 2.) as usize) {
                let k = j * self.w + i;
                self.data[k] = over(
                    self.data[k],
                    alpha(
                        c,
                        0.5 - dist(i as f32 + 0.5 - x, j as f32 + 0.5 - y, w, h, r),
                    ),
                )
            }
        }
    }
    pub fn item(&mut self, c: &Config, d: f32, x: f32, icon: Option<&Self>, state: [f32; 3]) {
        let [hover, run, active] = state;
        let x = (x * d).round();
        let y = (-hover * 1.7 * d).round();
        let size = (c.values[7] as f32 * d * (1. + hover * 0.085)).round();
        let center =
            self.data[(self.h / 2) * self.w + ((self.w as f32 * 0.5 + x) as usize).min(self.w - 1)];
        let bright = if center[3] == 255 {
            center[1] > 148
        } else {
            c.values[1] > 60
        };
        let color = if bright { BLACK } else { WHITE };
        if hover > 0. {
            self.rect(x, 0., 19. * d, 19. * d, 12. * d, alpha(color, 0.13 * hover))
        }
        if let Some(icon) = icon {
            let left = ((self.w as f32 - size) * 0.5 + x).round() as usize;
            let top = ((self.h as f32 - size) * 0.5 + y).round() as usize;
            for j in 0..size as usize {
                for i in 0..size as usize {
                    if left + i >= self.w || top + j >= self.h {
                        continue;
                    }
                    let u = |v: usize| (v as f32 + 0.5) * icon.w as f32 / size - 0.5;
                    let p = icon.at(u(i), u(j));
                    let k = (top + j) * self.w + left + i;
                    self.data[k] = over(self.data[k], p)
                }
            }
        } else {
            let q = (size * 0.208).round();
            let a = q + (d * 0.92).round();
            for i in [-1., 1.] {
                for j in [-1., 1.] {
                    self.rect(
                        x + i * a,
                        y + j * a,
                        q,
                        q,
                        d * 0.65,
                        mix(
                            [255, 183, 57, 255],
                            [228, 110, 0, 255],
                            0.5 + j * 0.32 + i * 0.16,
                        ),
                    )
                }
            }
        }
        if run > 0. {
            let cy = (c.values[6] as f32 * 0.5 - 6.) * d;
            self.rect(
                x,
                cy,
                (1.8 + 4.5 * active) * d,
                1.55 * d,
                1.55 * d,
                alpha(color, (0.58 + 0.42 * active) * run),
            )
        }
    }
    pub fn save(&self, path: &str) -> Result<(), Box<dyn std::error::Error>> {
        let mut e = png::Encoder::new(std::fs::File::create(path)?, self.w as u32, self.h as u32);
        e.set_color(png::ColorType::Rgba);
        let bytes: Vec<u8> = self
            .data
            .iter()
            .flat_map(|&[b, g, r, a]| [r, g, b, a])
            .collect();
        e.write_header()?.write_image_data(&bytes)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shell_edge_is_transparent() {
        let mut f = Frame::background(99, 28, 2);
        f.reserve_edge(24);
        assert!(f.data[22 * 99..].iter().all(|p| p[3] == 0));
        assert_eq!(f.data[21 * 99][3], 255)
    }
    #[test]
    fn flat_blur_preserves_edges() {
        let mut f = Frame::background(31, 19, 2);
        let data = f.data.clone();
        f.blur(22);
        assert_eq!(data, f.data);
    }
    #[test]
    fn glass_has_transparent_corners_and_premultiplied_edges() {
        for d in [1., 1.25, 1.5, 2.] {
            let mut f = Frame::new(px(320., d) as usize, px(88., d) as usize);
            f.material(&Config::default(), d, 288., None, false);
            assert_eq!(f.data[0], [0; 4]);
            assert!(f.data.iter().all(|p| p[..3].iter().all(|v| *v <= p[3])));
            assert!(f.data[(f.h / 2) * f.w + f.w / 2][3] > 120);
        }
    }
    #[test]
    fn refraction_only_displaces_edge_samples() {
        let bg = Frame::background(280, 96, 3);
        let mut c = Config::default();
        let mut a = bg.clone();
        let mut b = bg.clone();
        c.values[5] = 0;
        a.material(&c, 1., 244., Some(&bg), false);
        c.values[5] = 9;
        b.material(&c, 1., 244., Some(&bg), false);
        assert_ne!(a.data, b.data);
        assert_eq!(a.data[48 * 280 + 140], b.data[48 * 280 + 140]);
    }
    #[test]
    fn reduced_transparency_ignores_background() {
        let bg = Frame::background(300, 96, 4);
        let mut f = bg.clone();
        f.material(&Config::default(), 1., 240., Some(&bg), true);
        assert_eq!(f.data[48 * 300 + 150], [29, 27, 26, 255]);
    }
    #[test]
    #[ignore = "manual offscreen benchmark"]
    fn render_time() {
        let c = Config::default();
        let mut base = Frame::new(452, 88);
        let start = std::time::Instant::now();
        for _ in 0..30 {
            base.data.fill([0; 4]);
            base.material(&c, 1., 420., None, false);
            std::hint::black_box(&base);
        }
        println!(
            "Base layer {:.3} ms",
            start.elapsed().as_secs_f64() * 1000. / 30.
        );
        let icon = Frame::background(64, 64, 0);
        let start = std::time::Instant::now();
        for n in 0..120 {
            let mut f = base.clone();
            for i in 0..9 {
                f.item(
                    &c,
                    1.,
                    (i - 4) as f32 * 44.,
                    if i == 0 { None } else { Some(&icon) },
                    [(n % 10) as f32 / 10., 1., 0.],
                )
            }
            std::hint::black_box(f);
        }
        println!(
            "Cached frame {:.3} ms",
            start.elapsed().as_secs_f64() * 1000. / 120.
        );
    }
}
