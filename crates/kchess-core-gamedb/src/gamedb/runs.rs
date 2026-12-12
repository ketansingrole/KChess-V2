use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::fs::File;
use std::io::{BufReader, BufWriter, Seek as _};
use std::path::Path;

use kchess_contracts::error::{CoreError, Result};

pub(crate) struct Runs {
    files: Vec<File>,
    temp: tempfile::TempDir,
    io: fn(std::io::Error) -> CoreError,
}

impl Runs {
    pub(crate) fn new(
        parent: &Path,
        prefix: &str,
        io: fn(std::io::Error) -> CoreError,
    ) -> Result<Runs> {
        Ok(Runs {
            files: Vec::new(),
            temp: tempfile::Builder::new()
                .prefix(prefix)
                .tempdir_in(parent)
                .map_err(io)?,
            io,
        })
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    pub(crate) fn spill(
        &mut self,
        write: impl FnOnce(&mut BufWriter<File>) -> std::io::Result<()>,
    ) -> Result<()> {
        let io = self.io;
        let path = self.temp.path().join(format!("run-{}", self.files.len()));
        let file = File::options()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(io)?;
        let mut out = BufWriter::with_capacity(1 << 20, file);
        write(&mut out).map_err(io)?;
        let mut file = out.into_inner().map_err(|e| io(e.into_error()))?;
        file.rewind().map_err(io)?;
        self.files.push(file);
        Ok(())
    }

    pub(crate) fn merge<T: Ord>(
        self,
        read: impl Fn(&mut BufReader<File>) -> std::io::Result<Option<T>>,
        mut each: impl FnMut(T) -> Result<()>,
    ) -> Result<()> {
        let io = self.io;
        let mut readers: Vec<_> = self
            .files
            .into_iter()
            .map(|file| BufReader::with_capacity(1 << 18, file))
            .collect();
        let mut heap = BinaryHeap::new();
        for (index, reader) in readers.iter_mut().enumerate() {
            if let Some(record) = read(reader).map_err(io)? {
                heap.push(Reverse((record, index)));
            }
        }
        while let Some(Reverse((record, index))) = heap.pop() {
            if let Some(reader) = readers.get_mut(index)
                && let Some(following) = read(reader).map_err(io)?
            {
                heap.push(Reverse((following, index)));
            }
            each(record)?;
        }
        Ok(())
    }
}
