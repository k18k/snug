//! Whether this device can read everything: confirming it, and the backup of the keys.

use futures_util::{StreamExt, stream};
use matrix_sdk::{
    Client,
    encryption::{CrossSigningResetAuthType, VerificationState, recovery::RecoveryState},
};
use uxide::prelude::*;

use crate::{
    error::{Error, explain},
    ui::{Field, FieldKind, Form, MainButton, Note, OWN, RADIUS, size, space},
    uiaa::{self, Answers},
    verification::Verify,
};

/// How well the keys of the user are.
#[derive(Clone, Copy, PartialEq)]
pub enum Safety {
    Checking,
    /// Nobody can tell yet that this device belongs to the user, and older messages stay closed.
    Unconfirmed {
        recovery_key: bool,
        other_device: bool,
    },
    /// All is well here, but nothing is left when the phone is lost.
    NoBackup,
    Safe,
}

pub fn safety(client: &Client) -> Signal<Safety> {
    let safety = signal(Safety::Checking);
    let encryption = client.encryption();
    spawn(async move {
        encryption.wait_for_e2ee_initialization_tasks().await;
        let confirmed = encryption.verification_state().map(drop);
        let mut changes = stream::select(confirmed, encryption.recovery().state_stream().map(drop));
        while changes.next().await.is_some() {
            let recovery = encryption.recovery().state();
            safety.set(match (encryption.verification_state().get(), recovery) {
                (VerificationState::Unknown, _) | (_, RecoveryState::Unknown) => Safety::Checking,
                (VerificationState::Verified, RecoveryState::Enabled) => Safety::Safe,
                (VerificationState::Verified, RecoveryState::Disabled) => Safety::NoBackup,
                (VerificationState::Unverified, _) | (_, RecoveryState::Incomplete) => {
                    Safety::Unconfirmed {
                        recovery_key: recovery != RecoveryState::Disabled,
                        other_device: encryption
                            .has_devices_to_verify_against()
                            .await
                            .unwrap_or_default(),
                    }
                }
            });
        }
    });
    safety
}

/// Asks for what is missing, over the list of rooms.
#[component]
pub fn SafetyBanner(client: Client) -> impl IntoView {
    let safety = safety(&client);
    let client = stored(client);
    ux! {
        if let Some((title, text)) = match safety.get() {
            Safety::Checking | Safety::Safe => None,
            Safety::Unconfirmed { .. } => Some(("Is this you?", "Confirm this device to read your encrypted messages.")),
            Safety::NoBackup => Some(("Keep your messages", "Without a recovery key they are gone when you lose this phone.")),
        } {
            View {
                padding_x: space::M, padding_bottom: space::S,
                Row {
                    padding: space::M, gap: space::M, align: Align::Center, corner_radius: RADIUS, background: OWN,
                    on_click: move || push("Security", move || ux! {
                        Security { client: client.get() }
                    }),
                    Icon { path: icons::LOCK }
                    View {
                        grow: 1, gap: 2,
                        Text { font_size: size::BODY, weight: Weight::Semibold, text: title }
                        Text { font_size: size::SMALL, text: text }
                    }
                }
            }
        }
    }
}

#[component]
pub fn Security(client: Client) -> impl IntoView {
    let safety = safety(&client);
    let busy = signal(false);
    let client = stored(client);

    let with_device = move || {
        run(busy, "No answer", async move {
            let client = client.get();
            let me = client.user_id().ok_or("Sign in first.")?;
            let identity = client.encryption().request_user_identity(me).await?;
            let request = identity
                .ok_or("Your account has no keys yet.")?
                .request_verification()
                .await?;
            sheet(move || ux! { Stack { title: "Compare", Verify { request: request.clone() } } });
            Ok(())
        })
    };
    let with_key = move || {
        push(
            "Recovery key",
            move || ux! { EnterKey { client: client.get() } },
        )
    };
    let start_over = move || {
        confirm(
            "Start again with new keys?",
            "Encrypted messages from before stay closed on this account, and others will be told that you have new keys. Do this only if you have no other device and no recovery key.",
            move || push("New keys", move || ux! { NewKeys { client: client.get() } }),
        )
    };
    let back_up = move || {
        run(busy, "No recovery key was made", async move {
            let recovery = client.get().encryption().recovery();
            let key = match recovery.state() {
                RecoveryState::Enabled => recovery.reset_key().await?,
                _ => recovery.enable().await?,
            };
            push(
                "Recovery key",
                move || ux! { ShowKey { recovery_key: key.clone() } },
            );
            Ok(())
        })
    };

    ux! {
        Form {
            match safety.get() {
                Safety::Checking => { Spinner { label: "Looking at your keys" } }
                Safety::Unconfirmed {
                    recovery_key,
                    other_device,
                } => {
                    Note {
                        text: "Your account is encrypted. Confirm that this device is yours, and it can read your messages and others can trust it.",
                    }
                    if other_device {
                        MainButton { text: "Use another device", busy: busy, on_click: with_device }
                    }
                    if recovery_key {
                        MainButton {
                            text: "Enter the recovery key",
                            busy: busy,
                            on_click: with_key,
                        }
                    }
                    Button { on_click: start_over, "I have neither" }
                }
                Safety::NoBackup => {
                    Note {
                        text: "Your keys are only on your devices. With a recovery key you can read your messages again on a new phone, even when you have lost this one.",
                    }
                    MainButton { text: "Make a recovery key", busy: busy, on_click: back_up }
                }
                Safety::Safe => {
                    Note {
                        text: "This device is confirmed, and your keys are backed up. Only your recovery key opens the backup.",
                    }
                    Button {
                        disabled: move || busy.get(),
                        on_click: back_up,
                        "Make a new recovery key"
                    }
                }
            }
        }
    }
}

/// Runs something while the button waits, and says what went wrong.
fn run(
    busy: Signal<bool>,
    problem: &'static str,
    work: impl Future<Output = Result<(), Error>> + 'static,
) {
    spawn(async move {
        busy.set(true);
        let done = work.await;
        busy.set(false);
        if let Err(error) = done {
            alert(problem, &explain(&error));
        }
    });
}

#[component]
fn ShowKey(recovery_key: String) -> impl IntoView {
    let (copied, key) = (signal(false), stored(recovery_key.clone()));
    let idle = signal(false);
    ux! {
        Form {
            Note {
                text: "This is shown only once. Keep it in a password manager, or write it down. Whoever has it can read your messages.",
            }
            View {
                padding: space::M,
                corner_radius: RADIUS,
                background: Color::Surface,
                Text {
                    font_size: size::BODY,
                    font: "monospace",
                    selectable: true,
                    "{recovery_key}"
                }
            }
            MainButton {
                text: "Copy",
                busy: idle,
                on_click: move || {
                    copy_to_clipboard(&key.get());
                    copied.set(true);
                },
            }
            if copied.get() { Note { text: "Copied. Paste it where you keep your passwords." } }
            Button { on_click: pop, "I have saved it" }
        }
    }
}

#[component]
fn EnterKey(client: Client) -> impl IntoView {
    let key = signal(String::new());
    let busy = signal(false);
    let client = stored(client);
    let recover = move || {
        run(busy, "This key does not fit", async move {
            client
                .get()
                .encryption()
                .recovery()
                .recover_and_fix_backup(key.get().trim())
                .await?;
            pop();
            Ok(())
        })
    };
    ux! {
        Form {
            Note {
                text: "Enter the key that you saved when you backed up your messages, or the passphrase if you have chosen one.",
            }
            Field { label: "Recovery key", value: key, kind: FieldKind::Code }
            MainButton { text: "Continue", busy: busy, on_click: recover }
        }
    }
}

#[component]
fn NewKeys(client: Client) -> impl IntoView {
    let password = signal(String::new());
    let busy = signal(false);
    // With OAuth the server asks in the browser instead.
    let by_password = client.matrix_auth().logged_in();
    let client = stored(client);
    let reset = move || {
        run(busy, "You still have the old keys", async move {
            let client = client.get();
            let me = client.user_id().ok_or("Sign in first.")?;
            if let Some(handle) = client.encryption().recovery().reset_identity().await? {
                let auth = match handle.auth_type() {
                    CrossSigningResetAuthType::OAuth(info) => {
                        uiaa::in_browser(&info.approval_url).await?;
                        info.as_auth_data()
                    }
                    CrossSigningResetAuthType::Uiaa(info) => {
                        let answers = Answers::Password {
                            user: me,
                            password: &password.get(),
                        };
                        uiaa::answer(info.auth_info(), &client.homeserver(), &answers).await?
                    }
                };
                handle.reset(auth).await?;
            }
            pop();
            Ok(())
        })
    };
    ux! {
        Form {
            Note { text: "Your server wants to know that it is you." }
            if by_password {
                Field { label: "Password", value: password, kind: FieldKind::Password }
            }
            MainButton { text: "Make new keys", busy: busy, on_click: reset }
        }
    }
}
