use crate::{Crease, FaceGroups, Mesh};
use mw_core::Artifact;
use std::io::{self, Write};

// A fixed 32-byte header precedes aligned flat arrays. Variable-sized groups come last.
const MAGIC: &[u8; 4] = b"MWM\0";
const VERSION: u32 = 1;

fn count(w: &mut dyn Write, len: usize) -> io::Result<()> {
    let n = u32::try_from(len).map_err(|_| io::Error::other("mesh field exceeds u32"))?;
    w.write_all(&n.to_le_bytes())
}

// Batch the flat arrays without allocating a second copy of the mesh or
// dispatching a write through the trait object for every coordinate and index.
fn array<T: Copy, const N: usize>(
    w: &mut dyn Write,
    values: &[T],
    bytes: impl Fn(T) -> [u8; N],
) -> io::Result<()> {
    const BLOCK: usize = 8192;
    if values.len() < 128 {
        for &value in values {
            w.write_all(&bytes(value))?;
        }
        return Ok(());
    }
    let mut buffer = [[0; N]; BLOCK];
    for chunk in values.chunks(BLOCK) {
        let out = &mut buffer[..chunk.len()];
        for (dst, &value) in out.iter_mut().zip(chunk) {
            *dst = bytes(value);
        }
        w.write_all(out.as_flattened())?;
    }
    Ok(())
}

#[test]
fn blocks_preserve_scalar_bytes_across_partial_writes() {
    struct ShortWriter(Vec<u8>);
    impl Write for ShortWriter {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            let n = bytes.len().min(127);
            self.0.extend_from_slice(&bytes[..n]);
            Ok(n)
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let ids: Vec<_> = (0..16_387u32).collect();
    let coords: Vec<_> = ids.iter().map(|&i| -f64::from(i) / 3.).collect();
    let mut output = ShortWriter(Vec::new());
    array(&mut output, &coords, f64::to_le_bytes).unwrap();
    array(&mut output, &ids, u32::to_le_bytes).unwrap();
    let expected = coords
        .into_iter()
        .flat_map(f64::to_le_bytes)
        .chain(ids.into_iter().flat_map(u32::to_le_bytes));
    assert!(output.0.into_iter().eq(expected));
}

impl Artifact for Mesh {
    fn byte_size(&self) -> usize {
        size_of::<Self>()
            + size_of_val(self.positions())
            + size_of_val(self.indices())
            + size_of_val(self.face_offsets())
            + size_of_val(self.creases())
            + self
                .face_groups()
                .iter()
                .map(|(name, group)| {
                    size_of::<(String, Vec<u32>)>() + name.capacity() + group.capacity() * 4
                })
                .sum::<usize>()
    }

    fn encode(&self, w: &mut dyn Write) -> io::Result<()> {
        w.write_all(MAGIC)?;
        w.write_all(&VERSION.to_le_bytes())?;
        for n in [
            self.positions().len(),
            self.indices().len(),
            self.face_offsets().len(),
            self.creases().len(),
            self.face_groups().len(),
            0,
        ] {
            count(w, n)?;
        }
        array(w, self.positions().as_flattened(), f64::to_le_bytes)?;
        for c in self.creases() {
            for index in c.edge {
                w.write_all(&index.to_le_bytes())?;
            }
            w.write_all(&c.sharpness.to_le_bytes())?;
        }
        array(w, self.indices(), u32::to_le_bytes)?;
        array(w, self.face_offsets(), u32::to_le_bytes)?;
        for (name, faces) in self.face_groups() {
            count(w, name.len())?;
            w.write_all(name.as_bytes())?;
            count(w, faces.len())?;
            array(w, faces, u32::to_le_bytes)?;
        }
        Ok(())
    }

    fn decode(bytes: &[u8]) -> Result<Self, String> {
        let mut r = Reader(bytes);
        if r.take(4)? != MAGIC || r.u32()? != VERSION {
            return Err("unsupported mesh format or version".into());
        }
        let points = r.len()?;
        let indices = r.len()?;
        let offsets = r.len()?;
        let creases = r.len()?;
        let groups = r.len()?;
        if r.u32()? != 0 {
            return Err("unsupported mesh flags".into());
        }
        let positions = r.array(points, 24, |r| Ok([r.f64()?, r.f64()?, r.f64()?]))?;
        let creases = r.array(creases, 16, |r| {
            Ok(Crease {
                edge: [r.u32()?, r.u32()?],
                sharpness: r.f64()?,
            })
        })?;
        let indices = r.array(indices, 4, Reader::u32)?;
        let offsets = r.array(offsets, 4, Reader::u32)?;
        let mut names = FaceGroups::new();
        for _ in 0..groups {
            let len = r.len()?;
            let name = std::str::from_utf8(r.take(len)?)
                .map_err(|e| e.to_string())?
                .to_owned();
            let count = r.len()?;
            let faces = r.array(count, 4, Reader::u32)?;
            if names.insert(name, faces).is_some() {
                return Err("duplicate face group".into());
            }
        }
        if !r.0.is_empty() {
            return Err("trailing mesh data".into());
        }
        Self::new(positions, indices, offsets, names, creases)
    }
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        let (head, tail) = self.0.split_at_checked(n).ok_or("truncated mesh")?;
        self.0 = tail;
        Ok(head)
    }

    fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }

    fn len(&mut self) -> Result<usize, String> {
        Ok(self.u32()? as usize)
    }

    fn f64(&mut self) -> Result<f64, String> {
        Ok(f64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }

    // Check available bytes before allocating from an untrusted length.
    fn array<T>(
        &mut self,
        n: usize,
        width: usize,
        read: impl Fn(&mut Self) -> Result<T, String>,
    ) -> Result<Vec<T>, String> {
        if n > self.0.len() / width {
            return Err("truncated mesh array".into());
        }
        (0..n).map(|_| read(self)).collect()
    }
}
