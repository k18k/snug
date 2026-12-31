//! Two devices compare emojis, so that both know who is on the other side.

use futures_util::{Stream, StreamExt, stream};
use matrix_sdk::{
    Client,
    encryption::verification::{
        SasState, SasVerification, Verification, VerificationRequest, VerificationRequestState,
    },
    ruma::events::{
        key::verification::request::ToDeviceKeyVerificationRequestEvent,
        room::message::{MessageType, OriginalSyncRoomMessageEvent},
    },
};
use tokio::sync::mpsc;
use uxide::prelude::*;

use crate::{
    error::{Error, explain},
    ui::{Form, MainButton, Note, size, space},
};

/// The requests that other devices send, between two devices of the user or in a chat.
pub fn requests(client: &Client) -> impl Stream<Item = VerificationRequest> + use<> {
    let (sender, receiver) = mpsc::unbounded_channel();
    let in_chat = sender.clone();
    // The handlers live as long as the stream.
    let to_device = client.add_event_handler(
        move |event: ToDeviceKeyVerificationRequestEvent, client: Client| {
            let sender = sender.clone();
            async move {
                let id = event.content.transaction_id;
                if let Some(request) = client
                    .encryption()
                    .get_verification_request(&event.sender, id)
                    .await
                {
                    let _ = sender.send(request);
                }
            }
        },
    );
    let message =
        client.add_event_handler(move |event: OriginalSyncRoomMessageEvent, client: Client| {
            let sender = in_chat.clone();
            async move {
                if matches!(event.content.msgtype, MessageType::VerificationRequest(_))
                    && let Some(request) = client
                        .encryption()
                        .get_verification_request(&event.sender, &event.event_id)
                        .await
                    && !request.we_started()
                {
                    let _ = sender.send(request);
                }
            }
        });
    let guards = (
        client.event_handler_drop_guard(to_device),
        client.event_handler_drop_guard(message),
    );
    stream::unfold((receiver, guards), |(mut receiver, guards)| async move {
        receiver
            .recv()
            .await
            .map(|request| (request, (receiver, guards)))
    })
}

#[derive(Clone, PartialEq)]
enum Step {
    /// Somebody asks, and the user has not answered yet.
    Asked,
    Waiting(&'static str),
    /// The emojis with their names, or numbers for devices without emojis.
    Compare(Vec<(String, String)>),
    Done,
    Stopped(String),
}

/// Shows a verification from the first question to the end. Open it in a sheet.
#[component]
pub fn Verify(request: VerificationRequest) -> impl IntoView {
    let asked = !request.we_started();
    let step = signal(if asked {
        Step::Asked
    } else {
        Step::Waiting("Accept on the other device")
    });
    let sas = signal(None::<SasVerification>);
    let who = if request.is_self_verification() {
        "your other device".to_owned()
    } else {
        request.other_user_id().to_string()
    };
    let request = stored(request);

    spawn(async move {
        if let Err(error) = follow(request.get(), step, sas).await {
            step.set(Step::Stopped(explain(&error)));
        }
    });
    // Who closes the sheet in the middle does not leave the other side waiting.
    uxide::on_cleanup(move || {
        let request = request.get();
        if !request.is_done() && !request.is_cancelled() {
            tokio::spawn(async move { request.cancel().await });
        }
    });
    let run =
        move |work: fn(
            SasVerification,
        )
            -> futures_util::future::BoxFuture<'static, matrix_sdk::Result<()>>| {
            spawn(async move {
                let Some(sas) = sas.get() else { return };
                step.set(Step::Waiting("Waiting for the other side"));
                if let Err(error) = work(sas).await {
                    step.set(Step::Stopped(explain(&error.into())));
                }
            })
        };
    let idle = signal(false);

    ux! {
        Form {
            match step.get() {
                Step::Asked => {
                    Note {
                        text: format!(
                            "Compare a few emojis with {who}. Do it only if you are together or talking to each other right now."
                        ),
                    }
                    MainButton {
                        text: "Start",
                        busy: idle,
                        on_click: move || {
                            step.set(Step::Waiting("Getting the emojis"));
                            spawn(async move {
                                if let Err(error) = request.get().accept().await {
                                    step.set(Step::Stopped(explain(&error.into())));
                                }
                            })
                        },
                    }
                    Button { on_click: dismiss, "Not now" }
                }
                Step::Waiting(what) => {
                    View {
                        padding: space::L,
                        gap: space::M,
                        align: Align::Center,
                        Spinner { label: what }
                        Note { text: what }
                    }
                }
                Step::Compare(signs) => {
                    Note { text: format!("Does {who} show the same, in the same order?") }
                    Row {
                        wrap: true,
                        gap: space::M,
                        justify: Justify::Center,
                        for (sign, name) in signs.clone() {
                            View {
                                width: 72,
                                gap: space::XS,
                                align: Align::Center,
                                Text { font_size: size::TITLE, "{sign}" }
                                Text {
                                    font_size: size::SMALL,
                                    color: Color::SecondaryText,
                                    align: Align::Center,
                                    "{name}"
                                }
                            }
                        }
                    }
                    MainButton {
                        text: "They are the same",
                        busy: idle,
                        on_click: move || run(|sas| Box::pin(async move { sas.confirm().await })),
                    }
                    Button {
                        on_click: move || run(|sas| Box::pin(async move { sas.mismatch().await })),
                        "They are different"
                    }
                }
                Step::Done => {
                    View {
                        padding: space::L,
                        gap: space::M,
                        align: Align::Center,
                        Icon { path: icons::CHECK, size: 40, color: Color::Accent }
                        Text { font_size: size::HEADING, weight: Weight::Semibold, "Confirmed" }
                    }
                    MainButton { text: "Done", busy: idle, on_click: dismiss }
                }
                Step::Stopped(reason) => {
                    Note { text: reason }
                    Button { on_click: dismiss, "Close" }
                }
            }
        }
    }
}

async fn follow(
    request: VerificationRequest,
    step: Signal<Step>,
    shared: Signal<Option<SasVerification>>,
) -> Result<(), Error> {
    let mut changes =
        std::pin::pin!(stream::once(async { request.state() }).chain(request.changes()));
    let sas = loop {
        match changes.next().await.ok_or("The other side is gone.")? {
            VerificationRequestState::Created { .. }
            | VerificationRequestState::Requested { .. } => {}
            VerificationRequestState::Ready { .. } => {
                step.set(Step::Waiting("Getting the emojis"));
                if request.we_started() {
                    request.start_sas().await?;
                }
            }
            VerificationRequestState::Transitioned { verification } => match verification {
                Verification::SasV1(sas) => break sas,
                _ => return Err("The other device wants something this app does not know.".into()),
            },
            VerificationRequestState::Done => {
                step.set(Step::Done);
                return Ok(());
            }
            VerificationRequestState::Cancelled(info) => return Err(info.reason().into()),
        }
    };
    shared.set(Some(sas.clone()));
    if !sas.we_started() {
        sas.accept().await?;
    }
    let mut changes = std::pin::pin!(stream::once(async { sas.state() }).chain(sas.changes()));
    while let Some(state) = changes.next().await {
        match state {
            SasState::Created { .. }
            | SasState::Started { .. }
            | SasState::Accepted { .. }
            | SasState::Confirmed => {}
            SasState::KeysExchanged {
                emojis: Some(signs),
                ..
            } => {
                let signs = signs
                    .emojis
                    .iter()
                    .map(|sign| (sign.symbol.to_owned(), sign.description.to_owned()));
                step.set(Step::Compare(signs.collect()));
            }
            SasState::KeysExchanged {
                emojis: None,
                decimals: (a, b, c),
            } => {
                step.set(Step::Compare(
                    [a, b, c]
                        .map(|number| (number.to_string(), String::new()))
                        .into(),
                ));
            }
            SasState::Done { .. } => {
                step.set(Step::Done);
                return Ok(());
            }
            SasState::Cancelled(info) => return Err(info.reason().into()),
        }
    }
    Ok(())
}
