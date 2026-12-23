//! Imports of listening history.

use leptos::{prelude::*, task::spawn_local};
use uuid::Uuid;

use super::State;
use crate::api::{Answer, ApiError, imports};

impl State {
    pub fn load_imports(self) {
        spawn_local(async move {
            let answer = imports::imports().await;
            self.check(&answer);
            match answer {
                Ok(imports) => {
                    self.imports_error.set(None);
                    self.imports.set(Some(imports));
                }
                Err(error) => self.imports_error.set(Some(error)),
            }
        });
    }

    /// Tells how the start of an import went. True if it started.
    pub fn import_started<T>(self, answer: &Answer<T>) -> bool {
        self.check(answer);
        match answer {
            Ok(_) => {
                self.success("Successfully started importing");
                self.load_imports();
                true
            }
            Err(ApiError::AlreadyImporting) => {
                self.error("An import is already running on this account");
                false
            }
            Err(ApiError::UnreadableImport) => {
                self.error("The initialization failed, maybe your files are wrongly formatted");
                false
            }
            Err(error) => {
                self.error(format!("Could not start the import. {error}"));
                false
            }
        }
    }

    pub fn retry_import(self, job_id: Uuid) {
        spawn_local(async move {
            self.import_started(&imports::retry_import(job_id).await);
        });
    }

    pub fn remove_import(self, job_id: Uuid) {
        self.change(
            imports::remove_import(job_id),
            "Could not clean up your import",
            move |()| {
                self.success("Successfully cleaned up import");
                self.load_imports();
            },
        );
    }
}
