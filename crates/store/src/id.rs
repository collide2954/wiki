//! The public identifiers of D387. Inside, a revision has a 64-bit
//! number. Outside, it has a `UUIDv7` written as 26 characters of Crockford
//! base32, in lower case. The text says nothing of the number of rows.

const ALPHABET: &[u8; 32] = b"0123456789abcdefghjkmnpqrstvwxyz";

/// The 26-character form of a UUID in its usual text form. `None` when the
/// text is not a UUID.
#[must_use]
pub fn encode(uuid: &str) -> Option<String> {
    let hex: Vec<u8> = uuid.bytes().filter(|&c| c != b'-').collect();
    if hex.len() != 32 {
        return None;
    }
    let mut value: u128 = 0;
    for c in hex {
        let digit = char::from(c).to_digit(16)?;
        value = (value << 4) | u128::from(digit);
    }
    // 26 digits of 5 bits hold 130 bits; the first digit holds 3.
    let mut out = [0u8; 26];
    for (k, slot) in out.iter_mut().rev().enumerate() {
        let digit = usize::try_from((value >> (5 * k)) & 31).ok()?;
        *slot = ALPHABET[digit];
    }
    String::from_utf8(out.to_vec()).ok()
}

/// The UUID text of a 26-character identifier, or `None` when the text is
/// not one. Upper case is read as lower case.
#[must_use]
pub fn decode(id: &str) -> Option<String> {
    if id.len() != 26 {
        return None;
    }
    let mut value: u128 = 0;
    for (k, c) in id.bytes().enumerate() {
        let c = c.to_ascii_lowercase();
        let digit = ALPHABET.iter().position(|&a| a == c)?;
        if k == 0 && digit > 7 {
            return None;
        }
        value = (value << 5) | u128::try_from(digit).ok()?;
    }
    let hex = format!("{value:032x}");
    Some(format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    ))
}

#[cfg(test)]
mod tests {
    use super::{decode, encode};
    use proptest::prelude::*;

    #[test]
    fn known_identifiers() {
        assert_eq!(
            encode("00000000-0000-0000-0000-000000000000").as_deref(),
            Some("00000000000000000000000000")
        );
        assert_eq!(
            encode("ffffffff-ffff-ffff-ffff-ffffffffffff").as_deref(),
            Some("7zzzzzzzzzzzzzzzzzzzzzzzzz")
        );
        assert_eq!(
            encode("0193f2a0-7c4e-7abc-8def-0123456789ab").as_deref(),
            Some("01jfsa0z2efay8vvr14d2pf2db")
        );
        assert_eq!(encode("not a uuid"), None);
        assert_eq!(encode("0193f2a0-7c4e-7abc-8def-0123456789ag"), None);
        assert_eq!(decode("8zzzzzzzzzzzzzzzzzzzzzzzzz"), None);
        assert_eq!(decode("0000000000000000000000000u"), None);
        assert_eq!(decode("short"), None);
        assert_eq!(
            decode("01JFSA0Z2EFAY8VVR14D2PF2DB").as_deref(),
            Some("0193f2a0-7c4e-7abc-8def-0123456789ab")
        );
    }

    proptest! {
        #[test]
        fn decode_reverses_encode(value: u128) {
            let hex = format!("{value:032x}");
            let uuid = format!("{}-{}-{}-{}-{}", &hex[0..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..32]);
            let id = encode(&uuid).unwrap_or_default();
            prop_assert_eq!(id.len(), 26);
            prop_assert_eq!(decode(&id), Some(uuid));
        }
    }
}
