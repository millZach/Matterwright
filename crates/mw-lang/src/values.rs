use crate::{Error, tokens::Tokens};
use mw_core::{Id, Kind};
use serde_json::Value as Json;

impl Tokens<'_> {
    // Follow the declared kind down to individual coordinates and indices.
    // Only the schema determines nesting depth, never the source text.
    pub fn value(&mut self, kind: Kind) -> Result<Json, Error> {
        match kind {
            Kind::Float => self.number(),
            Kind::Integer => {
                let token = self.take();
                serde_json::from_str::<i64>(token.raw)
                    .map(Json::from)
                    .map_err(|_| token.error("a signed 64-bit JSON integer"))
            }
            Kind::Boolean => match self.next.raw {
                "true" | "false" => Ok((self.take().raw == "true").into()),
                _ => Err(self.next.error("true or false")),
            },
            Kind::Text => {
                let token = self.take();
                let text = token.quoted()?;
                if text.len() > 256 || text.chars().any(char::is_control) {
                    return Err(
                        token.error("text up to 256 UTF-8 bytes without control characters")
                    );
                }
                Ok(text.into())
            }
            Kind::Vec3 => self.vector(),
            Kind::Points | Kind::Faces if self.eat("{") => self.literal(),
            Kind::Points => self.array(Self::vector),
            Kind::Faces => self.array(|p| p.array(Self::index)),
        }
    }

    fn number(&mut self) -> Result<Json, Error> {
        let token = self.take();
        serde_json::from_str(token.raw)
            .map(Json::Number)
            .map_err(|_| token.error("a finite JSON number"))
    }

    fn index(&mut self) -> Result<Json, Error> {
        let token = self.take();
        serde_json::from_str::<u32>(token.raw)
            .map(Json::from)
            .map_err(|_| token.error("a zero-based unsigned 32-bit index"))
    }

    fn vector(&mut self) -> Result<Json, Error> {
        self.expect("[")?;
        let mut values = Vec::with_capacity(3);
        for i in 0..3 {
            self.skip_lines();
            if i > 0 {
                self.expect(",")?;
                self.skip_lines();
            }
            values.push(self.number()?);
        }
        self.skip_lines();
        self.expect("]")?;
        Ok(Json::Array(values))
    }

    fn array(&mut self, element: fn(&mut Self) -> Result<Json, Error>) -> Result<Json, Error> {
        self.expect("[")?;
        self.skip_lines();
        let mut values = Vec::new();
        if !self.eat("]") {
            loop {
                values.push(element(self)?);
                self.skip_lines();
                if self.eat("]") {
                    break;
                }
                self.expect(",")?;
                self.skip_lines();
            }
        }
        Ok(Json::Array(values))
    }

    fn literal(&mut self) -> Result<Json, Error> {
        self.skip_lines();
        let key = self.take();
        if key.quoted()? != "literal" {
            return Err(key.error(r#""literal""#));
        }
        self.skip_lines();
        self.expect(":")?;
        self.skip_lines();
        let token = self.take();
        let id = token.quoted()?;
        Id::try_from(id.clone()).map_err(|_| token.error("a 64-digit hex literal ID"))?;
        self.skip_lines();
        self.expect("}")?;
        Ok(serde_json::json!({ "literal": id }))
    }
}
