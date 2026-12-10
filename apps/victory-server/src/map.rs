//! The server's map (`carte.json` beside the program): the points and zones placed on the web page
//! (`web.rs`), read by the extensions (`scripts.rs`) and, for those marked visible, shown to the
//! players (`MARK` lines). Also the background image of the web page and how it lies on the world
//! (its calibration).

use serde::{Deserialize, Serialize};

/// A named place.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub id: u32,
    pub name: String,
    #[serde(default)]
    pub category: String,
    pub x: f32,
    pub y: f32,
    #[serde(default)]
    pub z: f32,
    /// `#rrggbb`.
    #[serde(default = "default_color")]
    pub color: String,
    /// Shown to the players on their map.
    #[serde(default = "shown")]
    pub visible: bool,
}

/// An area: a circle (`radius`), or a polygon when `shape` has three corners or more.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Zone {
    pub id: u32,
    pub name: String,
    #[serde(default)]
    pub category: String,
    pub x: f32,
    pub y: f32,
    #[serde(default)]
    pub radius: f32,
    #[serde(default)]
    pub shape: Vec<[f32; 2]>,
    #[serde(default = "default_color")]
    pub color: String,
    #[serde(default = "shown")]
    pub visible: bool,
}

/// One point of the image with where it is in the world.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Calibration {
    /// Image pixels.
    pub px: f32,
    pub py: f32,
    /// World metres.
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Map {
    /// The background image's file in the `web` folder, if any.
    #[serde(default)]
    pub image: Option<String>,
    #[serde(default)]
    pub calibration: Vec<Calibration>,
    #[serde(default)]
    pub points: Vec<Point>,
    #[serde(default)]
    pub zones: Vec<Zone>,
}

fn default_color() -> String {
    "#ffcc00".to_owned()
}

/// A place written by hand without `"visible"` is shown (as one made on the web page).
fn shown() -> bool {
    true
}

/// `#rrggbb` (or `rrggbb`) as `0xRRGGBB`; yellow if it cannot be read.
pub fn color(text: &str) -> u32 {
    u32::from_str_radix(text.trim().trim_start_matches('#'), 16).ok().filter(|&c| c <= 0xFF_FFFF).unwrap_or(0xFF_CC00)
}

const FAR: f32 = victory_net::MAX_COORD;

fn fine(v: f32) -> bool {
    v.is_finite() && v.abs() <= FAR
}

impl Zone {
    /// Whether `(x, y)` is inside.
    pub fn contains(&self, x: f32, y: f32) -> bool {
        if self.shape.len() >= 3 {
            // Even-odd rule.
            let mut inside = false;
            let n = self.shape.len();
            for i in 0..n {
                let [xi, yi] = self.shape[i];
                let [xj, yj] = self.shape[(i + n - 1) % n];
                if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
                    inside = !inside;
                }
            }
            inside
        } else {
            (x - self.x).powi(2) + (y - self.y).powi(2) <= self.radius * self.radius
        }
    }

    /// The centre and the radius that holds it all, as the players' map shows a zone.
    pub fn circle(&self) -> (f32, f32, f32) {
        if self.shape.len() >= 3 {
            let n = self.shape.len() as f32;
            let cx = self.shape.iter().map(|p| p[0]).sum::<f32>() / n;
            let cy = self.shape.iter().map(|p| p[1]).sum::<f32>() / n;
            let r = self.shape.iter().map(|p| (p[0] - cx).hypot(p[1] - cy)).fold(0.0, f32::max);
            (cx, cy, r)
        } else {
            (self.x, self.y, self.radius)
        }
    }
}

impl Map {
    pub fn load(path: &std::path::Path) -> Result<Map, String> {
        match std::fs::read_to_string(path) {
            Ok(text) => serde_json::from_str::<Map>(text.trim_start_matches('\u{feff}'))
                .map_err(|e| format!("{} illisible : {e}", path.display()))
                .and_then(Map::checked),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Map::default()),
            Err(e) => Err(format!("{} illisible : {e}", path.display())),
        }
    }

    pub fn save(&self, path: &std::path::Path) -> Result<(), String> {
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        // Written beside, then put in place: a crash never leaves half a file.
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, path).map_err(|e| e.to_string())
    }

    /// The map as it may be kept: names cleaned, coordinates in the world, ids unique (new ones given
    /// to those without), a background image that is a plain file name.
    pub fn checked(mut self) -> Result<Map, String> {
        let clean = |s: &str, most: usize| victory_net::clean_text(s, most);
        if let Some(img) = &self.image {
            let plain = !img.is_empty() && img.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.')) && !img.starts_with('.');
            if !plain {
                self.image = None;
            }
        }
        self.calibration.retain(|c| [c.px, c.py, c.x, c.y].iter().all(|&v| fine(v)));
        let mut seen = std::collections::HashSet::new();
        let mut next = self.points.iter().map(|p| p.id).chain(self.zones.iter().map(|z| z.id)).max().unwrap_or(0) + 1;
        let mut fresh = |id: u32, seen: &mut std::collections::HashSet<u32>| {
            if id == 0 || !seen.insert(id) {
                let id = next;
                next += 1;
                seen.insert(id);
                id
            } else {
                id
            }
        };
        for p in &mut self.points {
            if ![p.x, p.y, p.z].iter().all(|&v| fine(v)) {
                return Err(format!("le point « {} » est hors du monde", p.name));
            }
            p.name = clean(&p.name, victory_net::MAX_LABEL);
            p.category = clean(&p.category, 32);
            p.color = format!("#{:06x}", color(&p.color));
            p.id = fresh(p.id, &mut seen);
        }
        for z in &mut self.zones {
            if ![z.x, z.y, z.radius].iter().all(|&v| fine(v)) || z.radius < 0.0 || !z.shape.iter().all(|p| fine(p[0]) && fine(p[1])) {
                return Err(format!("la zone « {} » est hors du monde", z.name));
            }
            if z.shape.len() < 3 {
                z.shape.clear();
                if z.radius <= 0.0 {
                    return Err(format!("la zone « {} » n'a ni rayon ni contour", z.name));
                }
            }
            z.name = clean(&z.name, victory_net::MAX_LABEL);
            z.category = clean(&z.category, 32);
            z.color = format!("#{:06x}", color(&z.color));
            z.id = fresh(z.id, &mut seen);
        }
        Ok(self)
    }

    /// What the players' map shows, as `MARK` lines would: the visible points and zones.
    pub fn marks(&self) -> Vec<victory_net::Mark> {
        let points = self.points.iter().filter(|p| p.visible).map(|p| victory_net::Mark {
            id: MAP_MARKS + p.id,
            x: p.x,
            y: p.y,
            z: p.z,
            radius: 0.0,
            color: color(&p.color),
            label: p.name.clone(),
        });
        let zones = self.zones.iter().filter(|z| z.visible).map(|z| {
            let (x, y, radius) = z.circle();
            victory_net::Mark { id: MAP_MARKS + z.id, x, y, z: 0.0, radius, color: color(&z.color), label: z.name.clone() }
        });
        points.chain(zones).collect()
    }
}

/// The map's points and zones are shown with their id plus this; the extensions' own marks are below.
pub use victory_net::MAP_MARKS;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zones_hold_what_is_inside_circle_or_polygon() {
        let circle = Zone { x: 10.0, y: 10.0, radius: 5.0, ..Zone::default() };
        assert!(circle.contains(12.0, 13.0));
        assert!(!circle.contains(16.0, 10.0));
        let square = Zone { shape: vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]], ..Zone::default() };
        assert!(square.contains(5.0, 5.0));
        assert!(!square.contains(11.0, 5.0));
        assert!(!square.contains(-1.0, 5.0));
        let (cx, cy, r) = square.circle();
        assert!((cx - 5.0).abs() < 1e-4 && (cy - 5.0).abs() < 1e-4 && (r - 50f32.sqrt()).abs() < 1e-3);
    }

    #[test]
    fn a_map_is_cleaned_before_it_is_kept() {
        let map = Map {
            image: Some("../../secret.txt".into()),
            points: vec![
                Point { id: 3, name: "Garage\tnord".into(), x: 1.0, y: 2.0, color: "zzz".into(), visible: true, ..Point::default() },
                Point { id: 3, name: "Banque".into(), x: 5.0, y: 6.0, color: "#00ff00".into(), ..Point::default() },
            ],
            zones: vec![Zone { id: 0, name: "Plage".into(), radius: 40.0, visible: true, ..Zone::default() }],
            ..Map::default()
        }
        .checked()
        .unwrap();
        assert_eq!(map.image, None);
        assert_eq!(map.points[0].name, "Garage nord");
        assert_eq!(map.points[0].color, "#ffcc00");
        let ids: std::collections::HashSet<u32> = map.points.iter().map(|p| p.id).chain(map.zones.iter().map(|z| z.id)).collect();
        assert_eq!(ids.len(), 3, "every id is unique");
        let marks = map.marks();
        assert_eq!(marks.len(), 2, "the visible point and the visible zone");
        assert!(marks.iter().all(|m| m.id > MAP_MARKS));
        let bad = Map { points: vec![Point { x: f32::NAN, ..Point::default() }], ..Map::default() };
        assert!(bad.checked().is_err());
        let flat = Map { zones: vec![Zone { radius: 0.0, ..Zone::default() }], ..Map::default() };
        assert!(flat.checked().is_err());
    }

    #[test]
    fn a_map_reads_back_as_saved() {
        let dir = std::env::temp_dir().join(format!("victory-map-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("carte.json");
        assert_eq!(Map::load(&path).unwrap(), Map::default(), "no file: an empty map");
        let map = Map {
            image: Some("carte.jpg".into()),
            calibration: vec![Calibration { px: 0.0, py: 0.0, x: -4000.0, y: 4000.0 }],
            points: vec![Point { id: 1, name: "Départ".into(), category: "course".into(), x: 1.5, y: -2.5, z: 3.0, color: "#ff0000".into(), visible: true }],
            zones: vec![Zone { id: 2, name: "Zone sûre".into(), x: 0.0, y: 0.0, radius: 50.0, color: "#00ff00".into(), ..Zone::default() }],
        };
        map.save(&path).unwrap();
        assert_eq!(Map::load(&path).unwrap(), map);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
