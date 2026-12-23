//! Reads the backups that `mongodump --archive` makes, with or without
//! `--gzip`. No MongoDB server is needed.
//!
//! An archive is a magic number, then blocks. A block is a list of BSON
//! documents that ends with -1 where the length of the next one would be. The
//! first block describes the backup. Each other one starts with a header that
//! names a collection, followed by a part of its documents. The parts of
//! several collections can alternate. An empty block with `EOF` in its header
//! ends a collection.

use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::{self, BufRead, BufReader, ErrorKind, Read},
    path::{Path, PathBuf},
};

use bson::Document;
use flate2::bufread::MultiGzDecoder;
use tokio::{sync::mpsc, task::spawn_blocking};

const MAGIC: [u8; 4] = 0x8199_e26d_u32.to_le_bytes();
const GZIP: [u8; 2] = [0x1f, 0x8b];
const END_OF_BLOCK: i32 = -1;
/// The length and the final zero byte.
const SMALLEST_DOCUMENT: usize = 5;
/// MongoDB allows 16 MiB, and a little more for its own documents.
const LARGEST_DOCUMENT: usize = 17 * 1024 * 1024;
const DEFAULT_DATABASE: &str = "your_spotify";

#[derive(Debug, thiserror::Error)]
pub enum ArchiveError {
    #[error("this is not a complete backup made with mongodump --archive")]
    Damaged,
    #[error("cannot read the backup: {0}")]
    Io(io::Error),
}

impl From<io::Error> for ArchiveError {
    fn from(error: io::Error) -> Self {
        match error.kind() {
            // Cut off, or not what the decompression expects
            ErrorKind::UnexpectedEof | ErrorKind::InvalidData | ErrorKind::InvalidInput => {
                Self::Damaged
            }
            _ => Self::Io(error),
        }
    }
}

/// One database in a backup that was read to its end once, so it is complete.
#[derive(Debug)]
pub struct Archive {
    path: PathBuf,
    database: String,
    /// The number of documents in each collection.
    counts: HashMap<String, u64>,
    /// The first document of the collection `migrations`.
    migrations: Option<Document>,
}

impl Archive {
    pub async fn open(path: impl Into<PathBuf>) -> Result<Self, ArchiveError> {
        let path = path.into();
        in_background(move || Self::scan(path)).await
    }

    fn scan(path: PathBuf) -> Result<Self, ArchiveError> {
        let mut blocks = Blocks::open(&path)?;
        let mut unfinished = blocks.collections()?;
        let mut counts: HashMap<Namespace, u64> = HashMap::new();
        let mut migrations: HashMap<String, Document> = HashMap::new();
        while let Some(header) = blocks.header()? {
            if header.is_end {
                unfinished.remove(&header.namespace);
            }
            let is_state = header.namespace.collection == "migrations";
            let count = counts.entry(header.namespace.clone()).or_default();
            while let Some(document) = blocks.document()? {
                *count += 1;
                if is_state && !migrations.contains_key(&header.namespace.database) {
                    migrations.insert(header.namespace.database.clone(), parse(document)?);
                }
            }
        }
        if !unfinished.is_empty() {
            return Err(ArchiveError::Damaged);
        }

        // A backup can contain all databases of a server.
        let database = if migrations.contains_key(DEFAULT_DATABASE) {
            DEFAULT_DATABASE.to_owned()
        } else {
            migrations.keys().min().cloned().unwrap_or_default()
        };
        Ok(Self {
            path,
            migrations: migrations.remove(&database),
            counts: counts
                .into_iter()
                .filter(|(namespace, _)| namespace.database == database)
                .map(|(namespace, count)| (namespace.collection, count))
                .collect(),
            database,
        })
    }

    pub fn migrations(&self) -> Option<&Document> {
        self.migrations.as_ref()
    }

    pub fn count(&self, collection: &str) -> u64 {
        self.counts.get(collection).copied().unwrap_or_default()
    }

    /// Reads a collection in batches, while the caller handles them.
    pub fn read(&self, collection: &str, batch_size: usize) -> Batches {
        let (sender, batches) = mpsc::channel(1);
        let path = self.path.clone();
        let wanted = Namespace {
            database: self.database.clone(),
            collection: collection.to_owned(),
        };
        spawn_blocking(move || {
            // The other side may stop listening, which ends this as well.
            if let Err(error) = send_batches(&path, &wanted, batch_size, &sender) {
                let _ = sender.blocking_send(Err(error));
            }
        });
        Batches {
            batches,
            left: self.count(collection),
        }
    }
}

type Batch = Result<Vec<Document>, ArchiveError>;

pub struct Batches {
    batches: mpsc::Receiver<Batch>,
    left: u64,
}

impl Batches {
    /// `None` at the end of the collection.
    pub async fn next(&mut self) -> Result<Option<Vec<Document>>, ArchiveError> {
        match self.batches.recv().await {
            Some(batch) => {
                let batch = batch?;
                self.left = self.left.saturating_sub(batch.len() as u64);
                Ok(Some(batch))
            }
            None if self.left == 0 => Ok(None),
            None => Err(ArchiveError::Damaged),
        }
    }
}

fn send_batches(
    path: &Path,
    wanted: &Namespace,
    batch_size: usize,
    sender: &mpsc::Sender<Batch>,
) -> Result<(), ArchiveError> {
    let mut blocks = Blocks::open(path)?;
    blocks.collections()?;
    let mut batch = Vec::new();
    while let Some(header) = blocks.header()? {
        let is_wanted = header.namespace == *wanted;
        while let Some(document) = blocks.document()? {
            if !is_wanted {
                continue;
            }
            batch.push(parse(document)?);
            if batch.len() == batch_size
                && sender
                    .blocking_send(Ok(std::mem::take(&mut batch)))
                    .is_err()
            {
                return Ok(());
            }
        }
        if is_wanted && header.is_end {
            break;
        }
    }
    if !batch.is_empty() {
        let _ = sender.blocking_send(Ok(batch));
    }
    Ok(())
}

/// Reading and decompressing would hold up other requests.
async fn in_background<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, ArchiveError> + Send + 'static,
) -> Result<T, ArchiveError> {
    spawn_blocking(work)
        .await
        .map_err(|error| ArchiveError::Io(io::Error::other(error)))?
}

/// Not the parser's message: it could quote the document.
fn parse(document: &[u8]) -> Result<Document, ArchiveError> {
    bson::from_slice(document).map_err(|_| ArchiveError::Damaged)
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Namespace {
    database: String,
    collection: String,
}

impl Namespace {
    fn read(document: &Document) -> Result<Self, ArchiveError> {
        let text = |name| document.get_str(name).map(str::to_owned);
        match (text("db"), text("collection")) {
            (Ok(database), Ok(collection)) => Ok(Self {
                database,
                collection,
            }),
            _ => Err(ArchiveError::Damaged),
        }
    }
}

struct Header {
    namespace: Namespace,
    is_end: bool,
}

struct Blocks {
    file: Box<dyn Read>,
    /// The last document. Kept, so that not each one needs new memory.
    buffer: Vec<u8>,
}

impl Blocks {
    fn open(path: &Path) -> Result<Self, ArchiveError> {
        let mut file = BufReader::new(File::open(path)?);
        let mut file: Box<dyn Read> = if file.fill_buf()?.starts_with(&GZIP) {
            Box::new(BufReader::new(MultiGzDecoder::new(file)))
        } else {
            Box::new(file)
        };
        let mut magic = [0; 4];
        file.read_exact(&mut magic)?;
        if magic != MAGIC {
            return Err(ArchiveError::Damaged);
        }
        Ok(Self {
            file,
            buffer: Vec::new(),
        })
    }

    /// Reads the first block: the collections that the backup should contain.
    fn collections(&mut self) -> Result<HashSet<Namespace>, ArchiveError> {
        // About the versions of MongoDB and mongodump
        self.document()?.ok_or(ArchiveError::Damaged)?;
        let mut collections = HashSet::new();
        while let Some(document) = self.document()? {
            let document = parse(document)?;
            // Views have no documents of their own.
            if document.get_str("type") != Ok("view") {
                collections.insert(Namespace::read(&document)?);
            }
        }
        Ok(collections)
    }

    /// Starts the next block. `None` at the end of the file.
    fn header(&mut self) -> Result<Option<Header>, ArchiveError> {
        let mut length = [0; 4];
        if self.file.read(&mut length[..1])? == 0 {
            return Ok(None);
        }
        self.file.read_exact(&mut length[1..])?;
        let document = self
            .rest_of_document(length)?
            .ok_or(ArchiveError::Damaged)?;
        let document = parse(document)?;
        Ok(Some(Header {
            namespace: Namespace::read(&document)?,
            is_end: document.get_bool("EOF").unwrap_or(false),
        }))
    }

    /// The next document of this block, or `None` at its end.
    fn document(&mut self) -> Result<Option<&[u8]>, ArchiveError> {
        let mut length = [0; 4];
        self.file.read_exact(&mut length)?;
        self.rest_of_document(length)
    }

    fn rest_of_document(&mut self, length: [u8; 4]) -> Result<Option<&[u8]>, ArchiveError> {
        let number = i32::from_le_bytes(length);
        if number == END_OF_BLOCK {
            return Ok(None);
        }
        let size = usize::try_from(number).map_err(|_| ArchiveError::Damaged)?;
        if !(SMALLEST_DOCUMENT..=LARGEST_DOCUMENT).contains(&size) {
            return Err(ArchiveError::Damaged);
        }
        self.buffer.resize(size, 0);
        let (start, rest) = self.buffer.split_at_mut(length.len());
        start.copy_from_slice(&length);
        self.file.read_exact(rest)?;
        Ok(Some(&self.buffer))
    }
}
