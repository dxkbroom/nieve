//! Complete a partial script command line from its projected usage spec.

use usage::Spec;
use usage::parse::{ParseValue, parse_partial};

/// One candidate per line, matching `usage complete-word` for the projected script spec.
pub(crate) fn complete_word(spec: &Spec, words: &[String], cword: Option<usize>) -> Vec<String> {
    let cword = cword.unwrap_or_else(|| words.len().saturating_sub(1));
    let prefix = words.get(cword).cloned().unwrap_or_default();
    let before: Vec<String> = words.iter().take(cword).cloned().collect();
    let Ok(parsed) = parse_partial(spec, &before) else {
        return Vec::new();
    };

    let mut candidates = Vec::new();
    if !prefix.starts_with('-') {
        for arg in &parsed.cmd.args {
            if parsed.args.contains_key(arg) {
                continue;
            }
            if let Some(choices) = &arg.choices {
                for choice in &choices.choices {
                    if choice.starts_with(&prefix) {
                        candidates.push(choice.clone());
                    }
                }
            }
            break;
        }
        for sub in parsed.cmd.subcommands.values() {
            if sub.hide {
                continue;
            }
            if sub.name.starts_with(&prefix) {
                candidates.push(sub.name.clone());
            }
            for alias in &sub.aliases {
                if alias.starts_with(&prefix) {
                    candidates.push(alias.clone());
                }
            }
        }
    }

    for flag in parsed.available_flags.values() {
        if flag.hide {
            continue;
        }
        let already = matches!(
            parsed.flags.get(flag),
            Some(ParseValue::Bool(true) | ParseValue::String(_) | ParseValue::MultiString(_))
        );
        if already && !flag.var && flag.arg.is_none() {
            continue;
        }
        for long in &flag.long {
            let spelling = format!("--{long}");
            if spelling.starts_with(&prefix) {
                candidates.push(spelling);
            }
        }
        for short in &flag.short {
            let spelling = format!("-{short}");
            if spelling.starts_with(&prefix) {
                candidates.push(spelling);
            }
        }
        if matches!(
            parsed.flags.get(flag),
            Some(ParseValue::Bool(true) | ParseValue::String(_))
        ) && let Some(choices) = flag.arg.as_ref().and_then(|arg| arg.choices.as_ref())
        {
            for choice in &choices.choices {
                if choice.starts_with(&prefix) {
                    candidates.push(choice.clone());
                }
            }
        }
    }

    if "-h".starts_with(&prefix) {
        candidates.push("-h".into());
    }
    if "--help".starts_with(&prefix) {
        candidates.push("--help".into());
    }

    candidates.sort();
    candidates.dedup();
    candidates
}
