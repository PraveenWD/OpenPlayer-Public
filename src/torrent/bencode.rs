//! Bounded, borrowing decoder. Keep original dictionary slices for the v1
//! info hash instead of hashing a normalized or abbreviated representation.
use std::collections::BTreeMap;

pub(super) enum Value<'a> {
    Bytes(&'a [u8]),
    Number(i64),
    List(Vec<Value<'a>>),
    Dict(&'a [u8], BTreeMap<&'a [u8], Value<'a>>),
}

impl<'a> Value<'a> {
    pub fn get(&self, key: &[u8]) -> Option<&Self> {
        if let Self::Dict(_, d) = self {
            d.get(key)
        } else {
            None
        }
    }
    pub fn bytes(&self) -> Option<&'a [u8]> {
        if let Self::Bytes(v) = self {
            Some(v)
        } else {
            None
        }
    }
    pub fn uint(&self) -> Option<u64> {
        if let Self::Number(n) = self {
            u64::try_from(*n).ok()
        } else {
            None
        }
    }
    pub fn list(&self) -> Option<&[Self]> {
        if let Self::List(v) = self {
            Some(v)
        } else {
            None
        }
    }
}

struct Decoder<'a> {
    data: &'a [u8],
    remaining: usize,
}

impl<'a> Decoder<'a> {
    fn number(&mut self, delimiter: u8) -> Option<i64> {
        let n = self.data.iter().take(21).position(|x| *x == delimiter)?;
        let (digits, tail) = self.data.split_at(n);
        if digits.is_empty()
            || digits.starts_with(b"+")
            || digits.starts_with(b"-0")
            || (digits.len() > 1 && digits[0] == b'0')
        {
            return None;
        }
        self.data = &tail[1..];
        std::str::from_utf8(digits).ok()?.parse().ok()
    }
    fn string(&mut self) -> Option<&'a [u8]> {
        if !self.data.first()?.is_ascii_digit() {
            return None;
        }
        let len = usize::try_from(self.number(b':')?).ok()?;
        let (v, tail) = self.data.split_at_checked(len)?;
        self.data = tail;
        Some(v)
    }
    fn read(&mut self, depth: usize) -> Option<Value<'a>> {
        if depth > 20 {
            return None;
        }
        self.remaining = self.remaining.checked_sub(1)?;
        let input = self.data;
        let (&first, rest) = input.split_first()?;
        self.data = rest;
        match first {
            b'd' => {
                let mut entries = BTreeMap::new();
                while *self.data.first()? != b'e' {
                    let key = self.string()?;
                    if entries.insert(key, self.read(depth + 1)?).is_some() {
                        return None;
                    }
                }
                self.data = &self.data[1..];
                Some(Value::Dict(
                    &input[..input.len() - self.data.len()],
                    entries,
                ))
            }
            b'l' => {
                let mut entries = Vec::new();
                while *self.data.first()? != b'e' {
                    entries.push(self.read(depth + 1)?)
                }
                self.data = &self.data[1..];
                Some(Value::List(entries))
            }
            b'i' => Some(Value::Number(self.number(b'e')?)),
            b'0'..=b'9' => {
                self.data = input;
                Some(Value::Bytes(self.string()?))
            }
            _ => None,
        }
    }
}

pub(super) fn parse(input: &[u8]) -> Option<Value<'_>> {
    let (value, tail) = prefix(input)?;
    tail.is_empty().then_some(value)
}

// An extended metadata response appends a raw block after its dictionary.
pub(super) fn prefix(input: &[u8]) -> Option<(Value<'_>, &[u8])> {
    let mut decoder = Decoder {
        data: input,
        remaining: 65_536,
    };
    let root = decoder.read(0)?;
    Some((root, decoder.data))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_duplicates_truncation_overflow_and_deep_nesting() {
        for raw in [
            b"d1:ai2e1:ai3ee".as_slice(),
            b"i+5e",
            b"i-0e",
            b"i003e",
            b"i1eX",
            b"02:ab",
            b"99:a",
            b"-1:a",
            b"d",
            b"li1e",
            b"18446744073709551615:",
            b"de0:",
        ] {
            assert!(parse(raw).is_none())
        }
        assert!(parse(&[b'l'; 5000]).is_none());
        let decoded = parse(b"d1:ai-3e1:b3:abce").unwrap();
        assert_eq!(decoded.get(b"b").unwrap().bytes(), Some(b"abc".as_slice()));
    }
}
