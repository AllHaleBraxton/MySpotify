//! Sends the files of an export or a backup. Server functions cannot do this without
//! holding all files in memory.

use serde::Deserialize;
use shared::import::{ImportKind, UnknownAccounts};
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::{FileList, FormData, HtmlInputElement, RequestInit, Response};

use crate::api::{Answer, ApiError};

pub fn names(input: &HtmlInputElement) -> Vec<String> {
    let Some(files) = input.files() else {
        return Vec::new();
    };
    let files = (0..files.length()).filter_map(|index| files.item(index));
    files.map(|file| file.name()).collect()
}

/// `unknown` is only for backups.
pub async fn send(
    kind: ImportKind,
    files: &FileList,
    unknown: Option<UnknownAccounts>,
) -> Answer<()> {
    let path = match unknown {
        Some(unknown) => format!("/import/{kind}?unknown={unknown}"),
        None => format!("/import/{kind}"),
    };
    let (status, body) = post(&path, files)
        .await
        .map_err(|_| ApiError::Unreachable)?;
    read(status, &body)
}

async fn post(path: &str, files: &FileList) -> Result<(u16, String), JsValue> {
    let form = FormData::new()?;
    for file in (0..files.length()).filter_map(|index| files.item(index)) {
        form.append_with_blob_and_filename("imports", &file, &file.name())?;
    }
    let request = RequestInit::new();
    request.set_method("POST");
    request.set_body(&form);
    let window = web_sys::window().ok_or(JsValue::NULL)?;
    let response = window.fetch_with_str_and_init(path, &request);
    let response: Response = JsFuture::from(response).await?.dyn_into()?;
    let body = JsFuture::from(response.text()?).await?;
    Ok((response.status(), body.as_string().unwrap_or_default()))
}

#[derive(Default, Deserialize)]
struct Problem {
    code: Option<String>,
}

fn read(status: u16, body: &str) -> Answer<()> {
    if (200..300).contains(&status) {
        return Ok(());
    }
    let problem: Problem = serde_json::from_str(body).unwrap_or_default();
    Err(match problem.code.as_deref() {
        Some("ALREADY_IMPORTING") => ApiError::AlreadyImporting,
        Some("IMPORT_INIT_FAILED") => ApiError::UnreadableImport,
        Some("BACKUP_UNREADABLE") => ApiError::UnreadableBackup,
        Some("BACKUP_NOT_YOUR_SPOTIFY") => ApiError::NotYourSpotify,
        Some("BACKUP_OUTDATED") => ApiError::OutdatedMongoData,
        Some("BACKUP_UNKNOWN_ACCOUNT") => ApiError::UnknownAccount,
        Some("BACKUP_SEVERAL_ACCOUNTS") => ApiError::SeveralAccounts,
        Some("NOT_ADMIN") => ApiError::NotAdmin,
        Some("NOT_LOGGED") => ApiError::NotLogged,
        _ if status == 400 || status == 413 => ApiError::Malformed,
        _ => ApiError::Internal,
    })
}

#[cfg(test)]
mod tests {
    use axum::{body::to_bytes, response::IntoResponse};

    use super::*;

    #[tokio::test]
    async fn understands_the_answers_of_the_server() -> Result<(), axum::Error> {
        let errors = [
            ApiError::AlreadyImporting,
            ApiError::UnreadableImport,
            ApiError::UnreadableBackup,
            ApiError::NotYourSpotify,
            ApiError::OutdatedMongoData,
            ApiError::UnknownAccount,
            ApiError::SeveralAccounts,
            ApiError::NotAdmin,
            ApiError::NotLogged,
            ApiError::Malformed,
            ApiError::Internal,
        ];
        for error in errors {
            let response = error.into_response();
            let status = response.status().as_u16();
            let body = to_bytes(response.into_body(), 1000).await?;
            let body = String::from_utf8_lossy(&body);
            assert_eq!(read(status, &body), Err(error));
        }
        assert_eq!(read(200, "{\"code\":\"IMPORT_STARTED\"}"), Ok(()));
        Ok(())
    }
}
