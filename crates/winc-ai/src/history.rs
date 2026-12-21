//! Conversation history stored in the shared encrypted local store.

use std::time::{SystemTime, UNIX_EPOCH};

use winc_config::Json;
use winc_store::{Error, Store};

use crate::{Conversation, InteractionHistory, Message, Role};

const NAMESPACE: &str = "winc-ai.conversations";

/// Metadata shown in the conversation picker. All fields are encrypted at rest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Summary {
    /// Opaque local identifier.
    pub id: String,
    /// Title derived from the first message.
    pub title: String,
    /// Model used for the latest request.
    pub model: String,
    /// Unix timestamp in seconds.
    pub created: u64,
    /// Unix timestamp of the latest change.
    pub updated: u64,
    /// Number of messages in the conversation.
    pub messages: usize,
}

/// A conversation and its storage revision.
#[derive(Debug, Clone)]
pub struct Thread {
    /// Local metadata.
    pub summary: Summary,
    /// Messages in chronological order.
    pub conversation: Conversation,
    revision: Option<u64>,
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

impl Thread {
    /// Create a draft thread. It is stored only after the first message.
    ///
    /// # Errors
    /// Returns an error if a secure identifier cannot be generated.
    pub fn new(model: &str) -> Result<Self, Error> {
        let time = now();
        Ok(Self {
            summary: Summary {
                id: winc_store::random_id()?,
                title: String::new(),
                model: model.to_owned(),
                created: time,
                updated: time,
                messages: 0,
            },
            conversation: Conversation::default(),
            revision: None,
        })
    }

    /// Append a message and update the metadata.
    pub fn push(&mut self, message: Message) {
        if self.summary.title.is_empty() && message.role == Role::User {
            let title = message
                .text
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            self.summary.title = title.chars().take(64).collect();
        }
        self.conversation.push(message);
        self.summary.updated = now();
        self.summary.messages = self.conversation.messages().len();
    }

    /// Save a new thread or update its current revision.
    ///
    /// # Errors
    /// Returns an error if storage fails or another window changed the thread.
    pub fn save(&mut self, store: &Store) -> Result<(), Error> {
        let data = self.encode();
        let revision = store.put(
            NAMESPACE,
            &self.summary.id,
            self.revision,
            data.compact().as_bytes(),
        )?;
        self.revision = Some(revision);
        Ok(())
    }

    /// Load a thread by its opaque identifier.
    ///
    /// # Errors
    /// Returns an error if the record cannot be read or decoded.
    pub fn load(store: &Store, id: &str) -> Result<Option<Self>, Error> {
        store
            .get(NAMESPACE, id)?
            .map(|r| {
                let json = std::str::from_utf8(&r.value)
                    .ok()
                    .and_then(Json::parse)
                    .ok_or_else(|| Error("Invalid conversation data".into()))?;
                Self::decode(r.id, r.revision, &json)
            })
            .transpose()
    }

    /// List conversations, most recently updated first.
    ///
    /// # Errors
    /// Returns an error if any record cannot be read or decoded.
    pub fn list(store: &Store) -> Result<Vec<Summary>, Error> {
        let mut summaries = store
            .list(NAMESPACE)?
            .into_iter()
            .map(|r| {
                let json = std::str::from_utf8(&r.value)
                    .ok()
                    .and_then(Json::parse)
                    .ok_or_else(|| Error("Invalid conversation data".into()))?;
                Self::decode(r.id, r.revision, &json).map(|thread| thread.summary)
            })
            .collect::<Result<Vec<_>, _>>()?;
        summaries.sort_by(|a, b| {
            b.updated
                .cmp(&a.updated)
                .then_with(|| b.created.cmp(&a.created))
                .then_with(|| a.id.cmp(&b.id))
        });
        Ok(summaries)
    }

    fn encode(&self) -> Json {
        let messages = self
            .conversation
            .messages()
            .iter()
            .map(|message| {
                let mut fields = vec![
                    ("role", Json::String(message.role.name().into())),
                    ("text", Json::String(message.text.clone())),
                ];
                if let Some(history) = &message.interaction {
                    fields.push((
                        "interaction",
                        Json::object([
                            ("baseUrl", Json::String(history.base_url.clone())),
                            ("model", Json::String(history.model.clone())),
                            ("steps", Json::Array(history.steps.clone())),
                        ]),
                    ));
                }
                Json::object(fields)
            })
            .collect();
        Json::object([
            ("version", Json::Number(1.0)),
            ("title", Json::String(self.summary.title.clone())),
            ("model", Json::String(self.summary.model.clone())),
            ("created", Json::Number(self.summary.created as f64)),
            ("updated", Json::Number(self.summary.updated as f64)),
            ("messages", Json::Array(messages)),
        ])
    }

    fn decode(id: String, revision: u64, json: &Json) -> Result<Self, Error> {
        let invalid = || Error("Invalid conversation data".into());
        let text = |key| {
            json.get(key)
                .and_then(Json::as_str)
                .map(str::to_owned)
                .ok_or_else(invalid)
        };
        let time = |key| {
            json.get(key)
                .and_then(Json::as_number)
                .filter(|n| n.is_finite() && *n >= 0.0 && *n <= 9_007_199_254_740_991.0)
                .map(|n| n as u64)
                .ok_or_else(invalid)
        };
        if json.get("version").and_then(Json::as_number) != Some(1.0) {
            return Err(invalid());
        }
        let mut conversation = Conversation::default();
        for item in json
            .get("messages")
            .and_then(Json::as_array)
            .ok_or_else(invalid)?
        {
            let role = match item.get("role").and_then(Json::as_str) {
                Some("user") => Role::User,
                Some("assistant") => Role::Assistant,
                _ => return Err(invalid()),
            };
            let interaction = item
                .get("interaction")
                .map(|h| {
                    Ok(InteractionHistory {
                        base_url: h
                            .get("baseUrl")
                            .and_then(Json::as_str)
                            .ok_or_else(invalid)?
                            .to_owned(),
                        model: h
                            .get("model")
                            .and_then(Json::as_str)
                            .ok_or_else(invalid)?
                            .to_owned(),
                        steps: h
                            .get("steps")
                            .and_then(Json::as_array)
                            .ok_or_else(invalid)?
                            .to_vec(),
                    })
                })
                .transpose()?;
            conversation.push(Message {
                role,
                text: item
                    .get("text")
                    .and_then(Json::as_str)
                    .ok_or_else(invalid)?
                    .to_owned(),
                interaction,
            });
        }
        Ok(Self {
            summary: Summary {
                id,
                title: text("title")?,
                model: text("model")?,
                created: time("created")?,
                updated: time("updated")?,
                messages: conversation.messages().len(),
            },
            conversation,
            revision: Some(revision),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_preserves_messages_metadata_and_revisions() {
        let dir = std::env::temp_dir().join(format!(
            "winc-ai-history-{}",
            winc_store::random_id().unwrap()
        ));
        let store = Store::open(&dir.join("history.sqlite3"), |_| Ok([23; 32])).unwrap();
        let mut thread = Thread::new("test-model").unwrap();
        thread.push(Message::user("Explain the project\nplease"));
        thread.push(Message {
            role: Role::Assistant,
            text: "Here is the explanation".into(),
            interaction: Some(InteractionHistory {
                base_url: "https://example.test".into(),
                model: "test-model".into(),
                steps: vec![Json::object([("type", Json::String("text".into()))])],
            }),
        });
        thread.save(&store).unwrap();
        let summaries = Thread::list(&store).unwrap();
        assert_eq!(summaries.len(), 1);
        assert_eq!(summaries[0].title, "Explain the project please");
        assert_eq!(summaries[0].messages, 2);
        let mut other = Thread::load(&store, &thread.summary.id).unwrap().unwrap();
        assert_eq!(other.conversation, thread.conversation);
        other.push(Message::user("Follow up"));
        other.save(&store).unwrap();
        assert!(thread.save(&store).is_err());
        drop(store);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
