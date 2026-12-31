//! Plain Markdown topics for syntax hover, available before analysis and MDX evaluation.

pub mod markdown;

pub struct Topic {
    pub id: &'static str,
    pub aliases: &'static [&'static str],
    pub title: &'static str,
    pub summary: &'static str,
    pub example: &'static str,
    pub agent: Option<&'static str>,
    pub markdown: &'static str,
    pub path: &'static str,
}

include!(concat!(env!("OUT_DIR"), "/reference.rs"));

pub fn find(name: &str) -> Option<&'static Topic> {
    TOPICS
        .iter()
        .find(|topic| topic.id == name || topic.aliases.contains(&name))
}

impl Topic {
    pub fn content(&self, agent: bool) -> &'static str {
        if agent {
            self.agent.unwrap_or(self.markdown)
        } else {
            self.markdown
        }
    }
}
