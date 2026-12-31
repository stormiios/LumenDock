use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::{Path, PathBuf},
};
pub const NAMES: [&str; 5] = [
    "Liquid Clear",
    "Smoky Glass",
    "Obsidian",
    "Frosted Silver",
    "Minimal Glass",
];
pub const FIELDS: [(&str, i32, i32); 10] = [
    ("Opacity", 5, 100),
    ("Smoke to silver", 0, 100),
    ("Rim light", 0, 100),
    ("Shadow", 0, 100),
    ("Blur  /  sampled", 0, 16),
    ("Refraction  /  sampled", 0, 12),
    ("Height", 48, 68),
    ("Icon size", 20, 34),
    ("Corner radius", 8, 34),
    ("Bottom gap", 4, 36),
];
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Config {
    pub values: [i32; 10],
    pub sampled: bool,
    pub reduced: bool,
    pub fullscreen: bool,
    pub auto_hide: bool,
    pub monitor: usize,
    pub pins: Vec<String>,
}
impl Default for Config {
    fn default() -> Self {
        let win = std::env::var("WINDIR").unwrap_or("C:\\Windows".into());
        let mut c = Self {
            values: [0; 10],
            sampled: false,
            reduced: false,
            fullscreen: true,
            auto_hide: false,
            monitor: 0,
            pins: vec![
                format!(r"{win}\explorer.exe"),
                format!(r"{win}\System32\notepad.exe"),
                format!(r"{win}\System32\calc.exe"),
            ],
        };
        let edge = r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe";
        if Path::new(edge).exists() {
            c.pins[2] = edge.into()
        }
        c.preset(1);
        c
    }
}
impl Config {
    pub fn preset(&mut self, i: usize) {
        self.values = [
            [21, 67, 81, 34, 3, 6, 54, 26, 34, 12],
            [62, 7, 62, 52, 5, 5, 54, 26, 34, 12],
            [84, 1, 46, 68, 8, 3, 56, 27, 34, 12],
            [73, 96, 77, 31, 12, 4, 56, 26, 34, 12],
            [29, 19, 27, 20, 2, 1, 50, 24, 34, 10],
        ][i];
    }
    pub fn validate(&mut self) {
        for (v, (_, lo, hi)) in self.values.iter_mut().zip(FIELDS) {
            *v = (*v).clamp(lo, hi)
        }
        self.values[7] = self.values[7].min(self.values[6] - 18);
        self.pins
            .retain(|p| !p.contains('\0') && Path::new(p).is_absolute() && p.len() < 32768);
        self.pins.truncate(64);
    }
    pub fn load(path: &Path) -> io::Result<Self> {
        let s = match fs::read(path) {
            Ok(s) => s,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e),
        };
        match serde_json::from_slice::<Self>(&s) {
            Ok(mut c) => {
                c.validate();
                Ok(c)
            }
            Err(e) => {
                let backup = path.with_extension(format!(
                    "invalid-{}",
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_nanos()
                ));
                fs::rename(path, &backup)?;
                super::log(&format!("Invalid configuration {e}, moved to {backup:?}"));
                Ok(Self::default())
            }
        }
    }
    pub fn save(&self, path: &Path) -> io::Result<()> {
        let tmp = path.with_extension("tmp");
        fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        fs::rename(tmp, path)
    }
}
pub fn folder() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("LumenDock")
}
pub fn px(v: f32, d: f32) -> i32 {
    (v * d).round() as i32
}
pub fn width(n: usize, c: &Config) -> f32 {
    (n as f32) * pitch(c) + 24.
}
pub fn pitch(c: &Config) -> f32 {
    (c.values[7] + 17).max(42) as f32
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn presets() {
        let mut c = Config::default();
        for i in 0..NAMES.len() {
            c.preset(i);
            assert_eq!(
                serde_json::from_str::<Config>(&serde_json::to_string(&c).unwrap()).unwrap(),
                c
            )
        }
    }
    #[test]
    fn validation() {
        let mut c = Config {
            values: [999; 10],
            ..Default::default()
        };
        c.values[6] = -4;
        c.validate();
        assert_eq!(c.values[7], 30);
        assert_eq!(c.values[0], 100)
    }
    #[test]
    fn layout() {
        let c = Config::default();
        assert_eq!(width(6, &c), 282.);
        assert_eq!(width(7, &c) - width(6, &c), pitch(&c))
    }
    #[test]
    fn scaling() {
        assert_eq!(px(27., 1.5), 41);
        assert_eq!(px(56., 1.25), 70)
    }
    #[test]
    fn recovery() {
        let dir = std::env::temp_dir().join(format!("lumen-test-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let p = dir.join("config.json");
        fs::write(&p, "{bad").unwrap();
        let c = Config::load(&p).unwrap();
        assert_eq!(c, Config::default());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        c.save(&p).unwrap();
        assert_eq!(Config::load(&p).unwrap(), c);
        fs::remove_dir_all(dir).unwrap()
    }
}
