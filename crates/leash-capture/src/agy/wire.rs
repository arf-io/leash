//! A borrowed view of the scalar and nested fields in a trajectory row.
//! Unknown payloads stay in custody alongside the interpreted projection.
#[derive(Clone, Copy)]
enum Field<'a> {
    Number(u64),
    Bytes(&'a [u8]),
    Fixed,
}

#[derive(Default)]
pub(super) struct Fields<'a>(Vec<(u32, Field<'a>)>);

fn varint(bytes: &mut &[u8]) -> Option<u64> {
    let mut value = 0;
    for i in 0..10 {
        let (&byte, tail) = bytes.split_first()?;
        *bytes = tail;
        if i == 9 && byte > 1 {
            return None;
        }
        value |= u64::from(byte & 127) << (i * 7);
        if byte < 128 {
            return Some(value);
        }
    }
    None
}

impl<'a> Fields<'a> {
    pub fn parse(mut bytes: &'a [u8]) -> Option<Self> {
        if bytes.len() > 16 << 20 {
            return None;
        }
        let mut fields = Vec::new();
        while !bytes.is_empty() {
            if fields.len() >= 65536 {
                return None;
            }
            let key = u32::try_from(varint(&mut bytes)?).ok()?;
            if key >> 3 == 0 {
                return None;
            }
            let value = match key & 7 {
                0 => Field::Number(varint(&mut bytes)?),
                1 | 5 => {
                    let n = if key & 7 == 1 { 8 } else { 4 };
                    bytes = bytes.get(n..)?;
                    Field::Fixed
                }
                2 => {
                    let n = usize::try_from(varint(&mut bytes)?).ok()?;
                    let (data, rest) = bytes.split_at_checked(n)?;
                    bytes = rest;
                    Field::Bytes(data)
                }
                _ => return None,
            };
            fields.push((key >> 3, value));
        }
        Some(Self(fields))
    }
    pub fn number(&self, n: u32) -> Option<u64> {
        self.0.iter().find_map(|(key, v)| match v {
            Field::Number(value) if *key == n => Some(*value),
            _ => None,
        })
    }
    pub fn bytes(&self, n: u32) -> Option<&'a [u8]> {
        self.all(n).next()
    }
    pub fn all(&self, n: u32) -> impl Iterator<Item = &'a [u8]> + '_ {
        self.0.iter().filter_map(move |(key, v)| match v {
            Field::Bytes(s) if *key == n => Some(*s),
            _ => None,
        })
    }
    pub fn text(&self, n: u32) -> Option<&'a str> {
        std::str::from_utf8(self.bytes(n)?)
            .ok()
            .filter(|s| !s.is_empty())
    }
    pub fn nested(&self, n: u32) -> Self {
        self.bytes(n).and_then(Self::parse).unwrap_or_default()
    }
    pub fn member(&self) -> Option<u32> {
        self.0
            .iter()
            .find(|(n, v)| {
                matches!(v, Field::Bytes(_))
                    && !matches!(n, 1 | 4 | 5 | 31 | 56 | 133 | 147 | 148 | 158)
            })
            .map(|(n, _)| *n)
    }
    pub fn time(&self, n: u32) -> Option<leash_model::Timestamp> {
        let clock = self.nested(n);
        let sec = i64::try_from(clock.number(1)?).ok()?;
        let nano = clock.number(2).unwrap_or(0);
        if nano >= 1_000_000_000 {
            return None;
        }
        leash_model::Timestamp::from_unix_micros(
            sec.checked_mul(1_000_000)?
                .checked_add((nano / 1000) as i64)?,
        )
        .ok()
    }
}
