//! What went wrong, in words for people.

use matrix_sdk::{
    ClientBuildError, HttpError, authentication::oauth::OAuthError, ruma::api::error::ErrorKind,
};

/// Any error of the libraries. Nothing in Snug has to tell them apart, but for their words.
pub type Error = Box<dyn std::error::Error + Send + Sync>;

/// Says what happened and what to do next.
pub fn explain(error: &Error) -> String {
    if let Some(error) = error.downcast_ref::<matrix_sdk::Error>() {
        if let Some(kind) = error.client_api_error_kind() {
            return explain_kind(kind).unwrap_or_else(|| error.to_string());
        }
        if let matrix_sdk::Error::Http(error) = error {
            return explain_http(error);
        }
    } else if let Some(error) = error.downcast_ref::<HttpError>() {
        return explain_http(error);
    } else if let Some(OAuthError::Discovery(_)) = error.downcast_ref() {
        return "The sign-in page of this server does not answer. Try again later.".into();
    } else if error.is::<ClientBuildError>() {
        return "No Matrix server answers there. Check the address and your connection.".into();
    }
    error.to_string()
}

fn explain_http(error: &HttpError) -> String {
    let kind = error.client_api_error_kind().and_then(explain_kind);
    match (kind, error) {
        (Some(words), _) => words,
        (None, HttpError::Reqwest(_)) => {
            "The server does not answer. Check your connection and try again.".into()
        }
        (None, error) => error.to_string(),
    }
}

fn explain_kind(kind: &ErrorKind) -> Option<String> {
    let words = match kind {
        ErrorKind::Forbidden => "The server did not allow this.",
        ErrorKind::LimitExceeded(_) => "Too many tries. Wait a moment and try again.",
        ErrorKind::UserInUse => "This name is taken. Choose another one.",
        ErrorKind::InvalidUsername => {
            "This name does not work here. Use small letters, digits, dots and dashes."
        }
        ErrorKind::WeakPassword => "This password is too easy to guess. Choose a longer one.",
        ErrorKind::UserDeactivated => "This account was closed.",
        ErrorKind::NotFound => "The server cannot find this.",
        _ => return None,
    };
    Some(words.into())
}
