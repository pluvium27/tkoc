//! GPT-2 style byte-to-unicode mapping used by the `ByteLevel` pre-tokenizer.

const fn build_byte_to_char() -> [char; 256] {
    let mut table = ['\0'; 256];
    let mut n = 0u32;
    let mut b = 0usize;
    while b < 256 {
        let c = b as u32;
        let mapped =
            if (c >= 33 && c <= 126) || (c >= 0xA1 && c <= 0xAC) || (c >= 0xAE && c <= 0xFF) {
                c
            } else {
                let value = 256 + n;
                n += 1;
                value
            };
        // All values are either <= 0xFF or in 0x100..=0x1FF.
        table[b] = unsafe { char::from_u32_unchecked(mapped) };
        b += 1;
    }
    table
}

static BYTE_TO_CHAR: [char; 256] = build_byte_to_char();

/// ByteLevel with `use_regex=false` and `add_prefix_space=false`: every UTF-8
/// byte of the input piece is replaced by its byte-level code point.
pub(crate) fn byte_level_encode(piece: &str) -> String {
    let bytes = piece.as_bytes();
    let mut out = String::with_capacity(bytes.len() + bytes.len() / 2 + 8);
    for &b in bytes {
        out.push(BYTE_TO_CHAR[b as usize]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gpt2_mapping_examples() {
        assert_eq!(byte_level_encode("Hello world"), "HelloĠworld");
        assert_eq!(byte_level_encode("\n"), "Ċ");
        assert_eq!(byte_level_encode("é"), "Ã©");
        assert_eq!(byte_level_encode("中"), "ä¸Ń");
        assert_eq!(BYTE_TO_CHAR[0x20], '\u{0120}');
        assert_eq!(BYTE_TO_CHAR[0xA0], 'ł');
    }
}
