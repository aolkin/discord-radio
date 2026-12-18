use super::{Action, IncomingMessage, MessageHandler, OutgoingMessage, Response};
use rand::seq::IndexedRandom;
use serde::{Deserialize, Serialize};
use serenity::model::channel::ReactionType;
use std::collections::BTreeSet;
use std::time::Duration;

const WORDS: &[&str] = &[
    "antenna",
    "broadcast",
    "cassette",
    "channel",
    "frequency",
    "headphones",
    "jukebox",
    "melody",
    "microphone",
    "orchestra",
    "playlist",
    "receiver",
    "rhythm",
    "speaker",
    "static",
    "transmitter",
    "turntable",
    "vinyl",
    "volume",
    "wavelength",
];

const MAX_MISSES: usize = 6;
const REACTION_DURATION: Duration = Duration::from_secs(5);

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Hangman {
    game: Option<Game>,
}

#[derive(Debug, Serialize, Deserialize)]
struct Game {
    word: String,
    guessed: BTreeSet<char>,
    misses: Vec<String>,
}

enum Guess {
    Letter(char),
    Word(String),
}

impl Game {
    fn new() -> Self {
        let word = WORDS.choose(&mut rand::rng()).copied().unwrap_or("radio");
        Self {
            word: word.to_string(),
            guessed: BTreeSet::new(),
            misses: Vec::new(),
        }
    }

    fn masked(&self) -> String {
        self.word
            .chars()
            .map(|c| {
                if self.guessed.contains(&c) {
                    c.to_string()
                } else {
                    "_".to_string()
                }
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    fn solved(&self) -> bool {
        self.word.chars().all(|c| self.guessed.contains(&c))
    }

    fn tries_left(&self) -> usize {
        MAX_MISSES.saturating_sub(self.misses.len())
    }

    fn board(&self) -> String {
        let misses = if self.misses.is_empty() {
            "none".to_string()
        } else {
            self.misses.join(", ")
        };
        format!(
            "`{}`\nMisses: {misses}\nTries left: {}",
            self.masked(),
            self.tries_left()
        )
    }
}

fn parse_guess(content: &str) -> Option<Guess> {
    let mut words = content
        .split_whitespace()
        .filter(|word| !(word.starts_with("<@") && word.ends_with('>')));
    let word = words.next()?;
    if words.next().is_some() || !word.chars().all(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    let word = word.to_ascii_lowercase();
    let mut chars = word.chars();
    match (chars.next(), chars.next()) {
        (Some(letter), None) => Some(Guess::Letter(letter)),
        _ => Some(Guess::Word(word)),
    }
}

fn reply(title: &str, description: String) -> Response {
    Response {
        action: Action::Message(OutgoingMessage {
            title: Some(title.to_string()),
            description: Some(description),
            reply: true,
            ..OutgoingMessage::default()
        }),
        delay: None,
    }
}

fn reaction(correct: bool) -> Vec<Response> {
    let emoji = ReactionType::Unicode(if correct { "✅" } else { "❌" }.to_string());
    vec![
        Response {
            action: Action::AddReaction(emoji.clone()),
            delay: None,
        },
        Response {
            action: Action::RemoveReaction(emoji),
            delay: Some(REACTION_DURATION),
        },
    ]
}

#[typetag::serde]
impl MessageHandler for Hangman {
    fn handle(&mut self, message: &IncomingMessage) -> Vec<Response> {
        let Some(game) = &mut self.game else {
            let game = Game::new();
            let response = reply("New hangman game", game.board());
            self.game = Some(game);
            return vec![response];
        };

        let correct = match parse_guess(&message.raw_content) {
            None => {
                return vec![reply(
                    "Hangman",
                    "Guess a single letter or the whole word.".to_string(),
                )];
            }
            Some(Guess::Letter(letter)) => {
                if !game.guessed.insert(letter) {
                    return vec![reply(
                        "Hangman",
                        format!("You already guessed `{letter}`.\n{}", game.board()),
                    )];
                }
                let correct = game.word.contains(letter);
                if !correct {
                    game.misses.push(letter.to_string());
                }
                correct
            }
            Some(Guess::Word(word)) => {
                let correct = word == game.word;
                if correct {
                    game.guessed.extend(word.chars());
                } else {
                    game.misses.push(word);
                }
                correct
            }
        };

        let result = if game.solved() {
            let word = game.word.clone();
            self.game = None;
            reply("You won!", format!("The word was `{word}`."))
        } else if game.tries_left() == 0 {
            let word = game.word.clone();
            self.game = None;
            reply("Out of tries", format!("The word was `{word}`."))
        } else {
            reply("Hangman", game.board())
        };

        let mut responses = reaction(correct);
        responses.push(result);
        responses
    }
}
