//! Formatted text: what others have sent as HTML, and what the user writes as Markdown.

use matrix_sdk::ruma::{
    OwnedUserId,
    events::{
        Mentions,
        room::message::{
            EmoteMessageEventContent, MessageType, RoomMessageEventContentWithoutRelation,
            TextMessageEventContent,
        },
    },
    html::{Html, NodeData, NodeRef},
    matrix_uri::MatrixId,
};
use uxide::prelude::*;

use crate::{
    room::{self, Chat, Focus},
    ui::{size, space},
};

#[derive(Clone, Copy, Default, PartialEq)]
enum Style {
    #[default]
    Plain,
    Heading,
    Quote,
    Code,
}

/// How a part of a line looks, and where it leads.
#[derive(Clone, Default, PartialEq)]
struct Look {
    bold: bool,
    italic: bool,
    strike: bool,
    underline: bool,
    code: bool,
    link: Option<String>,
}

#[derive(Clone, Default, PartialEq)]
struct Block {
    style: Style,
    parts: Vec<(String, Look)>,
}

#[derive(Default)]
struct Writer {
    blocks: Vec<Block>,
    style: Style,
}

impl Writer {
    fn begin(&mut self, style: Style) {
        self.style = style;
        self.blocks.push(Block {
            style,
            parts: Vec::new(),
        });
    }

    fn write(&mut self, text: &str, look: &Look) {
        if self.blocks.is_empty() {
            self.begin(self.style);
        }
        if let Some(block) = self.blocks.last_mut() {
            block.parts.push((text.to_owned(), look.clone()));
        }
    }

    /// Text in which addresses become links by themselves.
    fn write_linked(&mut self, text: &str, look: &Look) {
        for word in text.split_inclusive(char::is_whitespace) {
            let address = word
                .trim_end()
                .trim_end_matches(['.', ',', ')', '!', '?', ':', ';']);
            if address.starts_with("https://") || address.starts_with("http://") {
                let link = Look {
                    link: Some(address.to_owned()),
                    ..look.clone()
                };
                self.write(address, &link);
                self.write(&word[address.len()..], look);
            } else {
                self.write(word, look);
            }
        }
    }

    fn read(&mut self, nodes: impl Iterator<Item = NodeRef>, look: &Look) {
        for node in nodes {
            match node.data() {
                NodeData::Text(text) if self.style == Style::Code => {
                    self.write(&text.borrow(), look);
                }
                NodeData::Text(text) => {
                    // The line breaks of HTML are only spaces.
                    let text = text.borrow().replace('\n', " ");
                    if look.link.is_some() || look.code {
                        self.write(&text, look);
                    } else if !text.trim().is_empty() || !self.blocks.is_empty() {
                        self.write_linked(&text, look);
                    }
                }
                NodeData::Element(element) => {
                    let attribute = |wanted: &str| {
                        let attributes = element.attrs.borrow();
                        let mut all = attributes.iter();
                        let found = all.find(|attribute| &*attribute.name.local == wanted);
                        found.map(|attribute| attribute.value.to_string())
                    };
                    self.element(&element.name.local, &node, look, attribute);
                }
                NodeData::Document | NodeData::Other => self.read(node.children(), look),
            }
        }
    }

    fn element(
        &mut self,
        name: &str,
        node: &NodeRef,
        look: &Look,
        attribute: impl Fn(&str) -> Option<String>,
    ) {
        let mut look = look.clone();
        let before = self.style;
        match name {
            "b" | "strong" => look.bold = true,
            "i" | "em" => look.italic = true,
            "s" | "del" | "strike" => look.strike = true,
            "u" => look.underline = true,
            "code" => look.code = true,
            "a" => look.link = attribute("href"),
            "br" => return self.write("\n", &look),
            "img" => return self.write(&attribute("alt").unwrap_or_default(), &look),
            // What a reply repeats of the other message is shown as a quote of its own.
            "mx-reply" => return,
            "p" | "div" | "tr" => self.begin(before),
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => self.begin(Style::Heading),
            "blockquote" => self.begin(Style::Quote),
            "pre" => self.begin(Style::Code),
            "td" | "th" => self.write(" ", &look),
            "ul" | "ol" => {
                let first = attribute("start").and_then(|start| start.parse().ok());
                let is_item = |node: &NodeRef| {
                    node.as_element()
                        .is_some_and(|element| &*element.name.local == "li")
                };
                let items = node.children().filter(is_item);
                for (number, item) in (first.unwrap_or(1_i64)..).zip(items) {
                    self.begin(before);
                    let sign = if name == "ol" {
                        format!("{number}. ")
                    } else {
                        "•  ".into()
                    };
                    self.write(&sign, &look);
                    self.read(item.children(), &look);
                }
                return self.begin(before);
            }
            _ => {}
        }
        self.read(node.children(), &look);
        if self.style != before || matches!(name, "p" | "div" | "blockquote") {
            self.begin(before);
        }
    }

    fn finish(mut self) -> Vec<Block> {
        self.blocks
            .retain(|block| block.parts.iter().any(|(text, _)| !text.trim().is_empty()));
        self.blocks
    }
}

fn blocks(body: &str, html: Option<&str>) -> Vec<Block> {
    let mut writer = Writer::default();
    match html {
        Some(html) => {
            let html = Html::parse(html);
            html.sanitize();
            writer.read(html.children(), &Look::default());
        }
        None => writer.write_linked(body, &Look::default()),
    }
    writer.finish()
}

/// The first page that a text leads to. Links to people and rooms are none.
pub fn first_page(body: &str, html: Option<&str>) -> Option<String> {
    let blocks = blocks(body, html);
    let mut looks = blocks.into_iter().flat_map(|block| block.parts);
    looks.find_map(|(_, look)| {
        look.link
            .filter(|link| link.starts_with("http") && !link.starts_with("https://matrix.to/"))
    })
}

fn span((text, look): (String, Look)) -> Span {
    let mut span = Span::new(text);
    if look.bold {
        span = span.bold();
    }
    if look.italic {
        span = span.italic();
    }
    if look.strike {
        span = span.strike();
    }
    if look.underline || look.link.is_some() {
        span = span.underline();
    }
    if look.code {
        span = span.font("monospace");
    }
    span
}

/// A text as its writer meant it. A tap follows its link, or asks which one.
#[component]
pub fn RichText(chat: Chat, body: String, html: Option<String>) -> impl IntoView {
    let blocks = blocks(&body, html.as_deref());
    let mut links: Vec<String> = Vec::new();
    for (_, look) in blocks.iter().flat_map(|block| &block.parts) {
        links.extend(look.link.clone().filter(|link| !links.contains(link)));
    }
    let shown = stored(blocks);
    let text = move || {
        ux! {
            View {
                gap: space::XS,
                for block in shown.get() {
                    match block.style {
                        Style::Plain => {
                            Text {
                                font_size: size::BODY,
                                spans: block
                                    .parts
                                    .clone()
                                    .into_iter()
                                    .map(span)
                                    .collect::<Vec<_>>(),
                            }
                        }
                        Style::Heading => {
                            Text {
                                font_size: size::HEADING,
                                weight: Weight::Semibold,
                                spans: block
                                    .parts
                                    .clone()
                                    .into_iter()
                                    .map(span)
                                    .collect::<Vec<_>>(),
                            }
                        }
                        Style::Quote => {
                            View {
                                border_start: 3,
                                border_color: Color::SecondaryText,
                                padding_start: space::S,
                                Text {
                                    font_size: size::BODY,
                                    spans: block
                                        .parts
                                        .clone()
                                        .into_iter()
                                        .map(span)
                                        .collect::<Vec<_>>(),
                                }
                            }
                        }
                        Style::Code => {
                            Text {
                                font_size: size::SMALL,
                                font: "monospace",
                                spans: block
                                    .parts
                                    .clone()
                                    .into_iter()
                                    .map(span)
                                    .collect::<Vec<_>>(),
                            }
                        }
                    }
                }
            }
        }
    };
    let (chat, links) = (stored(chat), stored(links));
    ux! {
        if links.with(Vec::is_empty) {
            { text() }
        } else if links.with(|links| links.len() == 1) {
            View { on_click: move || follow(&chat.get(), &links.get()[0]), { text() } }
        } else {
            View {
                menu: move || {
                    let links = links.get().into_iter();
                    links
                        .map(|link| {
                            let name = link.clone();
                            MenuItem::new(name, move || follow(&chat.get(), &link))
                        })
                        .collect::<Vec<_>>()
                },
                { text() }
            }
        }
    }
}

/// Goes where a link leads: inside the app if it is one of Matrix.
fn follow(chat: &Chat, link: &str) {
    let Ok(uri) = matrix_sdk::ruma::MatrixToUri::parse(link) else {
        return open_url(link);
    };
    let client = &chat.account.client;
    match uri.id() {
        MatrixId::Event(room, event) => {
            let room = room
                .as_str()
                .try_into()
                .ok()
                .and_then(|id| client.get_room(id));
            match room {
                Some(room) => room::show(&chat.account, &room, Focus::Event(event.clone())),
                None => open_url(link),
            }
        }
        MatrixId::Room(id) if client.get_room(id).is_some() => {
            if let Some(room) = client.get_room(id) {
                room::open(&chat.account, &room);
            }
        }
        MatrixId::User(user) => copy_to_clipboard(user.as_str()),
        _ => open_url(link),
    }
}

/// A message from Markdown, with the people it names. `/me` says what the user does.
pub fn compose(
    text: &str,
    named: &[(String, OwnedUserId)],
) -> RoomMessageEventContentWithoutRelation {
    let mut markdown = text.to_owned();
    let mut mentions = Mentions::new();
    for (name, user) in named {
        let sign = format!("@{name}");
        if markdown.contains(&sign) {
            let link = format!("[{sign}]({})", user.matrix_to_uri());
            markdown = markdown.replace(&sign, &link);
            mentions.user_ids.insert(user.clone());
        }
    }
    mentions.room = text.split_whitespace().any(|word| word == "@room");
    // Others without formatting read what was typed, not the addresses of people.
    let kind = match (markdown.strip_prefix("/me "), text.strip_prefix("/me ")) {
        (Some(markdown), Some(plain)) => {
            let mut content = EmoteMessageEventContent::markdown(markdown);
            content.body = plain.to_owned();
            MessageType::Emote(content)
        }
        _ => {
            let mut content = TextMessageEventContent::markdown(markdown);
            content.body = text.to_owned();
            MessageType::Text(content)
        }
    };
    RoomMessageEventContentWithoutRelation::new(kind).add_mentions(mentions)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_formats_of_others() {
        let html = "<p>Hello <strong>you</strong></p><ul><li>tea</li><li>milk</li></ul>\
            <blockquote>quoted</blockquote><pre><code>a\n  b</code></pre>";
        let blocks = blocks("", Some(html));
        let texts: Vec<String> = blocks
            .iter()
            .map(|block| block.parts.iter().map(|(text, _)| text.as_str()).collect())
            .collect();
        assert_eq!(
            texts,
            ["Hello you", "•  tea", "•  milk", "quoted", "a\n  b"]
        );
        assert!(blocks[0].parts.last().unwrap().1.bold);
        assert!(blocks[3].style == Style::Quote && blocks[4].style == Style::Code);
    }

    #[test]
    fn finds_addresses_in_plain_text() {
        let blocks = blocks("See https://matrix.org/try, please", None);
        let links: Vec<_> = blocks[0]
            .parts
            .iter()
            .filter_map(|(_, look)| look.link.clone())
            .collect();
        assert_eq!(links, ["https://matrix.org/try"]);
        let person = "https://matrix.to/#/@ada:example.org";
        let text = format!("{person} and https://matrix.org/try");
        assert_eq!(
            first_page(&text, None).as_deref(),
            Some("https://matrix.org/try")
        );
    }

    #[test]
    fn names_people() {
        let ada: OwnedUserId = "@ada:example.org".try_into().unwrap();
        let content = compose("Tea, **@Ada**?", &[("Ada".into(), ada.clone())]);
        let MessageType::Text(text) = &content.msgtype else {
            panic!()
        };
        assert_eq!(text.body, "Tea, **@Ada**?");
        let html = &text.formatted.as_ref().unwrap().body;
        assert!(
            html.contains("<strong>") && html.contains("matrix.to/#/"),
            "{html}"
        );
        assert!(content.mentions.unwrap().user_ids.contains(&ada));
    }
}
