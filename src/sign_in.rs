//! Signing in: first the server, then the newest way in that it offers.

use std::{cell::RefCell, rc::Rc};

use matrix_sdk::{
    Client,
    authentication::oauth::registration::{
        ApplicationType, ClientMetadata, Localized, OAuthGrantType,
    },
    reqwest::Url,
    ruma::{
        api::client::{
            account::register,
            discovery::get_authorization_server_metadata::v1::Prompt,
            session::get_login_types::v3::LoginType,
            uiaa::{AuthData, AuthType, Dummy, FallbackAcknowledgement, RegistrationToken},
        },
        serde::Raw,
    },
    utils::UrlOrQuery,
};
use tokio::sync::oneshot;
use uxide::prelude::*;

use crate::{
    account::Store,
    accounts::Accounts,
    error::{Error, explain},
    ui::{Field, FieldKind, Form, MainButton, Mark, Note, size},
};

/// Where the browser comes back to. The three slashes: an app's own address has no host
/// (RFC 8252), and Uxide wants `://` before a path.
const REDIRECT: &str = "io.github.k18k.snug:///signed-in";
/// The page of the app. The servers want its host to be the scheme above, backwards.
const HOMEPAGE: &str = "https://k18k.github.io/snug/";
const DEVICE: &str = "Snug";

/// Waits for the browser of the system. `Route::SignedIn` in lib.rs hands over what it brings.
#[derive(Clone, Default)]
pub struct Browser(Rc<RefCell<Option<oneshot::Sender<String>>>>);

impl Browser {
    /// The query of the address the browser came back with, or `None` if another visit began.
    async fn visit(&self, url: &str) -> Option<String> {
        let (sender, answer) = oneshot::channel();
        self.0.replace(Some(sender));
        open_url(url);
        answer.await.ok()
    }

    pub fn came_back(&self, query: String) {
        if let Some(waiting) = self.0.take() {
            // Nobody waits any more if the screen was closed.
            let _ = waiting.send(query);
        }
    }
}

/// A server that has answered, and a client for it that is not signed in yet.
#[derive(Clone)]
struct Server {
    client: Client,
    store: Store,
    offer: Offer,
}

/// The newest way to sign in that a server has.
#[derive(Clone, PartialEq)]
enum Offer {
    OAuth {
        can_create: bool,
    },
    Legacy {
        sso: Vec<Provider>,
        password: bool,
        registration: Registration,
    },
}

#[derive(Clone, PartialEq)]
struct Provider {
    /// `None` lets the server choose.
    id: Option<String>,
    name: String,
}

#[derive(Clone, Copy, PartialEq)]
enum Registration {
    Closed,
    Open,
    WithToken,
}

enum Entered {
    Yes,
    /// Another visit to the browser began before this one came back.
    TurnedBack,
}

impl Server {
    async fn discover(name: &str) -> Result<Self, Error> {
        let store = Store::new()?;
        let client = store
            .client()?
            .server_name_or_homeserver_url(name.trim())
            .build()
            .await?;
        let offer = match client.oauth().server_metadata().await {
            Ok(server) => Offer::OAuth {
                can_create: server.prompt_values_supported.contains(&Prompt::Create),
            },
            Err(error) if error.is_not_supported() => Self::legacy_offer(&client).await?,
            Err(error) => return Err(error.into()),
        };
        Ok(Self {
            client,
            store,
            offer,
        })
    }

    async fn legacy_offer(client: &Client) -> Result<Offer, Error> {
        let (mut sso, mut password) = (Vec::new(), false);
        for flow in client.matrix_auth().get_login_types().await?.flows {
            match flow {
                LoginType::Password(_) => password = true,
                LoginType::Sso(flow) if flow.identity_providers.is_empty() => {
                    sso.push(Provider {
                        id: None,
                        name: "single sign-on".into(),
                    });
                }
                LoginType::Sso(flow) => {
                    sso.extend(flow.identity_providers.into_iter().map(|p| Provider {
                        id: Some(p.id),
                        name: p.name,
                    }))
                }
                _ => {}
            }
        }
        // An empty request creates nothing: the server only says what it would want to know.
        let registration = match client
            .matrix_auth()
            .register(register::v3::Request::new())
            .await
        {
            Err(error) => match error.as_uiaa_response() {
                Some(info)
                    if info
                        .flows
                        .iter()
                        .all(|f| f.stages.contains(&AuthType::RegistrationToken)) =>
                {
                    Registration::WithToken
                }
                Some(_) => Registration::Open,
                None => Registration::Closed,
            },
            Ok(_) => Registration::Closed,
        };
        Ok(Offer::Legacy {
            sso,
            password,
            registration,
        })
    }

    async fn oauth(&self, browser: &Browser, create: bool) -> Result<Entered, Error> {
        let homepage = Url::parse(HOMEPAGE)?;
        let redirect = Url::parse(REDIRECT)?;
        let grant = OAuthGrantType::AuthorizationCode {
            redirect_uris: vec![redirect.clone()],
        };
        let mut app = ClientMetadata::new(
            ApplicationType::Native,
            vec![grant],
            Localized::new(homepage, []),
        );
        app.client_name = Some(Localized::new(DEVICE.to_owned(), []));

        let oauth = self.client.oauth();
        let mut login = oauth.login(redirect, None, Some(Raw::new(&app)?.into()), None);
        if create {
            login = login.prompt(vec![Prompt::Create]);
        }
        let page = login.build().await?;
        let Some(query) = browser.visit(page.url.as_str()).await else {
            oauth.abort_login(&page.state).await;
            return Ok(Entered::TurnedBack);
        };
        oauth.finish_login(UrlOrQuery::Query(query)).await?;
        Ok(Entered::Yes)
    }

    async fn sso(&self, browser: &Browser, provider: &Provider) -> Result<Entered, Error> {
        let auth = self.client.matrix_auth();
        let page = auth
            .get_sso_login_url(REDIRECT, provider.id.as_deref())
            .await?;
        let Some(query) = browser.visit(&page).await else {
            return Ok(Entered::TurnedBack);
        };
        auth.login_with_sso_callback(UrlOrQuery::Query(query))?
            .initial_device_display_name(DEVICE)
            .request_refresh_token()
            .await?;
        Ok(Entered::Yes)
    }

    async fn password(&self, name: &str, password: &str) -> Result<Entered, Error> {
        self.client
            .matrix_auth()
            .login_username(name.trim(), password)
            .initial_device_display_name(DEVICE)
            .request_refresh_token()
            .await?;
        Ok(Entered::Yes)
    }

    /// Goes through the steps the server wants. Those without a form here open in the browser.
    async fn register(&self, name: &str, password: &str, token: &str) -> Result<Entered, Error> {
        let mut request = register::v3::Request::new();
        request.username = Some(name.trim().to_owned());
        request.password = Some(password.to_owned());
        request.initial_device_display_name = Some(DEVICE.to_owned());
        request.refresh_token = true;
        loop {
            let Err(error) = self.client.matrix_auth().register(request.clone()).await else {
                return Ok(Entered::Yes);
            };
            let Some(info) = error.as_uiaa_response() else {
                return Err(error.into());
            };
            if let Some(problem) = &info.auth_error {
                return Err(problem.message.clone().into());
            }
            let next = info.flows.iter().min_by_key(|flow| flow.stages.len());
            let next = next.and_then(|flow| {
                flow.stages
                    .iter()
                    .find(|stage| !info.completed.contains(stage))
            });
            let session = info.session.clone();
            request.auth = Some(match next.ok_or("The server did not say what it wants.")? {
                AuthType::Dummy => {
                    let mut dummy = Dummy::new();
                    dummy.session = session;
                    AuthData::Dummy(dummy)
                }
                AuthType::RegistrationToken => {
                    let mut answer = RegistrationToken::new(token.trim().to_owned());
                    answer.session = session;
                    AuthData::RegistrationToken(answer)
                }
                other => {
                    let session = session.ok_or("The server did not start a session.")?;
                    let path = format!("_matrix/client/v3/auth/{other}/fallback/web");
                    let mut page = self.client.homeserver().join(&path)?;
                    page.query_pairs_mut().append_pair("session", &session);
                    open_url(page.as_str());
                    let done = Dialog::new("One more step")
                        .message("The server has a question in the browser. Come back when you have answered it.")
                        .action("Continue");
                    if !done.await {
                        return Err("The account was not created.".into());
                    }
                    AuthData::FallbackAcknowledgement(FallbackAcknowledgement::new(session))
                }
            });
        }
    }
}

/// The first page: which server.
#[component]
pub fn SignIn() -> impl IntoView {
    let server = signal("matrix.org".to_string());
    let busy = signal(false);
    let find = move || {
        spawn(async move {
            busy.set(true);
            match Server::discover(&server.get()).await {
                Ok(found) => {
                    let name = found
                        .client
                        .homeserver()
                        .host_str()
                        .unwrap_or_default()
                        .to_owned();
                    push(&name, move || ux! { WayIn { server: found.clone() } })
                }
                Err(error) => alert("No server found", &explain(&error)),
            }
            busy.set(false);
        });
    };
    ux! {
        Form {
            Mark {}
            Text { font_size: size::TITLE, bold: true, "A quiet place to talk" }
            Note {
                text: "Snug works with any Matrix server. Enter the one that has your account, or where you want a new one.",
            }
            Field { label: "Server", value: server, kind: FieldKind::Address }
            MainButton { text: "Continue", busy: busy, on_click: find }
        }
    }
}

/// What the user chose on the second page.
enum Way {
    OAuth { create: bool },
    Sso(Provider),
    Password,
    Register,
}

/// The second page: how to get in there.
#[component]
fn WayIn(server: Server) -> impl IntoView {
    let accounts = use_context::<Accounts>();
    let browser = stored(use_context::<Browser>());
    let busy = signal(false);
    let creating = signal(false);
    let (name, password, token) = (
        signal(String::new()),
        signal(String::new()),
        signal(String::new()),
    );
    let offer = server.offer.clone();
    let server = stored(server);

    let go = move |way: Way| {
        spawn(async move {
            let (server, browser) = (server.get(), browser.get());
            // The buttons stay alive while the browser is open: who turns back can try again.
            busy.set(matches!(way, Way::Password | Way::Register));
            let entered = match way {
                Way::OAuth { create } => server.oauth(&browser, create).await,
                Way::Sso(provider) => server.sso(&browser, &provider).await,
                Way::Password => server.password(&name.get(), &password.get()).await,
                Way::Register => {
                    server
                        .register(&name.get(), &password.get(), &token.get())
                        .await
                }
            };
            let added = match entered {
                Ok(Entered::Yes) => accounts.add(server.client, server.store).await,
                Ok(Entered::TurnedBack) => return,
                Err(error) => Err(error),
            };
            busy.set(false);
            if let Err(error) = added {
                alert("Not signed in", &explain(&error));
            }
        });
    };

    ux! {
        Form {
            match offer.clone() {
                Offer::OAuth { can_create } => {
                    Note {
                        text:
                            "This server signs you in on its own page. Your password stays there.",
                    }
                    MainButton {
                        text: "Open the sign-in page",
                        busy: busy,
                        on_click: move || go(Way::OAuth { create: false }),
                    }
                    if can_create {
                        Button {
                            on_click: move || go(Way::OAuth { create: true }),
                            "Create an account"
                        }
                    }
                }
                Offer::Legacy {
                    sso,
                    password: by_password,
                    registration,
                } => {
                    Note { text: "Use your account on this server." }
                    for provider in sso.clone() {
                        MainButton {
                            text: format!("Continue with {}", provider.name),
                            busy: busy,
                            on_click: move || go(Way::Sso(provider.clone())),
                        }
                    }
                    if creating.get() {
                        Field { label: "New user name", value: name, kind: FieldKind::Name }
                        Field {
                            label: "New password",
                            value: password,
                            kind: FieldKind::NewPassword,
                        }
                        if registration == Registration::WithToken {
                            Field {
                                label: "Invitation code of the server",
                                value: token,
                                kind: FieldKind::Code,
                            }
                        }
                        MainButton {
                            text: "Create the account",
                            busy: busy,
                            on_click: move || go(Way::Register),
                        }
                        Button { on_click: move || creating.set(false), "I have an account" }
                    } else if by_password {
                        Field { label: "User name", value: name, kind: FieldKind::Name }
                        Field { label: "Password", value: password, kind: FieldKind::Password }
                        MainButton {
                            text: "Sign in",
                            busy: busy,
                            on_click: move || go(Way::Password),
                        }
                        if registration != Registration::Closed {
                            Button { on_click: move || creating.set(true), "Create an account" }
                        }
                    }
                }
            }
        }
    }
}
