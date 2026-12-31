//! The questions a server asks before it does something important ("user-interactive
//! authentication"): for a new account, or for new identity keys.

use matrix_sdk::{
    Client,
    reqwest::Url,
    ruma::{
        UserId,
        api::client::uiaa::{
            AuthData, AuthType, Dummy, FallbackAcknowledgement, MatrixUserIdentifier, Password,
            RegistrationToken, UiaaInfo, UserIdentifier,
        },
    },
};
use uxide::prelude::*;

use crate::error::Error;

/// What the user has typed, for the stages that Snug has a field for.
pub enum Answers<'a> {
    Registration { token: &'a str },
    Password { user: &'a UserId, password: &'a str },
}

/// Answers the next stage of the shortest flow. One without a field here opens in the browser.
pub async fn answer(
    info: &UiaaInfo,
    homeserver: &Url,
    answers: &Answers<'_>,
) -> Result<AuthData, Error> {
    if let Some(problem) = &info.auth_error {
        return Err(problem.message.clone().into());
    }
    let flow = info.flows.iter().min_by_key(|flow| flow.stages.len());
    let next = flow.and_then(|flow| {
        flow.stages
            .iter()
            .find(|stage| !info.completed.contains(stage))
    });
    let session = info.session.clone();
    Ok(
        match (
            next.ok_or("The server did not say what it wants.")?,
            answers,
        ) {
            (AuthType::Dummy, _) => {
                let mut dummy = Dummy::new();
                dummy.session = session;
                AuthData::Dummy(dummy)
            }
            (AuthType::RegistrationToken, Answers::Registration { token }) => {
                let mut answer = RegistrationToken::new(token.trim().to_owned());
                answer.session = session;
                AuthData::RegistrationToken(answer)
            }
            (AuthType::Password, Answers::Password { user, password }) => {
                let user = UserIdentifier::Matrix(MatrixUserIdentifier::new(user.to_string()));
                let mut answer = Password::new(user, (*password).to_owned());
                answer.session = session;
                AuthData::Password(answer)
            }
            (other, _) => {
                let session = session.ok_or("The server did not start a session.")?;
                let mut page =
                    homeserver.join(&format!("_matrix/client/v3/auth/{other}/fallback/web"))?;
                page.query_pairs_mut().append_pair("session", &session);
                in_browser(&page).await?;
                AuthData::FallbackAcknowledgement(FallbackAcknowledgement::new(session))
            }
        },
    )
}

/// Does something that the server wants the password for: it says so in the answer to the first try.
pub async fn with_password<T, W: Future<Output = matrix_sdk::Result<T>>>(
    client: &Client,
    password: &str,
    work: impl Fn(Option<AuthData>) -> W,
) -> Result<T, Error> {
    let user = client.user_id().ok_or("Sign in first.")?;
    let mut auth = None;
    loop {
        match work(auth.take()).await {
            Ok(done) => return Ok(done),
            Err(error) => {
                let Some(info) = error.as_uiaa_response() else {
                    return Err(error.into());
                };
                let answers = Answers::Password { user, password };
                auth = Some(answer(info, &client.homeserver(), &answers).await?);
            }
        }
    }
}

/// Opens a page of the server, and waits until the user says that they are done there.
pub async fn in_browser(page: &Url) -> Result<(), Error> {
    open_url(page.as_str());
    let done = Dialog::new("One more step")
        .message("The server has a question in the browser. Come back when you have answered it.")
        .action("Continue");
    if done.await {
        Ok(())
    } else {
        Err("Nothing was changed.".into())
    }
}
