use crate::Id;
use serde::Serialize;
use std::{
    fs::{self, File},
    io::{self, BufWriter, Write},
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

    pub fn object<T: Artifact>(&self, id: Id) -> Result<Option<T>, String> {
        match fs::read(self.root.join("objects").join(id.to_string())) {
            Ok(bytes) => T::decode(&bytes).map(Some),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.to_string()),
        }
    }

    pub(crate) fn read(&self, dir: &str, id: Id) -> Result<Vec<u8>, String> {
        fs::read(self.root.join(dir).join(id.to_string())).map_err(|e| format!("{dir}/{id}: {e}"))
    }

    pub(crate) fn literal(&self, id: Id) -> Result<File, String> {
        File::open(self.root.join("literals").join(id.to_string()))
            .map_err(|e| format!("literals/{id}: {e}"))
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
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = self.root.join(dir).join(id.to_string());
        if path.is_file() {
            return Ok(());
        }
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
            fs::rename(&temp, &path)
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temp);
            if path.is_file() {
                return Ok(());
            }
        }
        result
    }
}
