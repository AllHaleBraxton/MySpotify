//! The short message at the top of the page.

use leptos::prelude::*;

use super::State;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Info,
    Success,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    pub level: Level,
    pub text: String,
}

impl State {
    pub fn info(self, text: impl Into<String>) {
        self.tell(Level::Info, text);
    }

    pub fn success(self, text: impl Into<String>) {
        self.tell(Level::Success, text);
    }

    pub fn error(self, text: impl Into<String>) {
        self.tell(Level::Error, text);
    }

    pub fn tell(self, level: Level, text: impl Into<String>) {
        let text = text.into();
        self.message.set(Some(Message { level, text }));
    }
}
