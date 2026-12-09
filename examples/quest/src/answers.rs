//! Checking answers without knowing them: a phone gets each checkpoint's answer (or what its QR
//! code says) only as a hash, salted with the quest's code, and checks what players give against
//! it, offline.

use sha2::{Digest, Sha256};

/// An answer as it's compared: lowercase, letters and digits, single spaces. "The Blue Door!"
/// and "the blue  door" are the same answer.
pub fn normalise(answer: &str) -> String {
    answer
        .to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// The hash a phone keeps of `answer`, in the quest `code`.
pub fn hash(code: &str, answer: &str) -> String {
    let digest = Sha256::digest(format!("{}:{}", code.to_uppercase(), normalise(answer)));
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Whether `given` is the answer whose hash is `expected`.
pub fn matches(code: &str, given: &str, expected: &str) -> bool {
    !normalise(given).is_empty() && hash(code, given) == expected
}

/// What a scan checkpoint's QR code says: `QUEST PARK42 7KX2Q9MBT4`, which only that checkpoint's
/// code says, and no other app's: too many to guess from its hash.
pub fn qr_content(code: &str) -> String {
    format!("QUEST {code} {}", random(10))
}

/// A quest's code: six letters and digits, without the ones that look alike (0 and O, 1 and I).
pub fn new_code() -> String {
    random(6)
}

fn random(length: usize) -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let mut bytes = vec![0u8; length];
    getrandom::fill(&mut bytes).expect("the system has randomness");
    bytes
        .iter()
        .map(|byte| ALPHABET[usize::from(*byte) % ALPHABET.len()] as char)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_match_however_theyre_written() {
        let expected = hash("park42", "The Blue Door");
        assert!(matches("PARK42", "the blue  door!", &expected));
        assert!(!matches("PARK42", "the red door", &expected));
        assert!(!matches("OTHER1", "the blue door", &expected));
        assert!(!matches("PARK42", " !! ", &hash("PARK42", "")));
    }

    #[test]
    fn codes_are_plain_to_read() {
        let code = new_code();
        assert_eq!(code.len(), 6);
        assert!(!code.contains(['0', 'O', '1', 'I']));
        assert!(qr_content(&code).starts_with(&format!("QUEST {code} ")));
    }
}
