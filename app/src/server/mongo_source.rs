//! Where the data of the original application comes from: its running MongoDB
//! database, or a backup of it. The import treats both the same.

use std::time::Duration;

use bson::{Document, doc};
use futures_util::TryStreamExt;
use mongodb::{Client, Cursor, Database, options::ClientOptions};

use super::{
    mongo_archive::{self, Archive},
    mongo_import::ImportError,
};

const DEFAULT_DATABASE: &str = "your_spotify";
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// `add_language_to_user`, the last migration of version 1.20.1.
const LAST_MIGRATION: u64 = 1_708_973_485_302;

#[derive(Debug)]
pub enum Source {
    Backup(Archive),
    Database(Database),
}

impl Source {
    /// Connects to the database named in the connection string, or to the
    /// original application's default one.
    pub async fn connect(connection_string: &str) -> Result<Self, ImportError> {
        let mut options = ClientOptions::parse(connection_string)
            .await
            .map_err(|_| ImportError::InvalidConnectionString)?;
        options.server_selection_timeout = Some(CONNECT_TIMEOUT);
        options.connect_timeout = Some(CONNECT_TIMEOUT);
        let client =
            Client::with_options(options).map_err(|_| ImportError::InvalidConnectionString)?;
        let database = client
            .default_database()
            .unwrap_or_else(|| client.database(DEFAULT_DATABASE));
        Ok(Self::Database(database))
    }

    /// Fails unless this is the data of an up-to-date Your Spotify.
    pub async fn check(&self) -> Result<(), ImportError> {
        let state = match self {
            Self::Backup(archive) => archive.migrations().cloned(),
            Self::Database(database) => {
                let migrations = database.collection::<Document>("migrations");
                migrations.find_one(doc! {}).await?
            }
        };
        let state = state.ok_or(ImportError::NotYourSpotify)?;
        // Migrations are named `<timestamp>-<name>.js`.
        let last: Option<u64> = state
            .get_str("lastRun")
            .ok()
            .and_then(|name| name.split('-').next())
            .and_then(|timestamp| timestamp.parse().ok());
        if last.is_none_or(|last| last < LAST_MIGRATION) {
            return Err(ImportError::OutdatedSource);
        }
        Ok(())
    }

    /// The number of documents. An estimate if the database is running.
    pub async fn count(&self, collection: &str) -> Result<u64, ImportError> {
        Ok(match self {
            Self::Backup(archive) => archive.count(collection),
            Self::Database(database) => {
                let collection = database.collection::<Document>(collection);
                collection.estimated_document_count().await?
            }
        })
    }

    pub async fn read(&self, collection: &str, size: usize) -> Result<Batches, ImportError> {
        Ok(match self {
            Self::Backup(archive) => Batches::Backup(archive.read(collection, size)),
            Self::Database(database) => {
                let documents = database.collection(collection);
                let mut find = documents.find(doc! {});
                if collection == "users" {
                    // Large, and not needed
                    find = find.projection(doc! { "tracks": 0 });
                }
                Batches::Database {
                    cursor: Box::new(find.await?),
                    size,
                }
            }
        })
    }
}

pub enum Batches {
    Backup(mongo_archive::Batches),
    Database {
        cursor: Box<Cursor<Document>>,
        size: usize,
    },
}

impl Batches {
    /// The next documents, or `None` at the end of the collection.
    pub async fn next(&mut self) -> Result<Option<Vec<Document>>, ImportError> {
        let (cursor, size) = match self {
            Self::Backup(batches) => return Ok(batches.next().await?),
            Self::Database { cursor, size } => (cursor, *size),
        };
        let mut batch = Vec::with_capacity(size);
        while batch.len() < size {
            match cursor.try_next().await? {
                Some(document) => batch.push(document),
                None => break,
            }
        }
        Ok((!batch.is_empty()).then_some(batch))
    }
}
