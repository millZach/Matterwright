use crate::Error;

pub(super) fn is_line_break(raw: &str) -> bool {
    matches!(raw, "\n" | "\r" | "\r\n")
}

pub(crate) fn delimiter(c: char) -> bool {
    c.is_whitespace() || c.is_control() || "#\"=|@[]{}:,".contains(c)
}

#[derive(Clone, Copy)]
pub(super) struct Token<'s> {
    pub raw: &'s str,
    pub line: usize,
    pub column: usize,
}

impl Token<'_> {
    pub fn error(self, expected: impl Into<String>) -> Error {
        Error {
            line: self.line,
            column: self.column,
            found: self.raw.to_owned(),
            expected: expected.into(),
            suggestion: None,
        }
    }

    pub fn unknown(
        self,
        expected: &str,
        name: &str,
        choices: impl Iterator<Item = &'static str>,
    ) -> Error {
        let mut error = self.error(expected);
        error.suggestion = choices
            .min_by_key(|&candidate| (distance(name, candidate), candidate))
            .map(str::to_owned);
        error
    }

    pub fn quoted(self) -> Result<String, Error> {
        serde_json::from_str(self.raw).map_err(|_| self.error("a JSON string"))
    }

    pub fn name(self, expected: &str) -> Result<String, Error> {
        match self.raw.chars().next() {
            Some('"') => self.quoted(),
            Some(c) if !delimiter(c) => Ok(self.raw.to_owned()),
            _ => Err(self.error(expected)),
        }
    }
}

// Levenshtein distance. Keep only one row, sized by the registered name.
fn distance(name: &str, candidate: &str) -> usize {
    let mut row: Vec<_> = (0..=candidate.chars().count()).collect();
    for a in name.chars() {
        let mut diagonal = row[0];
        row[0] += 1;
        for (i, b) in candidate.chars().enumerate() {
            let cost = (diagonal + usize::from(a != b)).min(1 + row[i].min(row[i + 1]));
            diagonal = std::mem::replace(&mut row[i + 1], cost);
        }
    }
    row[row.len() - 1]
}

/// One lookahead token, even for long point arrays. Slices always end on
/// character boundaries. The empty token denotes EOF.
pub(super) struct Tokens<'s> {
    pub next: Token<'s>,
    rest: &'s str,
}

impl<'s> Tokens<'s> {
    pub fn new(source: &'s str) -> Self {
        let mut tokens = Self {
            next: Token {
                raw: "",
                line: 1,
                column: 1,
            },
            rest: source,
        };
        tokens.take();
        tokens
    }

    pub fn take(&mut self) -> Token<'s> {
        let token = self.next;
        if is_line_break(token.raw) {
            self.next.line += 1;
            self.next.column = 1;
        } else {
            self.next.column += token.raw.chars().count();
        }
        loop {
            let Some(c) = self.rest.chars().next() else {
                self.next.raw = "";
                break;
            };
            if c == '\n' || c == '\r' {
                let n = if self.rest.starts_with("\r\n") { 2 } else { 1 };
                (self.next.raw, self.rest) = self.rest.split_at(n);
                break;
            }
            if c.is_whitespace() || c == '#' {
                let n = if c == '#' {
                    self.rest.find(['\n', '\r']).unwrap_or(self.rest.len())
                } else {
                    c.len_utf8()
                };
                self.next.column += self.rest[..n].chars().count();
                self.rest = &self.rest[n..];
                continue;
            }
            let n = if c == '"' {
                quoted_length(self.rest)
            } else if delimiter(c) {
                c.len_utf8()
            } else {
                self.rest.find(delimiter).unwrap_or(self.rest.len())
            };
            (self.next.raw, self.rest) = self.rest.split_at(n);
            break;
        }
        token
    }

    pub fn eat(&mut self, raw: &str) -> bool {
        if self.next.raw != raw {
            return false;
        }
        self.take();
        true
    }

    pub fn expect(&mut self, raw: &str) -> Result<(), Error> {
        if self.eat(raw) {
            Ok(())
        } else {
            Err(self.next.error(format!("'{raw}'")))
        }
    }

    pub fn skip_lines(&mut self) {
        while is_line_break(self.next.raw) {
            self.take();
        }
    }
}

fn quoted_length(s: &str) -> usize {
    let mut escaped = false;
    for (i, c) in s.char_indices().skip(1) {
        match c {
            '\n' | '\r' => return i,
            '"' if !escaped => return i + 1,
            _ => escaped = !escaped && c == '\\',
        }
    }
    s.len()
}
