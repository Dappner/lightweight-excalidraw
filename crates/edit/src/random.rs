//! Ids, seeds and nonces. Excalidraw's `random.ts`: `randomInteger` is `floor(random * 2^31)`
//! (used for `seed` and `versionNonce`), `randomId` a 21 character nanoid.

use std::{
    cell::Cell,
    hash::{BuildHasher, Hasher},
    time::{SystemTime, UNIX_EPOCH},
};

thread_local! {
    static STATE: Cell<u64> = const { Cell::new(0) };
}

/// xorshift64*, seeded from the OS (via `RandomState`) and the clock on first use.
fn next_u64() -> u64 {
    STATE.with(|s| {
        let mut x = s.get();
        if x == 0 {
            let mut h = std::hash::RandomState::new().build_hasher();
            h.write_u128(SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos()));
            x = h.finish() | 1;
        }
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        s.set(x);
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    })
}

/// `randomInteger`: an integer in `[0, 2^31)`.
pub(crate) fn random_integer() -> f64 {
    (next_u64() >> 33) as f64
}

const NANOID_ALPHABET: &[u8] = b"useandom-26T198340PX75pxJACKVERYMINDBUSHWOLF_GQZbfghjklqvwyzrict";

/// `randomId`: a 21 character nanoid.
pub(crate) fn random_id() -> String {
    (0..21).map(|_| NANOID_ALPHABET[(next_u64() >> 58) as usize] as char).collect()
}

/// An 8 character lowercase alphanumeric id, which is what Obsidian's Excalidraw plugin uses (the
/// id doubles as a markdown block reference, so it must not contain `_`).
pub(crate) fn random_short_id() -> String {
    const ALPHABET: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    (0..8).map(|_| ALPHABET[(next_u64() % ALPHABET.len() as u64) as usize] as char).collect()
}

/// `getUpdatedTimestamp`: milliseconds since the epoch.
pub(crate) fn now_ms() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_millis() as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_look_like_nanoids_and_differ() {
        let a = random_id();
        let b = random_id();
        assert_eq!(a.len(), 21);
        assert_ne!(a, b);
        assert!(a.bytes().all(|c| NANOID_ALPHABET.contains(&c)));
        assert_eq!(random_short_id().len(), 8);
    }

    #[test]
    fn integers_fit_in_31_bits() {
        for _ in 0..1000 {
            let n = random_integer();
            assert!((0.0..2147483648.0).contains(&n) && n.fract() == 0.0);
        }
    }
}
