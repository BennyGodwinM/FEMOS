//! Help while writing a script: completion, the signature of the call being
//! typed and the list behind the API browser. All of it reads the registry that
//! generates the reference, so it offers exactly what exists.

use sf_script::FnDoc;

/// One thing that can be completed to.
#[derive(Clone, PartialEq, Debug)]
pub struct Completion {
    /// What replaces the typed word.
    pub insert: String,
    pub label: String,
    pub about: String,
}

/// What the Script pane remembers for its help.
#[derive(Clone, Default)]
pub struct Assist {
    pub browser: bool,
    pub filter: String,
    /// The highlighted completion.
    pub choice: usize,
    /// Cursor position, in characters.
    pub cursor: usize,
    /// Where Escape closed the list; it opens again once the cursor leaves.
    pub dismissed: Option<usize>,
    /// Ask the editor for the focus and put the cursor at `cursor`.
    pub place: bool,
}

fn word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The byte index of the `chars`th character.
pub fn byte_at(text: &str, chars: usize) -> usize {
    text.char_indices().nth(chars).map_or(text.len(), |c| c.0)
}

fn trailing_word(text: &str) -> &str {
    let start = text
        .char_indices()
        .rev()
        .take_while(|(_, c)| word(*c))
        .last()
        .map_or(text.len(), |c| c.0);
    &text[start..]
}

/// Whether the end of `text` is inside a string or a comment.
fn quoted_or_comment(text: &str) -> bool {
    let line = text.rsplit('\n').next().unwrap_or(text);
    let mut inside = None;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match inside {
            Some(q) if c == q => inside = None,
            Some(_) if c == '\\' => {
                chars.next();
            }
            Some(_) => {}
            None if c == '"' || c == '`' => inside = Some(c),
            None if c == '/' && chars.peek() == Some(&'/') => return true,
            None => {}
        }
    }
    inside.is_some()
}

/// The object written before the word at the end of `text`: `model` in
/// `model.add_`.
fn object_before<'a>(text: &'a str, typed: &str) -> Option<&'a str> {
    let head = &text[..text.len() - typed.len()];
    head.strip_suffix('.').map(trailing_word)
}

/// The characters already typed and what they can become.
pub fn completions(docs: &[FnDoc], text: &str, cursor: usize) -> (usize, Vec<Completion>) {
    let before = &text[..byte_at(text, cursor)];
    let typed = trailing_word(before);
    let start = cursor - typed.chars().count();
    if quoted_or_comment(before) {
        return (start, Vec::new());
    }
    let object = object_before(before, typed);
    let mut out: Vec<Completion> = Vec::new();
    let mut offer = |insert: String, label: String, about: &str| {
        if !out.iter().any(|c| c.insert == insert) {
            out.push(Completion {
                insert,
                label,
                about: about.to_string(),
            });
        }
    };
    match object {
        Some(o) => {
            for d in docs.iter().filter(|d| d.object == o) {
                if d.name().starts_with(typed) {
                    offer(d.name().to_string(), d.signature.to_string(), d.about);
                }
            }
        }
        None if typed.chars().count() >= 2 => {
            for d in docs {
                if d.object.is_empty() {
                    if d.name().starts_with(typed) {
                        offer(d.name().to_string(), d.signature.to_string(), d.about);
                    }
                } else if d.object.starts_with(typed) {
                    offer(d.object.to_string(), d.object.to_string(), "");
                }
            }
        }
        None => {}
    }
    // Nothing left to add.
    if out.len() == 1 && out[0].insert == typed {
        out.clear();
    }
    out.sort_by(|a, b| a.insert.cmp(&b.insert));
    (start, out)
}

/// The innermost call that is open at the cursor, as the functions it can be.
pub fn signatures<'a>(docs: &'a [FnDoc], text: &str, cursor: usize) -> Vec<&'a FnDoc> {
    let before = &text[..byte_at(text, cursor)];
    let mut open = Vec::new();
    let mut inside = None;
    let mut comment = false;
    let mut chars = before.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if comment {
            comment = c != '\n';
            continue;
        }
        match inside {
            Some(q) if c == q => inside = None,
            Some(_) if c == '\\' => {
                chars.next();
            }
            Some(_) => {}
            None => match c {
                '"' | '`' => inside = Some(c),
                '/' if chars.peek().map(|x| x.1) == Some('/') => comment = true,
                '(' | '[' | '{' => open.push((c, i)),
                ')' | ']' | '}' => {
                    open.pop();
                }
                _ => {}
            },
        }
    }
    let Some(&(_, at)) = open.iter().rev().find(|o| o.0 == '(') else {
        return Vec::new();
    };
    let head = &before[..at];
    let name = trailing_word(head);
    if name.is_empty() {
        return Vec::new();
    }
    let object = object_before(head, name).unwrap_or("");
    docs.iter()
        .filter(|d| d.object == object && d.name() == name)
        .collect()
}

/// The functions whose name or description holds every word of `filter`.
pub fn search<'a>(docs: &'a [FnDoc], filter: &str) -> Vec<&'a FnDoc> {
    let words: Vec<String> = filter.split_whitespace().map(str::to_lowercase).collect();
    docs.iter()
        .filter(|d| {
            let all = format!("{}.{} {}", d.object, d.signature, d.about).to_lowercase();
            words.iter().all(|w| all.contains(w.as_str()))
        })
        .collect()
}

/// The text a browser entry puts into the editor.
pub fn call_text(d: &FnDoc) -> String {
    let name = if d.object.is_empty() {
        d.name().to_string()
    } else {
        format!("{}.{}", d.object, d.name())
    };
    let arguments = d
        .signature
        .split_once('(')
        .and_then(|(_, r)| r.split_once(')'))
        .map_or("", |(a, _)| a);
    format!("{name}({arguments})")
}

/// Replaces the characters `from..to` with `with`; returns the new cursor.
pub fn replace(text: &mut String, from: usize, to: usize, with: &str) -> usize {
    let (a, b) = (byte_at(text, from), byte_at(text, to.max(from)));
    text.replace_range(a..b, with);
    from + with.chars().count()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(text: &str) -> Vec<String> {
        let docs = sf_script::documented();
        let (_, c) = completions(&docs, text, text.chars().count());
        c.into_iter().map(|c| c.insert).collect()
    }

    #[test]
    fn completes_members_and_objects() {
        assert!(names("model.add_no").contains(&"add_node".to_string()));
        assert!(names("let x = 1;\nsolve.").contains(&"run".to_string()));
        assert!(names("conn").contains(&"connect".to_string()));
        assert!(names("print(\"model.add_").is_empty());
        assert!(names("// model.").is_empty());
        assert!(names("x").is_empty());
    }

    #[test]
    fn finds_the_open_call() {
        let docs = sf_script::documented();
        let at = |t: &str| {
            signatures(&docs, t, t.chars().count())
                .iter()
                .map(|d| format!("{}.{}", d.object, d.name()))
                .next()
        };
        assert_eq!(at("mesh.node(#{xyz: [1.0, ").as_deref(), Some("mesh.node"));
        assert_eq!(
            at("model.add_node(a.len(), \")\", ").as_deref(),
            Some("model.add_node")
        );
        assert_eq!(at("model.add_node(1, 2, 3); "), None);
    }

    #[test]
    fn searching_and_inserting() {
        let docs = sf_script::documented();
        let found = search(&docs, "check before run");
        assert!(
            found.iter().any(|d| d.name() == "preflight"),
            "{}",
            found.len()
        );
        let mut text = "é model.ad".to_string();
        let end = replace(&mut text, 8, 10, "add_node");
        assert_eq!((text.as_str(), end), ("é model.add_node", 16));
    }
}
