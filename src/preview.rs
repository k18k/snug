//! What the page is about that a message links to. The server of the user looks at it and not the phone,
//! so the page learns nothing of who reads the message. The server does learn of the link: that is why
//! encrypted rooms have no previews.

use std::{cell::RefCell, collections::HashMap};

use matrix_sdk::{Client, ruma::api::client::authenticated_media::get_media_preview};
use uxide::prelude::*;

use crate::ui::{size, space};

#[derive(Clone, PartialEq)]
struct About {
    title: String,
    text: Option<String>,
}

thread_local! {
    /// A message is built anew with every change; its page is not asked for again.
    static KNOWN: RefCell<HashMap<String, Option<About>>> = RefCell::default();
}

async fn look(client: &Client, link: &str) -> Option<About> {
    let answer = client
        .send(get_media_preview::v1::Request::new(link.to_owned()))
        .await;
    let page: serde_json::Value = serde_json::from_str(answer.ok()?.data?.get()).ok()?;
    let read = |name: &str| page[name].as_str().unwrap_or_default().trim().to_owned();
    let about = About {
        title: read("og:title"),
        text: Some(read("og:description")).filter(|text| !text.is_empty()),
    };
    (!about.title.is_empty()).then_some(about)
}

/// Nothing, until the server has found something.
#[component]
pub fn Preview(client: Client, link: String) -> impl IntoView {
    let known = KNOWN.with_borrow(|known| known.get(&link).cloned());
    let about = signal(known.clone().flatten());
    if known.is_none() {
        let link = link.clone();
        spawn(async move {
            let found = look(&client, &link).await;
            KNOWN.with_borrow_mut(|known| known.insert(link, found.clone()));
            about.set(found);
        });
    }
    ux! {
        if let Some(page) = about.get() {
            View {
                border_start: 3,
                border_color: Color::SecondaryText,
                padding_start: space::S,
                on_click: {
                    let link = link.clone();
                    move || open_url(&link)
                },
                Text {
                    font_size: size::SMALL,
                    weight: Weight::Semibold,
                    max_lines: 2,
                    text: page.title.clone(),
                }
                if let Some(text) = page.text.clone() {
                    Text {
                        font_size: size::SMALL,
                        color: Color::SecondaryText,
                        max_lines: 3,
                        "{text}"
                    }
                }
            }
        }
    }
}
