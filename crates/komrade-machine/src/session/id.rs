use komrade_kernel::SessionId;
use nanoid::nanoid;

const ID_ALPHABET: [char; 36] = [
    '0', '1', '2', '3', '4', '5', '6', '7', '8', '9', 'a', 'b', 'c', 'd', 'e', 'f', 'g', 'h', 'i',
    'j', 'k', 'l', 'm', 'n', 'o', 'p', 'q', 'r', 's', 't', 'u', 'v', 'w', 'x', 'y', 'z',
];

/// A generatable id. Defined here (not in kernel) because generation pulls in
/// `nanoid`; a local trait can be implemented for kernel's foreign id types.
pub trait Id {
    fn generate() -> Self;
}

impl Id for SessionId {
    fn generate() -> Self {
        SessionId::from(nanoid!(21, &ID_ALPHABET))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generate_produces_distinct_21_char_ids() {
        let a = SessionId::generate();
        let b = SessionId::generate();
        assert_eq!(a.as_str().len(), 21);
        assert_ne!(a, b);
    }
}
