//! Data of the original application, as a backup like `mongodump --archive`
//! makes, or in a running MongoDB.

use std::{collections::HashMap, io::Write};

use app::server::{mongo_archive::Archive, mongo_source::Source};
use bson::{Bson, DateTime, Document, doc, oid::ObjectId};
use flate2::{Compression, write::GzEncoder};
use mongodb::{Client, Database};
use serde_json::Value;
use uuid::Uuid;

use super::TestResult;

const END_OF_BLOCK: [u8; 4] = [0xff; 4];
/// Small enough that the parts of large collections alternate.
const DOCUMENTS_PER_BLOCK: usize = 50;

pub struct Backup {
    pub database: &'static str,
    collections: Vec<(&'static str, Vec<Document>)>,
}

impl Backup {
    pub fn new() -> Self {
        Self {
            database: "your_spotify",
            collections: Vec::new(),
        }
    }

    /// `golden/dataset.json`, in the original's format.
    pub fn of_dataset() -> TestResult<Self> {
        let data: Value = serde_json::from_str(include_str!("../golden/dataset.json"))?;
        let list = |name: &str| data[name].as_array().cloned().unwrap_or_default();
        let tracks: HashMap<String, Value> = list("tracks")
            .into_iter()
            .filter_map(|track| Some((track["id"].as_str()?.to_owned(), track)))
            .collect();

        let users = list("users");
        let mut owners = Vec::new();
        let mut old_users = Vec::new();
        for user in &users {
            let id = ObjectId::parse_str(user["_id"].as_str().unwrap_or_default())?;
            let mut document = bson::to_document(user)?;
            document.insert("_id", id);
            old_users.push(document);
            owners.push(id);
        }

        let mut infos = Vec::new();
        for play in list("plays") {
            let (owner, id, at): (usize, String, i64) = serde_json::from_value(play)?;
            let track = tracks.get(&id).ok_or("unknown track")?;
            let mut info = doc! {
                "owner": owners.get(owner).ok_or("unknown user")?,
                "id": &id,
                "albumId": bson::to_bson(&track["album"])?,
                "primaryArtistId": bson::to_bson(&track["artists"][0])?,
                "artistIds": bson::to_bson(&track["artists"])?,
                "durationMs": bson::to_bson(&track["duration_ms"])?,
                "played_at": DateTime::from_millis(at),
            };
            let blacklist = users[owner]["settings"]["blacklistedArtists"].as_array();
            if blacklist.is_some_and(|list| list.contains(&track["artists"][0])) {
                info.insert("blacklistedBy", vec![Bson::from("artist")]);
            }
            infos.push(info);
        }

        // The users come last, although plays need them.
        let mut backup = Self::new().with("infos", infos);
        for name in ["artists", "albums", "tracks"] {
            let documents = list(name)
                .iter()
                .map(bson::to_document)
                .collect::<Result<_, _>>()?;
            backup = backup.with(name, documents);
        }
        Ok(backup.with("users", old_users).migrated())
    }

    pub fn with(mut self, collection: &'static str, documents: Vec<Document>) -> Self {
        self.collections.push((collection, documents));
        self
    }

    /// As version 1.20.1 leaves its database.
    pub fn migrated(self) -> Self {
        let state = doc! { "lastRun": "1708973485302-add_language_to_user.js", "migrations": [] };
        self.with("migrations", vec![state])
    }

    pub fn bytes(&self) -> TestResult<Vec<u8>> {
        let mut file = 0x8199_e26d_u32.to_le_bytes().to_vec();
        let about = doc! { "concurrent_collections": 4, "version": "0.1", "server_version": "8.0.0", "tool_version": "100.10.0" };
        about.to_writer(&mut file)?;
        let name = |collection| doc! { "db": self.database, "collection": collection };
        for (collection, documents) in &self.collections {
            let mut about = name(collection);
            about.insert("metadata", "{\"indexes\":[]}");
            about.insert("size", i32::try_from(documents.len())?);
            about.insert("type", "collection");
            about.to_writer(&mut file)?;
        }
        // A view has no documents.
        let mut view = name(&"a_view");
        view.insert("type", "view");
        view.to_writer(&mut file)?;
        file.extend(END_OF_BLOCK);

        let mut parts: Vec<_> = self
            .collections
            .iter()
            .map(|(name, documents)| (name, documents.chunks(DOCUMENTS_PER_BLOCK)))
            .collect();
        while !parts.is_empty() {
            let mut left = Vec::new();
            for (collection, mut chunks) in parts {
                let documents = chunks.next();
                let mut header = name(collection);
                header.insert("EOF", documents.is_none());
                header.insert("CRC", 0_i64);
                header.to_writer(&mut file)?;
                for document in documents.unwrap_or_default() {
                    document.to_writer(&mut file)?;
                }
                file.extend(END_OF_BLOCK);
                if documents.is_some() {
                    left.push((collection, chunks));
                }
            }
            parts = left;
        }
        Ok(file)
    }

    /// With `--gzip`
    pub fn compressed(&self) -> TestResult<Vec<u8>> {
        let mut file = GzEncoder::new(Vec::new(), Compression::fast());
        file.write_all(&self.bytes()?)?;
        Ok(file.finish()?)
    }

    /// Puts the same data into a new database on the server at `MONGO_TEST_URL`.
    pub async fn store(&self) -> TestResult<Database> {
        let url =
            std::env::var("MONGO_TEST_URL").map_err(|_| "set MONGO_TEST_URL to run this test")?;
        let client = Client::with_uri_str(url).await?;
        let database = client.database(&format!("test_{}", ObjectId::new()));
        for (name, documents) in &self.collections {
            if !documents.is_empty() {
                let collection = database.collection::<Document>(name);
                collection.insert_many(documents).await?;
            }
        }
        Ok(database)
    }

    pub async fn open(&self) -> TestResult<OpenBackup> {
        OpenBackup::of(&self.compressed()?).await
    }
}

/// A backup in a file that is deleted at the end.
pub struct OpenBackup {
    pub source: Source,
    _file: TemporaryFile,
}

impl OpenBackup {
    pub async fn of(bytes: &[u8]) -> TestResult<Self> {
        let path = std::env::temp_dir().join(format!("{}.archive", Uuid::new_v4()));
        std::fs::write(&path, bytes)?;
        let file = TemporaryFile(path.clone());
        Ok(Self {
            source: Source::Backup(Archive::open(path).await?),
            _file: file,
        })
    }
}

struct TemporaryFile(std::path::PathBuf);

impl Drop for TemporaryFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}
