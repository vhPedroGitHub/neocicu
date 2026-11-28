use std::io::Read;

use super::{read_source, Asset, Error, NamedAsset};

const MAX_DEPTH: usize = 64;

#[derive(Clone, Copy)]
enum Token<'a> {
    Open(usize),
    Close,
    Name(&'a str),
    Quoted(&'a str),
}

struct Tokens<'a> {
    source: &'a str,
    offset: usize,
}

impl<'a> Tokens<'a> {
    fn new(source: &'a str) -> Self {
        Self { source, offset: 0 }
    }

    fn next(&mut self) -> Result<Option<Token<'a>>, Error> {
        let bytes = self.source.as_bytes();
        while bytes.get(self.offset).is_some_and(u8::is_ascii_whitespace) {
            self.offset += 1;
        }
        let start = self.offset;
        let Some(&byte) = bytes.get(start) else {
            return Ok(None);
        };
        self.offset += 1;
        let token = match byte {
            b'(' => Token::Open(start),
            b')' => Token::Close,
            b'"' => loop {
                match bytes.get(self.offset) {
                    Some(b'"') => {
                        let value = &self.source[start + 1..self.offset];
                        self.offset += 1;
                        break Token::Quoted(value);
                    }
                    Some(b'\\') => self.offset += 2,
                    Some(_) => self.offset += 1,
                    None => return Err(self.invalid("unterminated quoted string")),
                }
            },
            _ => {
                while bytes
                    .get(self.offset)
                    .is_some_and(|b| !b.is_ascii_whitespace() && !matches!(b, b'(' | b')' | b'"'))
                {
                    self.offset += 1;
                }
                Token::Name(&self.source[start..self.offset])
            }
        };
        Ok(Some(token))
    }

    fn header(&mut self, expected: &str) -> Result<usize, Error> {
        match (self.next()?, self.next()?) {
            (Some(Token::Open(start)), Some(Token::Name(name))) if name == expected => Ok(start),
            _ => Err(self.invalid(&format!("expected {expected} record"))),
        }
    }

    fn name(&mut self) -> Result<String, Error> {
        let name = match self.next()? {
            Some(Token::Name(name)) => name.into(),
            Some(Token::Quoted(name)) => {
                let mut chars = name.chars();
                let mut decoded = String::new();
                while let Some(ch) = chars.next() {
                    let ch = if ch == '\\' {
                        match chars.next() {
                            Some('\\') => '\\',
                            Some('"') => '"',
                            Some('n') => '\n',
                            Some('r') => '\r',
                            Some('t') => '\t',
                            _ => return Err(self.invalid("unsupported name escape")),
                        }
                    } else {
                        ch
                    };
                    decoded.push(ch);
                }
                decoded
            }
            _ => return Err(self.invalid("missing name")),
        };
        if name.trim().is_empty() {
            return Err(self.invalid("blank name"));
        }
        Ok(name)
    }

    fn close_record(&mut self, mut depth: usize) -> Result<(), Error> {
        let parent = depth - 1;
        while depth > parent {
            match self.next()? {
                Some(Token::Open(_)) => {
                    depth += 1;
                    if depth > MAX_DEPTH {
                        return Err(self.invalid("nesting limit exceeded"));
                    }
                }
                Some(Token::Close) => depth -= 1,
                Some(Token::Name(_) | Token::Quoted(_)) => {}
                None => return Err(self.invalid("unterminated record")),
            }
        }
        Ok(())
    }

    fn finish(&mut self) -> Result<(), Error> {
        if self.next()?.is_some() {
            return Err(self.invalid("trailing data"));
        }
        Ok(())
    }

    fn invalid(&self, reason: &str) -> Error {
        Error::Invalid(format!("KiCad byte {}: {reason}", self.offset))
    }
}

/// Import KiCad 6+ `.kicad_sym` library records as named raw symbol assets.
pub fn import_kicad_symbols(reader: impl Read) -> Result<Vec<NamedAsset>, Error> {
    let source = read_source(reader)?;
    let mut tokens = Tokens::new(source.strip_prefix('\u{feff}').unwrap_or(&source));
    tokens.header("kicad_symbol_lib")?;
    let mut symbols = Vec::new();
    loop {
        match tokens.next()? {
            Some(Token::Open(start)) => {
                let name = match tokens.next()? {
                    Some(Token::Name("symbol")) => Some(tokens.name()?),
                    Some(Token::Name(_)) => None,
                    _ => return Err(tokens.invalid("missing record type")),
                };
                tokens.close_record(2)?;
                if let Some(name) = name {
                    symbols.push(NamedAsset {
                        name,
                        asset: Asset::KicadSymbol(tokens.source[start..tokens.offset].into()),
                    });
                }
            }
            Some(Token::Close) => break,
            _ => return Err(tokens.invalid("expected library record or closing parenthesis")),
        }
    }
    tokens.finish()?;
    Ok(symbols)
}

/// Import one KiCad `.kicad_mod` footprint, preserving its complete record.
pub fn import_kicad_footprint(reader: impl Read) -> Result<NamedAsset, Error> {
    let source = read_source(reader)?;
    let mut tokens = Tokens::new(source.strip_prefix('\u{feff}').unwrap_or(&source));
    let start = tokens.header("footprint")?;
    let name = tokens.name()?;
    tokens.close_record(1)?;
    let end = tokens.offset;
    tokens.finish()?;
    Ok(NamedAsset {
        name,
        asset: Asset::KicadFootprint(tokens.source[start..end].into()),
    })
}
