//! Valve KeyValues text, read the same way csgo_gc reads it: quoted strings
//! are taken literally (no escapes) and `//` starts a comment outside quotes.

#[derive(Clone, Debug, PartialEq)]
pub enum Kv {
    Str(String),
    Obj(Obj),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Obj(pub Vec<(String, Kv)>);

impl Obj {
    pub fn get(&self, key: &str) -> Option<&Kv> {
        self.0.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    pub fn str(&self, key: &str) -> Option<&str> {
        match self.get(key) {
            Some(Kv::Str(s)) => Some(s),
            _ => None,
        }
    }

    pub fn obj(&self, key: &str) -> Option<&Obj> {
        match self.get(key) {
            Some(Kv::Obj(o)) => Some(o),
            _ => None,
        }
    }

    /// Replaces the value in place, or appends it.
    pub fn set(&mut self, key: &str, value: Kv) {
        match self.0.iter_mut().find(|(k, _)| k == key) {
            Some((_, v)) => *v = value,
            None => self.0.push((key.to_owned(), value)),
        }
    }

    pub fn remove(&mut self, key: &str) {
        self.0.retain(|(k, _)| k != key);
    }

    pub fn obj_mut(&mut self, key: &str) -> &mut Obj {
        if self.obj(key).is_none() {
            self.set(key, Kv::Obj(Obj::default()));
        }
        match self.0.iter_mut().find(|(k, _)| k == key) {
            Some((_, Kv::Obj(o))) => o,
            _ => unreachable!("the object was just inserted"),
        }
    }

    /// Repeated keys merge, which is what csgo_gc does.
    fn merge(&mut self, key: String, value: Kv) {
        match (self.0.iter_mut().find(|(k, _)| *k == key), value) {
            (Some((_, Kv::Obj(old))), Kv::Obj(new)) => {
                for (k, v) in new.0 {
                    old.merge(k, v);
                }
            }
            (Some((_, old)), value) => *old = value,
            (None, value) => self.0.push((key, value)),
        }
    }
}

#[derive(PartialEq)]
enum Token {
    Open,
    Close,
    Text(String),
}

struct Lexer<'a> {
    rest: &'a str,
    line: usize,
}

impl Lexer<'_> {
    fn take(&mut self, len: usize) -> String {
        let (head, tail) = self.rest.split_at(len);
        self.line += head.matches('\n').count();
        self.rest = tail;
        head.to_owned()
    }

    fn next(&mut self) -> Result<Option<Token>, String> {
        loop {
            let blank = self.rest.len() - self.rest.trim_start().len();
            self.take(blank);
            if !self.rest.starts_with("//") {
                break;
            }
            let end = self.rest.find('\n').unwrap_or(self.rest.len());
            self.take(end);
        }
        let Some(first) = self.rest.chars().next() else {
            return Ok(None);
        };
        Ok(Some(match first {
            '{' => {
                self.take(1);
                Token::Open
            }
            '}' => {
                self.take(1);
                Token::Close
            }
            '"' => {
                let line = self.line;
                self.take(1);
                let end = self
                    .rest
                    .find('"')
                    .ok_or_else(|| format!("line {line}: a quote is never closed"))?;
                let text = self.take(end);
                self.take(1);
                Token::Text(text)
            }
            _ => {
                let end = self
                    .rest
                    .find(|c: char| c.is_whitespace() || matches!(c, '{' | '}' | '"'))
                    .unwrap_or(self.rest.len());
                Token::Text(self.take(end))
            }
        }))
    }

    fn object(&mut self, nested: bool) -> Result<Obj, String> {
        let mut out = Obj::default();
        loop {
            let key = match self.next()? {
                None if nested => return Err("the file ends early: a } is missing".into()),
                None => return Ok(out),
                Some(Token::Close) if nested => return Ok(out),
                Some(Token::Text(key)) => key,
                Some(_) => return Err(format!("line {}: unexpected bracket", self.line)),
            };
            match self.next()? {
                Some(Token::Text(value)) => out.merge(key, Kv::Str(value)),
                Some(Token::Open) => {
                    let child = self.object(true)?;
                    out.merge(key, Kv::Obj(child));
                }
                _ => return Err(format!("line {}: \"{key}\" has no value", self.line)),
            }
        }
    }
}

pub fn parse(text: &str) -> Result<Obj, String> {
    let rest = text.trim_start_matches('\u{feff}');
    let mut lexer = Lexer { rest, line: 1 };
    // Version 1 of this editor could write a file that is one nameless block.
    if lexer.next()? == Some(Token::Open) {
        let obj = lexer.object(true)?;
        return match lexer.next()? {
            None => Ok(obj),
            Some(_) => Err(format!("line {}: unexpected text at the end", lexer.line)),
        };
    }
    Lexer { rest, line: 1 }.object(false)
}

pub fn write(obj: &Obj) -> String {
    let mut out = String::new();
    write_into(obj, 0, &mut out);
    out
}

fn write_into(obj: &Obj, depth: usize, out: &mut String) {
    let pad = "\t".repeat(depth);
    // The format has no escapes, so a quote inside a value would break the file.
    let clean = |s: &str| s.replace('"', "'");
    for (key, value) in &obj.0 {
        out.push_str(&format!("{pad}\"{}\"", clean(key)));
        match value {
            Kv::Str(s) => out.push_str(&format!("\t\t\"{}\"\n", clean(s))),
            Kv::Obj(o) => {
                out.push_str(&format!("\n{pad}{{\n"));
                write_into(o, depth + 1, out);
                out.push_str(&format!("{pad}}}\n"));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips() {
        let text = "\"items\"\n{\n\t\"2\"\n\t{\n\t\t\"custom_name\"\t\t\"http://a \\ b\"\n\t}\n}\n";
        assert_eq!(write(&parse(text).unwrap()), text);
    }

    #[test]
    fn skips_comments_and_reads_bare_words() {
        let obj = parse("\u{feff}// hi\nitems { a 1 // x\n b \"2\" }").unwrap();
        assert_eq!(obj.obj("items").unwrap().str("b"), Some("2"));
    }

    #[test]
    fn rejects_damaged_files() {
        assert!(parse("\"items\" { \"1\" {").is_err());
        assert!(parse("\"items\" \"1").is_err());
        assert!(parse("\"items\" { } }").is_err());
    }

    #[test]
    fn quotes_cannot_break_the_file() {
        let mut obj = Obj::default();
        obj.set("custom_name", Kv::Str("a \"b\"".into()));
        assert_eq!(
            parse(&write(&obj)).unwrap().str("custom_name"),
            Some("a 'b'")
        );
    }
}
