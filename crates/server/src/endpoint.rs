//! `endpoint.json`: how a client finds a backend that runs without the desktop app.
//!
//! The file holds the port and the API token (ADR-019). Who may read it is decided by the file's
//! permissions, so whoever writes it must set them.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::auth::{ApiToken, TokenError};

/// Name of the file, next to the database.
pub const ENDPOINT_FILE: &str = "endpoint.json";

/// Name of the folder inside the install folder that holds the service's data (ADR-037).
pub const DATA_FOLDER: &str = "data";

/// The service's data folder when its program is `executable`: `data` beside it. The desktop app
/// looks for `endpoint.json` there, and the service keeps everything there.
#[must_use]
pub fn data_dir_beside(executable: &Path) -> Option<PathBuf> {
    executable.parent().map(|folder| folder.join(DATA_FOLDER))
}

/// Why an endpoint file could not be read.
#[derive(Debug, thiserror::Error)]
pub enum EndpointError {
    /// The text is not JSON with a `port` and a `token`.
    #[error("the endpoint file is not valid")]
    Invalid,
    /// The token in the file is not a token.
    #[error("the endpoint file has a bad token: {0}")]
    Token(#[from] TokenError),
}

/// Where a backend listens and the token it expects.
#[derive(Debug, Clone)]
pub struct Endpoint {
    /// Loopback port of the API.
    pub port: u16,
    /// The token every request must carry.
    pub token: ApiToken,
}

impl Endpoint {
    /// The file's contents.
    #[must_use]
    pub fn to_json(&self) -> String {
        json!({ "port": self.port, "token": self.token.as_str() }).to_string()
    }

    /// Reads the file's contents.
    pub fn from_json(text: &str) -> Result<Self, EndpointError> {
        let value: Value = serde_json::from_str(text).map_err(|_| EndpointError::Invalid)?;
        let port = value
            .get("port")
            .and_then(Value::as_u64)
            .and_then(|port| u16::try_from(port).ok())
            .ok_or(EndpointError::Invalid)?;
        let token = value
            .get("token")
            .and_then(Value::as_str)
            .ok_or(EndpointError::Invalid)?;
        Ok(Self {
            port,
            token: ApiToken::from_hex(token)?,
        })
    }

    /// The address of the API, for example `http://127.0.0.1:47821`.
    #[must_use]
    pub fn base_url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_data_in_a_folder_beside_the_program() {
        let folder = PathBuf::from("apps").join("SpiderRed");
        let program = folder.join("spiderred-service.exe");
        assert_eq!(data_dir_beside(&program), Some(folder.join("data")));
        assert_eq!(data_dir_beside(Path::new("")), None);
    }

    #[test]
    fn reads_back_what_it_wrote() {
        let endpoint = Endpoint {
            port: 47_821,
            token: ApiToken::generate().unwrap(),
        };
        let again = Endpoint::from_json(&endpoint.to_json()).unwrap();
        assert_eq!(again.port, 47_821);
        assert_eq!(again.token.as_str(), endpoint.token.as_str());
        assert_eq!(again.base_url(), "http://127.0.0.1:47821");
    }

    #[test]
    fn rejects_files_that_are_not_endpoints() {
        let good = "ab".repeat(32);
        for text in [
            "",
            "not json",
            "[]",
            r#"{"port":1}"#,
            r#"{"token":"x"}"#,
            r#"{"port":70000,"token":"abababababababababababababababababababababababababababababababab"}"#,
            r#"{"port":1,"token":"short"}"#,
        ] {
            assert!(Endpoint::from_json(text).is_err(), "{text}");
        }
        assert!(Endpoint::from_json(&format!(r#"{{"port":1,"token":"{good}"}}"#)).is_ok());
    }
}
