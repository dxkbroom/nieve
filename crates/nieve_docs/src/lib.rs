//! The Nieve reference topics, generated from `docs/reference` by the build script.

pub struct Topic {
    pub id: &'static str,
    pub aliases: &'static [&'static str],
    pub title: &'static str,
    pub summary: &'static str,
    pub example: &'static str,
    pub markdown: &'static str,
    pub path: &'static str,
}

include!(concat!(env!("OUT_DIR"), "/reference.rs"));

pub fn find(name: &str) -> Option<&'static Topic> {
    TOPICS
        .iter()
        .find(|topic| topic.id == name || topic.aliases.contains(&name))
}
