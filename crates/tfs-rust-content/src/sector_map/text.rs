//! The 7.7 text sectors (`map.cc` `LoadSector`): `X-Y: Refresh, Content={…}`.

use super::{Attrs, Object, Pos, SECTOR_SIZE, SectorMap, field_pos};

pub fn sector_of(stem: &str) -> Option<Pos> {
    let mut p = stem.split('-');
    let pos = (
        p.next()?.parse().ok()?,
        p.next()?.parse().ok()?,
        p.next()?.parse().ok()?,
    );
    p.next().is_none().then_some(pos)
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    Number(i64),
    Word(String),
    Text(Vec<u8>),
    Sign(u8),
}

fn tokens(data: &[u8]) -> Result<Vec<Token>, String> {
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(&b) = data.get(i) {
        match b {
            b'#' => {
                while data.get(i).is_some_and(|b| *b != b'\n') {
                    i += 1;
                }
            }
            b'"' => {
                let mut s = Vec::new();
                i += 1;
                loop {
                    match data.get(i) {
                        Some(b'"') => break,
                        Some(b'\\') => {
                            i += 1;
                            match data.get(i) {
                                Some(b'n') => s.push(b'\n'),
                                Some(c) => s.push(*c),
                                None => return Err("unterminated string".into()),
                            }
                        }
                        Some(c) => s.push(*c),
                        None => return Err("unterminated string".into()),
                    }
                    i += 1;
                }
                i += 1;
                out.push(Token::Text(s));
            }
            b if b.is_ascii_digit() => {
                let start = i;
                while data.get(i).is_some_and(u8::is_ascii_digit) {
                    i += 1;
                }
                let n = String::from_utf8_lossy(&data[start..i]);
                out.push(Token::Number(n.parse().map_err(|_| "number too big")?));
            }
            b if b.is_ascii_alphabetic() => {
                let start = i;
                while data.get(i).is_some_and(u8::is_ascii_alphanumeric) {
                    i += 1;
                }
                out.push(Token::Word(
                    String::from_utf8_lossy(&data[start..i]).into_owned(),
                ));
            }
            b if b.is_ascii_whitespace() => i += 1,
            b => {
                out.push(Token::Sign(b));
                i += 1;
            }
        }
    }
    Ok(out)
}

struct Parser {
    tokens: Vec<Token>,
    at: usize,
}

impl Parser {
    fn next(&mut self) -> Option<&Token> {
        self.at += 1;
        self.tokens.get(self.at - 1)
    }

    fn sign(&mut self, want: u8) -> Result<(), String> {
        match self.next() {
            Some(Token::Sign(s)) if *s == want => Ok(()),
            other => Err(format!("expected '{}', got {other:?}", char::from(want))),
        }
    }

    fn number(&mut self) -> Result<i64, String> {
        let minus = self.tokens.get(self.at) == Some(&Token::Sign(b'-'));
        if minus {
            self.at += 1;
        }
        match self.next() {
            Some(Token::Number(n)) => Ok(if minus { -n } else { *n }),
            other => Err(format!("expected a number, got {other:?}")),
        }
    }

    fn contents(&mut self) -> Result<Vec<Object>, String> {
        self.sign(b'{')?;
        let mut out: Vec<(u16, Attrs, Vec<Object>)> = Vec::new();
        loop {
            match self.next().cloned() {
                Some(Token::Sign(b'}')) => break,
                Some(Token::Sign(b',')) => {}
                Some(Token::Number(n)) => {
                    let id = u16::try_from(n).map_err(|_| format!("type {n} is too big"))?;
                    out.push((id, Attrs::default(), Vec::new()));
                }
                Some(Token::Word(key)) => {
                    self.sign(b'=')?;
                    let last = out.last_mut().ok_or("attribute without an object")?;
                    match key.as_str() {
                        "Content" => last.2 = self.contents()?,
                        "String" => match self.next() {
                            Some(Token::Text(s)) => last.1.text = Some(s.clone()),
                            other => return Err(format!("expected text, got {other:?}")),
                        },
                        _ => {
                            let n = self.number()?;
                            set_value(&mut last.1, &key, n);
                        }
                    }
                }
                other => return Err(format!("unexpected {other:?} in contents")),
            }
        }
        Ok(out
            .into_iter()
            .map(|(id, attrs, contents)| {
                let mut o = Object::with(id, attrs);
                o.contents = contents;
                o
            })
            .collect())
    }
}

/// Values the server has no OTBM form for (expiry, wear, packed teleports) are dropped,
/// as they were in the 7.7 conversion.
fn set_value(attrs: &mut Attrs, key: &str, n: i64) {
    let word = u16::try_from(n).ok().filter(|v| *v != 0);
    match key {
        "Amount" | "PoolLiquidType" | "ContainerLiquidType" | "Charges" => {
            attrs.subtype = u8::try_from(n).ok();
        }
        "KeyNumber" => attrs.key_number = word,
        "KeyholeNumber" => attrs.keyhole_number = word,
        "Level" => attrs.door_level = word,
        "DoorQuestNumber" => attrs.door_quest = word,
        "DoorQuestValue" => attrs.door_quest_value = word,
        "ChestQuestNumber" => attrs.chest_quest = word,
        _ => {}
    }
}

pub fn read_sector(data: &[u8], sector: Pos, out: &mut SectorMap) -> Result<(), String> {
    let mut p = Parser {
        tokens: tokens(data)?,
        at: 0,
    };
    let mut at = None;
    while let Some(token) = p.next().cloned() {
        match token {
            Token::Sign(b',') => {}
            Token::Number(x) => {
                p.sign(b'-')?;
                let y = p.number()?;
                p.sign(b':')?;
                let side = i64::from(SECTOR_SIZE);
                if x >= side || !(0..side).contains(&y) {
                    return Err(format!("field {x}-{y} is outside the sector"));
                }
                let pos = field_pos(sector, x as u16, y as u16);
                out.entry(pos).or_default();
                at = Some(pos);
            }
            Token::Word(w) => {
                let field = at
                    .and_then(|pos| out.get_mut(&pos))
                    .ok_or("flag without a field")?;
                match w.as_str() {
                    "Refresh" => field.refresh = true,
                    "NoLogout" => field.no_logout = true,
                    "ProtectionZone" => field.protection = true,
                    "Content" => {
                        p.sign(b'=')?;
                        field.objects = p.contents()?;
                    }
                    w => return Err(format!("unknown field flag {w}")),
                }
            }
            other => return Err(format!("unexpected {other:?}")),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_flags_values_and_nested_contents() {
        let text = br#"# Tibia
03-04: Refresh, ProtectionZone, Content={429, 2546 ChestQuestNumber=94 Content={2853 Content={3031 Amount=76}}, 2597 String="a \"b\"\n{c}"}
03-05: Refresh, 03-06: Refresh,
03-07: Content={1949 AbsTeleportDestination=-5}
"#;
        let mut map = SectorMap::new();
        read_sector(text, (1000, 1000, 7), &mut map).unwrap();
        assert_eq!(map.len(), 4);
        let f = &map[&(32003, 32004, 7)];
        assert!(f.refresh && f.protection && !f.no_logout);
        assert_eq!(f.objects[1].attrs().unwrap().chest_quest, Some(94));
        let gold = &f.objects[1].contents[0].contents[0];
        assert_eq!((gold.id, gold.attrs().unwrap().subtype), (3031, Some(76)));
        assert_eq!(f.objects[2].text(), Some(&b"a \"b\"\n{c}"[..]));
        assert!(map[&(32003, 32006, 7)].refresh);
        assert!(map[&(32003, 32007, 7)].objects[0].is_plain());
    }

    #[test]
    fn file_name_is_decimal() {
        assert_eq!(sector_of("0996-0984-07"), Some((996, 984, 7)));
        assert_eq!(sector_of("3e43d87"), None);
    }
}
