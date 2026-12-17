use crate::Id;
use serde::Serialize;
use std::{
    fs::{self, File},
    io::{self, BufWriter, Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

/// The core treats evaluated objects as opaque immutable values.
pub trait Artifact: Sized {
    fn encode(&self, writer: &mut dyn Write) -> io::Result<()>;
    fn decode(bytes: &[u8]) -> Result<Self, String>;
    fn byte_size(&self) -> usize;
}

pub struct Store {
    root: PathBuf,
}

const MEASUREMENTS: &str = "measurements";

impl Store {
    pub fn open(root: impl AsRef<Path>) -> io::Result<Self> {
        let root = root.as_ref();
        for dir in ["objects", "literals", "recipes", "revisions"] {
            fs::create_dir_all(root.join(dir))?;
        }
        Ok(Self {
            root: root.canonicalize()?,
        })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn path(&self, dir: &str, id: Id) -> PathBuf {
        self.root.join(dir).join(id.to_string())
    }

    pub fn object<T: Artifact>(&self, id: Id) -> Result<Option<T>, String> {
        match fs::read(self.path("objects", id)) {
            Ok(bytes) => T::decode(&bytes).map(Some),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.to_string()),
        }
    }

    pub(crate) fn measurements(&self, id: Id) -> Option<serde_json::Value> {
        let path = self.path(MEASUREMENTS, id);
        if !self.path("objects", id).is_file() || !path.is_file() {
            return None;
        }
        // Even a corrupt record should cost less to read than a mesh.
        let file = File::open(path).ok()?;
        let mut bytes = Vec::new();
        file.take(1024).read_to_end(&mut bytes).ok()?;
        if bytes.len() == 1024 {
            return None;
        }
        let (digest, json) = bytes.split_at_checked(blake3::OUT_LEN)?;
        if digest != measurement_digest(id, json).as_bytes() {
            return None;
        }
        // Decoding can collapse duplicate keys or turn a raw JSON wrapper into a number.
        let value = serde_json::from_slice(json).ok()?;
        (serde_json::to_vec(&value).ok()? == json).then_some(value)
    }

    /// Keep the artifact durable even if the optional measurement cache is unwritable.
    pub fn save_measurements(
        &self,
        id: Id,
        artifact: &impl Artifact,
        measurements: &serde_json::Value,
    ) -> io::Result<()> {
        // A memory hit can outlive its file. Restore it before publishing measurements.
        self.write("objects", id, |w| artifact.encode(w))?;
        if fs::create_dir_all(self.root.join(MEASUREMENTS)).is_ok() {
            let json = serde_json::to_vec(measurements)?;
            // Leave a directory at the record path alone. The part is measured on each run.
            let _ = Self::publish(&self.path(MEASUREMENTS, id), |w| {
                w.write_all(measurement_digest(id, &json).as_bytes())?;
                w.write_all(&json)
            });
        }
        Ok(())
    }

    pub(crate) fn read(&self, dir: &str, id: Id) -> Result<Vec<u8>, String> {
        fs::read(self.path(dir, id)).map_err(|e| format!("{dir}/{id}: {e}"))
    }

    pub(crate) fn literal(&self, id: Id) -> Result<File, String> {
        File::open(self.path("literals", id)).map_err(|e| format!("literals/{id}: {e}"))
    }

    pub(crate) fn write_json(
        &self,
        dir: &str,
        id: Id,
        value: &impl Serialize,
    ) -> Result<(), String> {
        self.write(dir, id, |w| Ok(serde_json::to_writer(w, value)?))
            .map_err(|e| e.to_string())
    }

    // Publish complete files only. Writers of the same ID produce interchangeable data.
    pub(crate) fn write(
        &self,
        dir: &str,
        id: Id,
        encode: impl FnOnce(&mut dyn Write) -> io::Result<()>,
    ) -> io::Result<()> {
        let path = self.path(dir, id);
        if path.is_file() {
            return Ok(());
        }
        // A store directory can vanish while a host stays open.
        fs::create_dir_all(self.root.join(dir))?;
        match Self::publish(&path, encode) {
            Err(_) if path.is_file() => Ok(()),
            result => result,
        }
    }

    fn publish(
        path: &Path,
        encode: impl FnOnce(&mut dyn Write) -> io::Result<()>,
    ) -> io::Result<()> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let (temp, file) = loop {
            let seq = NEXT.fetch_add(1, Ordering::Relaxed);
            let temp = path.with_extension(format!("{}.{}.tmp", std::process::id(), seq));
            match File::create_new(&temp) {
                Ok(file) => break (temp, file),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        };
        let result = (|| {
            let mut writer = BufWriter::new(file);
            encode(&mut writer)?;
            writer.flush()?;
            drop(writer);
            fs::rename(&temp, path)
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temp);
        }
        result
    }
}

// Bind the exact response bytes to the node. Change the domain if measurement semantics change.
fn measurement_digest(id: Id, json: &[u8]) -> blake3::Hash {
    blake3::Hasher::new()
        .update(b"mw measurements v1")
        .update(id.0.as_bytes())
        .update(json)
        .finalize()
}
