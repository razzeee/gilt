use super::{Diagnostic, Token};

pub(super) fn decode(token: Token<'_>) -> Result<String, Diagnostic> {
    let text = &token.text[1..token.text.len() - 1];
    let mut chars = text.char_indices();
    let mut value = String::new();
    while let Some((offset, c)) = chars.next() {
        let start = token.start + 1 + offset;
        if c != '\\' {
            value.push(c);
            continue;
        }
        let invalid = |end| {
            Diagnostic::new(
                "syntax",
                "invalid string escape",
                start,
                token.start + 1 + end,
            )
        };
        value.push(match chars.next() {
            Some((_, '"')) => '"',
            Some((_, '\\')) => '\\',
            Some((_, 'n')) => '\n',
            Some((_, 'r')) => '\r',
            Some((_, 't')) => '\t',
            Some((_, '0')) => '\0',
            Some((_, 'u')) if chars.as_str().starts_with('{') => {
                chars.next();
                let digits = chars
                    .as_str()
                    .split_once('}')
                    .ok_or_else(|| invalid(text.len()))?
                    .0;
                let end = offset + 4 + digits.len();
                if !(1..=6).contains(&digits.len())
                    || !digits.bytes().all(|b| b.is_ascii_hexdigit())
                {
                    return Err(invalid(end));
                }
                chars.nth(digits.len());
                u32::from_str_radix(digits, 16)
                    .ok()
                    .and_then(char::from_u32)
                    .ok_or_else(|| invalid(end))?
            }
            Some((i, c)) => return Err(invalid(i + c.len_utf8())),
            None => return Err(invalid(text.len())),
        });
    }
    Ok(value)
}
