//! The look of Snug: the only place for colours, spaces, corners and text styles.
//! What they are for is in brand/README.md.

use uxide::prelude::*;

/// The steps between things, in points.
pub mod space {
    pub const XS: f64 = 4.0;
    pub const S: f64 = 8.0;
    pub const M: f64 = 16.0;
    pub const L: f64 = 24.0;
    pub const XL: f64 = 40.0;
}

pub const RADIUS: f64 = 14.0;
/// The widest that forms and texts get on tablets.
pub const COLUMN: f64 = 480.0;

/// Text sizes. They grow with the setting of the phone.
pub mod size {
    pub const TITLE: f64 = 28.0;
    pub const HEADING: f64 = 20.0;
    pub const BODY: f64 = 16.0;
    pub const SMALL: f64 = 13.0;
}

pub const LIME: Color = Color::Custom("lime");
pub const INK: Color = Color::Custom("ink");
/// The bubbles of others, and the ground of fields and pictures.
pub const SOFT: Color = Color::Custom("soft");
/// The bubbles of the user.
pub const OWN: Color = Color::Custom("own");

pub fn set_colors() {
    set_theme(
        Theme::new()
            .color(Color::Background, 0xF7F7F4, 0x101013)
            .color(Color::Surface, 0xFFFFFF, 0x1C1C21)
            .color(Color::Text, 0x16161A, 0xF5F5F2)
            .color(Color::SecondaryText, 0x5F5F68, 0xABABB5)
            .color(Color::Accent, 0x16161A, 0xD3FF4A)
            .color(Color::OnAccent, 0xD3FF4A, 0x16161A)
            .color(Color::Danger, 0xB3261E, 0xFF8A80)
            .custom("own", 0xD3FF4A, 0x343F14)
            .custom("soft", 0xECECE8, 0x2A2A31)
            .custom("lime", 0xD3FF4A, 0xD3FF4A)
            .custom("ink", 0x16161A, 0x16161A),
    );
}

/// A value of the SDK for `match` and `if let` in `ux!`. They compare what they get to see whether
/// it has changed, which these types cannot say; every new one counts as a change.
#[derive(Clone)]
pub struct Fixed<T>(pub T);

impl<T> PartialEq for Fixed<T> {
    fn eq(&self, _: &Self) -> bool {
        false
    }
}

/// The mark of brand/icon.svg, in a square of 72 points.
#[component]
pub fn Mark() -> impl IntoView {
    ux! {
        View {
            width: 72,
            height: 72,
            corner_radius: 20,
            background: LIME,
            Canvas {
                width: 72,
                height: 72,
                label: "Snug",
                shapes: |_| {
                    vec![
                        Shape::path("M22.2 31.9V39A13.8 13.8 0 0 0 49.8 39V19.3", INK)
                            .hollow()
                            .stroke(5.3, INK),
                        Shape::dot(36, 38.3, 7.9, INK),
                    ]
                },
            }
        }
    }
}

/// A page of a form: one column that scrolls when the keyboard is there.
#[component]
pub fn Form(children: Children) -> impl IntoView {
    ux! {
        ScrollView {
            grow: 1,
            background: Color::Background,
            align: Align::Center,
            View {
                padding: space::L,
                gap: space::M,
                width: || window_size().width.min(COLUMN),
                { children }
            }
        }
    }
}

/// Entries that belong together, on one ground.
#[component]
pub fn Card(children: Children) -> impl IntoView {
    ux! {
        View {
            background: Color::Surface,
            corner_radius: RADIUS,
            padding_y: space::XS,
            { children }
        }
    }
}

/// Something to open or to do, in a card.
#[component]
pub fn Entry(text: String, detail: String, opens: bool, on_click: Handler) -> impl IntoView {
    let detail = Some(detail).filter(|detail| !detail.is_empty());
    ux! {
        Row {
            padding_x: space::M,
            padding_y: 12,
            align: Align::Center,
            on_click: move || on_click.run(),
            View {
                grow: 1,
                Text { font_size: size::BODY, "{text}" }
                if let Some(detail) = detail.clone() {
                    Text { font_size: size::SMALL, color: Color::SecondaryText, "{detail}" }
                }
            }
            if opens {
                Icon { path: icons::CHEVRON_RIGHT, size: 18, color: Color::SecondaryText }
            }
        }
    }
}

#[component]
pub fn Note(text: String) -> impl IntoView {
    ux! { Text { font_size: size::BODY, color: Color::SecondaryText, "{text}" } }
}

/// The one thing to do on a screen.
#[component]
pub fn MainButton(text: String, busy: Signal<bool>, on_click: Handler) -> impl IntoView {
    ux! {
        View {
            background: Color::Accent,
            corner_radius: RADIUS,
            padding: space::M,
            align: Align::Center,
            disabled: move || busy.get(),
            on_click: move || on_click.run(),
            if busy.get() {
                Spinner { label: "Please wait" }
            } else {
                Text {
                    font_size: size::BODY,
                    weight: Weight::Semibold,
                    color: Color::OnAccent,
                    "{text}"
                }
            }
        }
    }
}

/// A text field on a card.
#[component]
pub fn Field(label: String, value: Signal<String>, kind: FieldKind) -> impl IntoView {
    let (keyboard, content, secure) = match kind {
        FieldKind::Address => (Keyboard::Url, None, false),
        FieldKind::Name => (Keyboard::Text, Some(ContentType::Name), false),
        FieldKind::Password => (Keyboard::Text, Some(ContentType::Password), true),
        FieldKind::NewPassword => (Keyboard::Text, Some(ContentType::NewPassword), true),
        FieldKind::Code => (Keyboard::Text, None, false),
        FieldKind::Text => (Keyboard::Text, None, false),
    };
    let field = TextInput::new()
        .value(value)
        .placeholder(label.clone())
        .label(label)
        .keyboard(keyboard)
        .secure(secure)
        .plain(!matches!(kind, FieldKind::Text))
        .bare(true)
        .font_size(size::BODY)
        .grow(1);
    let field = match content {
        Some(content) => field.content(content),
        None => field,
    };
    ux! {
        Row { background: Color::Surface, corner_radius: RADIUS, padding: space::M, { field } }
    }
}

#[component]
pub fn SearchField(label: String, value: Signal<String>) -> impl IntoView {
    ux! {
        Row {
            background: SOFT,
            corner_radius: RADIUS,
            padding_x: space::M,
            padding_y: space::S,
            gap: space::S,
            align: Align::Center,
            Icon { path: icons::SEARCH, size: 18, color: Color::SecondaryText }
            TextInput {
                grow: 1,
                value: value,
                placeholder: label.clone(),
                label: label,
                bare: true,
                plain: true,
                font_size: size::BODY,
                return_key: ReturnKey::Search,
            }
        }
    }
}

#[derive(Clone, Copy)]
pub enum FieldKind {
    Address,
    Name,
    Password,
    NewPassword,
    Code,
    /// Ordinary words, with the capitals and corrections of the phone.
    Text,
}

/// The whole screen while there is nothing to show yet.
#[component]
pub fn Waiting() -> impl IntoView {
    ux! {
        View {
            grow: 1,
            align: Align::Center,
            justify: Justify::Center,
            background: Color::Background,
            Spinner { label: "Loading" }
        }
    }
}

/// The whole screen when there is nothing, or something went wrong.
#[component]
pub fn Notice(icon: &'static str, title: String, text: String) -> impl IntoView {
    ux! {
        View {
            grow: 1,
            padding: space::XL,
            gap: space::S,
            align: Align::Center,
            justify: Justify::Center,
            background: Color::Background,
            Icon { path: icon, size: 40, stroke: 1.5, color: Color::SecondaryText }
            Text {
                font_size: size::HEADING,
                weight: Weight::Semibold,
                align: Align::Center,
                "{title}"
            }
            Text {
                font_size: size::BODY,
                color: Color::SecondaryText,
                align: Align::Center,
                "{text}"
            }
        }
    }
}
