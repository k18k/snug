//! The accounts of this phone: who is shown, switching, adding and signing out.

use matrix_sdk::ruma::OwnedMxcUri;
use uxide::prelude::*;

use crate::{
    account::Account,
    accounts::Accounts,
    error::explain,
    media::Avatar,
    security::Security,
    sign_in::SignIn,
    ui::{RADIUS, size, space},
};

#[component]
pub fn Profiles() -> impl IntoView {
    let accounts = use_context::<Accounts>();
    ux! {
        ScrollView {
            grow: 1,
            padding: space::M,
            gap: space::S,
            background: Color::Background,
            for account in accounts.list() {
                Profile { account: account }
            }
            if let Load::Ready(accounts) = accounts.get() {
                if let Some(account) = accounts.first().cloned() {
                    Button {
                        on_click: move || {
                            let client = account.client.clone();
                            push("Security", move || ux! { Security { client: client.clone() } })
                        },
                        "Security"
                    }
                }
            }
            Button { on_click: || push("Add an account", || ux! { SignIn {} }), "Add an account" }
        }
    }
}

#[component]
fn Profile(account: Account) -> impl IntoView {
    let accounts = use_context::<Accounts>();
    let id = account.user_id.to_string();
    let name = signal(account.user_id.localpart().to_owned());
    let picture = signal(None::<OwnedMxcUri>);
    let shown = accounts.list().first() == Some(&account);
    let client = account.client.clone();
    let account = stored(account);

    spawn(async move {
        let me = account.get().client;
        let me = me.account();
        // Without a connection the name in the user ID has to do.
        if let Ok(Some(own)) = me.get_display_name().await {
            name.set(own);
        }
        picture.set(me.get_avatar_url().await.ok().flatten());
    });

    let sign_out = move || {
        spawn(async move {
            let sure = Dialog::new("Sign out?")
            .message("Messages that only this phone can read are lost, unless your keys are backed up.")
            .action("Sign out")
            .destructive();
            if sure.await
                && let Err(error) = accounts.sign_out(&account.get()).await
            {
                alert("Signed out on this phone only", &explain(&error));
            }
        })
    };

    ux! {
        Row {
            padding: space::M,
            gap: space::M,
            align: Align::Center,
            corner_radius: RADIUS,
            background: Color::Surface,
            on_click: async move || accounts.show(&account.get()).await,
            Avatar { client: client, name: name, picture: picture, size: 48 }
            View {
                grow: 1,
                gap: space::XS,
                Text { font_size: size::BODY, weight: Weight::Semibold, max_lines: 1, "{name}" }
                Text { font_size: size::SMALL, color: Color::SecondaryText, max_lines: 1, "{id}" }
            }
            if shown { Icon { path: icons::CHECK, color: Color::Accent } }
            IconButton {
                icon: icons::LOG_OUT,
                label: format!("Sign out {id}"),
                color: Color::SecondaryText,
                on_click: sign_out,
            }
        }
    }
}
