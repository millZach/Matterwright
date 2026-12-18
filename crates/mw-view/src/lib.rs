//! Review evidence and a file-streaming server. This crate has no mesh dependency.
mod http;
mod server;
#[cfg(test)]
mod tests;
pub use server::{serve, start, stop};

use mw_core::Id;
use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

type Point = [f64; 3];
const PICTURE_LIMIT: usize = 2 * 1024 * 1024;
/// Everything a review keeps lives in this folder of the project.
const FOLDER: &str = "review";
const RECORDS: &str = "review/pins.json";
const ENDPOINT: &str = "review/server.json";

fn picture(number: u64) -> String {
    format!("{FOLDER}/{number}.png")
}
pub const EMPTY: &str = "This revision has no parts to review.";

#[derive(Debug, Serialize, Deserialize)]
pub struct Description {
    pub revision: Id,
    pub units: String,
    pub parts: Vec<Part>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Part {
    pub name: String,
    pub bounds: Bounds,
    pub size: Point,
    /// One connected shell with two opposite uses of each edge.
    #[serde(default)]
    pub single_shell: bool,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Bounds {
    pub min: Point,
    pub max: Point,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Camera {
    pub eye: Point,
    pub target: Point,
    pub up: Point,
    pub vertical_fov_degrees: f64,
    pub size: [u32; 2],
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Note {
    pub part: String,
    pub point: Point,
    pub normal: Point,
    pub camera: Camera,
    pub note: String,
}

fn valid(p: Point) -> bool {
    p.iter().all(|x| x.is_finite() && x.abs() <= 1e70)
}

fn length([x, y, z]: Point) -> f64 {
    x.hypot(y).hypot(z)
}

impl Camera {
    fn check(&self) -> io::Result<()> {
        if !valid(self.eye) || !valid(self.target) || self.eye == self.target {
            return Err(bad("camera eye and target must be finite and distinct"));
        }
        let [x, y, z] = std::array::from_fn(|i| self.eye[i] - self.target[i]);
        let [u, v, w] = self.up;
        if !valid(self.up) || length([y * w - z * v, z * u - x * w, x * v - y * u]) == 0. {
            return Err(bad(
                "camera up must be finite and independent of the view direction",
            ));
        }
        if !(self.vertical_fov_degrees > 0. && self.vertical_fov_degrees < 180.) {
            return Err(bad(
                "camera vertical field of view must be between 0 and 180 degrees",
            ));
        }
        if self.size.contains(&0) {
            return Err(bad("camera image size must be positive"));
        }
        Ok(())
    }
}

impl Note {
    fn check(&self, model: &Description) -> io::Result<()> {
        if !model.parts.iter().any(|p| p.name == self.part) {
            return Err(bad("unknown part for this revision"));
        }
        if self.note.trim().is_empty() || self.note.chars().count() > 4000 {
            return Err(bad("note must contain text and at most 4000 characters"));
        }
        if !valid(self.point) {
            return Err(bad(
                "point must be finite and within the spatial query range",
            ));
        }
        if !valid(self.normal) || (length(self.normal) - 1.).abs() > 1e-5 {
            return Err(bad("normal must be a finite unit vector"));
        }
        self.camera.check()
    }
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct Pin {
    pub number: u64,
    pub revision: Id,
    #[serde(flatten)]
    pub spot: Note,
    pub picture: String,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Verdict {
    Fixed,
    #[serde(rename = "still wrong")]
    StillWrong,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct Answer {
    pub pin: u64,
    pub before: Id,
    pub revision: Id,
    pub answer: Verdict,
}

#[derive(Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct Records {
    #[serde(default, skip_serializing_if = "is_zero")]
    last_number: u64,
    pub pins: Vec<Pin>,
    pub answers: Vec<Answer>,
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

impl Records {
    fn read(root: &Path) -> io::Result<Self> {
        match fs::read(root.join(RECORDS)) {
            Ok(data) => Ok(serde_json::from_slice(&data)?),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e),
        }
    }

    fn save(&self, root: &Path) -> io::Result<()> {
        publish(&root.join(RECORDS), self)
    }

    fn add(
        &mut self,
        root: &Path,
        model: &Description,
        note: Note,
        image: &[u8],
    ) -> io::Result<()> {
        note.check(model)?;
        if image.len() > PICTURE_LIMIT {
            return Err(bad("picture exceeds 2 MiB"));
        }
        if !image.starts_with(b"\x89PNG\r\n\x1a\n") || !image.ends_with(b"IEND\xaeB\x60\x82") {
            return Err(bad("expected a PNG picture"));
        }
        self.last_number += 1;
        let number = self.last_number;
        let picture = picture(number);
        fs::write(root.join(&picture), image)?;
        self.pins.push(Pin {
            number,
            revision: model.revision,
            spot: note,
            picture,
        });
        self.save(root)
    }

    fn answer(&mut self, root: &Path, pair: Pair, pin: u64, answer: Verdict) -> io::Result<()> {
        let before = pair
            .before
            .ok_or_else(|| bad("an answer requires a before revision"))?;
        if !self
            .pins
            .iter()
            .any(|p| p.number == pin && p.revision == before)
        {
            return Err(bad("unknown pin on the before revision"));
        }
        self.answers
            .retain(|a| !(a.pin == pin && a.revision == pair.revision));
        self.answers.push(Answer {
            pin,
            before,
            revision: pair.revision,
            answer,
        });
        self.save(root)
    }

    fn find(&self, pair: Pair, number: u64) -> io::Result<&Pin> {
        self.pins
            .iter()
            .find(|p| p.number == number && pair.shows(p.revision))
            .ok_or_else(|| bad("unknown pin for this review"))
    }

    fn remove(&mut self, root: &Path, pair: Pair, number: u64) -> io::Result<()> {
        self.find(pair, number)?;
        if let Err(e) = fs::remove_file(root.join(picture(number)))
            && e.kind() != io::ErrorKind::NotFound
        {
            return Err(e);
        }
        self.pins.retain(|p| p.number != number);
        self.answers.retain(|a| a.pin != number);
        self.save(root)
    }

    fn visible(mut self, pair: Pair) -> Self {
        self.pins.retain(|p| pair.shows(p.revision));
        self.answers
            .retain(|a| a.revision == pair.revision && Some(a.before) == pair.before);
        self.last_number = 0;
        self
    }
}

/// Include source pins for geometric checks on answers. The host only returns
/// pins on the requested revision. Each read sees a complete snapshot.
pub fn records(root: &Path, revision: Id, wait: Duration) -> io::Result<Records> {
    let read = || -> io::Result<Records> {
        let mut list = Records::read(root)?;
        list.last_number = 0;
        list.answers.retain(|a| a.revision == revision);
        list.pins
            .retain(|p| p.revision == revision || list.answers.iter().any(|a| a.pin == p.number));
        Ok(list)
    };
    let start = Instant::now();
    let initial = read()?;
    while start.elapsed() < wait {
        thread::sleep(Duration::from_millis(50).min(wait.saturating_sub(start.elapsed())));
        let now = read()?;
        if now != initial {
            return Ok(now);
        }
    }
    Ok(initial)
}

#[derive(Clone, Copy, Serialize, Deserialize)]
pub struct Pair {
    pub revision: Id,
    pub before: Option<Id>,
}

impl Pair {
    fn shows(self, id: Id) -> bool {
        self.revision == id || self.before == Some(id)
    }
}

fn bad(message: impl ToString) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message.to_string())
}

fn publish(path: &Path, data: &impl Serialize) -> io::Result<()> {
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&temp, serde_json::to_vec(data)?)?;
    fs::rename(temp, path)
}

pub fn model_path(root: &Path, id: Id) -> PathBuf {
    root.join(FOLDER).join(format!("{id}.glb"))
}

pub fn describe(root: &Path, model: &Description) -> io::Result<()> {
    publish(
        &model_path(root, model.revision).with_extension("json"),
        model,
    )
}

fn description(root: &Path, id: Id) -> io::Result<Description> {
    let data = fs::read(model_path(root, id).with_extension("json"))?;
    Ok(serde_json::from_slice(&data)?)
}
