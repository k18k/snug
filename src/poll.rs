//! Polls: asking, voting and ending.

use matrix_sdk::ruma::{
    OwnedEventId, OwnedUserId,
    events::{
        AnyMessageLikeEventContent,
        poll::{
            start::PollKind,
            unstable_end::UnstablePollEndEventContent,
            unstable_response::UnstablePollResponseEventContent,
            unstable_start::{
                NewUnstablePollStartEventContent, UnstablePollAnswer, UnstablePollAnswers,
                UnstablePollStartContentBlock,
            },
        },
    },
};
use matrix_sdk_ui::timeline::PollState;
use uxide::prelude::*;

use crate::{
    action::run,
    room::Chat,
    ui::{Field, FieldKind, Fixed, Form, MainButton, Note, RADIUS, size, space},
};

/// What a row of a poll shows.
#[derive(Clone, PartialEq)]
struct Answer {
    id: String,
    text: String,
    votes: usize,
    own: bool,
}

#[component]
pub fn Poll(
    chat: Chat,
    state: Fixed<PollState>,
    id: Option<OwnedEventId>,
    own: bool,
) -> impl IntoView {
    let poll = state.0.results();
    let me: OwnedUserId = chat.timeline.room().own_user_id().to_owned();
    let answers: Vec<Answer> = poll
        .answers
        .iter()
        .map(|answer| {
            let votes = poll.votes.get(&answer.id);
            Answer {
                id: answer.id.clone(),
                text: answer.text.clone(),
                votes: votes.map_or(0, Vec::len),
                own: votes.is_some_and(|votes| votes.contains(&me)),
            }
        })
        .collect();
    let ended = poll.end_time.is_some();
    let open = ended || poll.kind == PollKind::Disclosed;
    let several = poll.max_selections > 1;
    let all: usize = answers.iter().map(|answer| answer.votes).sum();
    let note = match (ended, open) {
        (true, _) => format!("Ended · {all} votes"),
        (false, true) => format!("{all} votes"),
        (false, false) => "The votes are shown at the end".into(),
    };
    let busy = chat.busy;
    let here = stored((chat, id, answers.clone()));
    let vote = move |answer: Answer| {
        let (chat, id, answers) = here.get();
        // Before the server has the poll nobody can answer it.
        let Some(id) = id.filter(|_| !ended) else {
            return;
        };
        let mut chosen: Vec<String> = Vec::new();
        if several {
            let others = answers
                .iter()
                .filter(|other| other.own && other.id != answer.id);
            chosen.extend(others.map(|other| other.id.clone()));
        }
        if !answer.own {
            chosen.push(answer.id);
        }
        run(busy, "The vote was not sent", async move {
            let content = UnstablePollResponseEventContent::new(chosen, id);
            chat.timeline.send(content.into()).await?;
            Ok(())
        });
    };
    let end = move || {
        let (chat, Some(id), _) = here.get() else {
            return;
        };
        confirm("End the poll?", "Nobody can vote any more.", move || {
            let (chat, id) = (chat.clone(), id.clone());
            run(busy, "The poll did not end", async move {
                let content = UnstablePollEndEventContent::new("The poll has ended", id);
                chat.timeline.send(content.into()).await?;
                Ok(())
            });
        });
    };
    ux! {
        View {
            gap: space::S,
            Text { font_size: size::BODY, weight: Weight::Semibold, text: poll.question.clone() }
            for answer in answers.clone() {
                Row {
                    gap: space::S,
                    padding: space::S,
                    corner_radius: RADIUS,
                    align: Align::Center,
                    background: Color::Surface,
                    on_click: {
                        let answer = answer.clone();
                        move || vote(answer.clone())
                    },
                    Text { grow: 1, font_size: size::BODY, text: answer.text.clone() }
                    if answer.own { Icon { path: icons::CHECK, size: 18 } }
                    if open {
                        Text {
                            font_size: size::SMALL,
                            color: Color::SecondaryText,
                            text: answer.votes.to_string(),
                        }
                    }
                }
            }
            Text { font_size: size::SMALL, color: Color::SecondaryText, "{note}" }
            if own && !ended { Button { on_click: end, "End the poll" } }
        }
    }
}

#[component]
pub fn NewPoll(chat: Chat) -> impl IntoView {
    const MOST: usize = 20;
    let question = signal(String::new());
    let answers = signal(vec![signal(String::new()), signal(String::new())]);
    let hidden = signal(false);
    let several = signal(false);
    let busy = signal(false);
    let chat = stored(chat);
    let ask = move || {
        let question = question.get().trim().to_owned();
        let answers: Vec<UnstablePollAnswer> = answers
            .get()
            .iter()
            .map(|answer| answer.get().trim().to_owned())
            .filter(|answer| !answer.is_empty())
            .enumerate()
            .map(|(number, answer)| UnstablePollAnswer::new(number.to_string(), answer))
            .collect();
        if question.is_empty() || answers.len() < 2 {
            return alert("Not yet", "A poll needs a question and two answers.");
        }
        run(busy, "The poll was not sent", async move {
            let count = answers.len();
            let text = format!(
                "{question}\n{}",
                answers
                    .iter()
                    .map(|answer| answer.text.as_str())
                    .collect::<Vec<_>>()
                    .join("\n"),
            );
            let mut poll = UnstablePollStartContentBlock::new(
                question,
                UnstablePollAnswers::try_from(answers)?,
            );
            if !hidden.get() {
                poll.kind = PollKind::Disclosed;
            }
            if several.get() {
                poll.max_selections = u32::try_from(count)?.into();
            }
            let content = NewUnstablePollStartEventContent::plain_text(text, poll);
            chat.get()
                .timeline
                .send(AnyMessageLikeEventContent::UnstablePollStart(
                    content.into(),
                ))
                .await?;
            pop();
            Ok(())
        });
    };
    ux! {
        Form {
            Field { label: "Question", value: question, kind: FieldKind::Text }
            for (number, answer) in answers.get().into_iter().enumerate() {
                Field {
                    label: format!("Answer {}", number + 1),
                    value: answer,
                    kind: FieldKind::Text,
                }
            }
            if answers.with(|answers| answers.len() < MOST) {
                Button {
                    on_click: move || answers.update(|answers| answers.push(signal(String::new()))),
                    "Another answer"
                }
            }
            Choice { text: "Several answers", value: several }
            Choice { text: "Show the votes only at the end", value: hidden }
            Note { text: "Everybody in the room can vote." }
            MainButton { text: "Ask", busy: busy, on_click: ask }
        }
    }
}

#[component]
fn Choice(text: &'static str, value: Signal<bool>) -> impl IntoView {
    ux! {
        Row {
            align: Align::Center,
            gap: space::M,
            Text { grow: 1, font_size: size::BODY, "{text}" }
            Switch { value: value, label: text }
        }
    }
}
