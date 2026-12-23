//! Uploaded export files and backups, in the folder `IMPORT_DIR`. The database
//! holds only their names, so that the folder can be moved.

use std::path::{Path, PathBuf};

use tokio::{
    fs::{self, File},
    io::AsyncWriteExt,
};
use uuid::Uuid;

/// Files that are deleted when this is dropped, unless they are kept. So an
/// upload that is cut off or refused leaves nothing behind.
#[derive(Debug)]
pub struct Uploads {
    folder: PathBuf,
    names: Vec<String>,
}

impl Uploads {
    pub async fn new(folder: &Path) -> std::io::Result<Self> {
        fs::create_dir_all(folder).await?;
        Ok(Self {
            folder: folder.to_owned(),
            names: Vec::new(),
        })
    }

    /// The name is made up: the browser's name for the file is not used.
    pub async fn create(&mut self, extension: &str) -> std::io::Result<Upload> {
        let name = format!("{}.{extension}", Uuid::new_v4());
        let path = self.folder.join(&name);
        self.names.push(name);
        Ok(Upload(File::create_new(path).await?))
    }

    pub fn names(&self) -> &[String] {
        &self.names
    }

    pub fn keep(mut self) {
        self.names.clear();
    }
}

impl Drop for Uploads {
    fn drop(&mut self) {
        delete(&self.folder, &self.names);
    }
}

pub struct Upload(File);

impl Upload {
    pub async fn write(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        self.0.write_all(bytes).await
    }

    /// Without this, the end of the file may still be on its way.
    pub async fn finish(mut self) -> std::io::Result<()> {
        self.0.flush().await
    }
}

pub fn delete(folder: &Path, names: &[String]) {
    for name in names {
        match std::fs::remove_file(folder.join(name)) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                tracing::warn!(name, %error, "cannot delete an import file");
            }
            _ => {}
        }
    }
}
