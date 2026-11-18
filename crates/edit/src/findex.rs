//! Fractional indices (`index` of elements), a port of the `fractional-indexing` package
//! (`generateKeyBetween`, base 62) that Excalidraw 0.18 uses for z-order.

const DIGITS: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";

fn digit_index(c: u8) -> usize {
    DIGITS.iter().position(|&d| d == c).unwrap_or(0)
}

fn midpoint(a: &str, b: Option<&str>) -> String {
    let (a, b) = (a.as_bytes(), b.map(str::as_bytes));
    if let Some(b) = b {
        // Remove the longest common prefix, padding `a` with zeros as we go.
        let mut n = 0;
        while *a.get(n).unwrap_or(&DIGITS[0]) == *b.get(n).unwrap_or(&0) && n < b.len() {
            n += 1;
        }
        if n > 0 {
            let rest = midpoint(std::str::from_utf8(a.get(n..).unwrap_or_default()).unwrap_or(""), {
                Some(std::str::from_utf8(&b[n..]).unwrap_or(""))
            });
            return format!("{}{rest}", std::str::from_utf8(&b[..n]).unwrap_or(""));
        }
    }
    let digit_a = a.first().map_or(0, |&c| digit_index(c));
    let digit_b = b.and_then(|b| b.first()).map_or(DIGITS.len(), |&c| digit_index(c));
    if digit_b - digit_a > 1 {
        let mid = (0.5 * (digit_a + digit_b) as f64).round() as usize;
        (DIGITS[mid] as char).to_string()
    } else if let Some(b) = b.filter(|b| b.len() > 1) {
        (b[0] as char).to_string()
    } else {
        let tail = a.get(1..).map(|t| std::str::from_utf8(t).unwrap_or("")).unwrap_or("");
        format!("{}{}", DIGITS[digit_a] as char, midpoint(tail, None))
    }
}

fn integer_length(head: u8) -> Option<usize> {
    match head {
        b'a'..=b'z' => Some((head - b'a') as usize + 2),
        b'A'..=b'Z' => Some((b'Z' - head) as usize + 2),
        _ => None,
    }
}

fn integer_part(key: &str) -> Option<&str> {
    let len = integer_length(*key.as_bytes().first()?)?;
    key.get(..len)
}

fn valid_key(key: &str) -> bool {
    let Some(i) = integer_part(key) else { return false };
    key != format!("A{}", "0".repeat(26)) && !key[i.len()..].ends_with('0')
}

fn increment_integer(x: &str) -> Option<String> {
    let mut bytes = x.as_bytes().to_vec();
    let head = bytes[0];
    let mut carry = true;
    let mut i = bytes.len() - 1;
    while carry && i >= 1 {
        let d = digit_index(bytes[i]) + 1;
        if d == DIGITS.len() {
            bytes[i] = DIGITS[0];
        } else {
            bytes[i] = DIGITS[d];
            carry = false;
        }
        i -= 1;
    }
    if carry {
        if head == b'Z' {
            return Some(format!("a{}", DIGITS[0] as char));
        }
        if head == b'z' {
            return None;
        }
        let h = head + 1;
        let mut digs = bytes[1..].to_vec();
        if h > b'a' {
            digs.push(DIGITS[0]);
        } else {
            digs.pop();
        }
        let mut out = vec![h];
        out.extend(digs);
        String::from_utf8(out).ok()
    } else {
        String::from_utf8(bytes).ok()
    }
}

fn decrement_integer(x: &str) -> Option<String> {
    let mut bytes = x.as_bytes().to_vec();
    let head = bytes[0];
    let mut borrow = true;
    let mut i = bytes.len() - 1;
    while borrow && i >= 1 {
        let d = digit_index(bytes[i]) as isize - 1;
        if d == -1 {
            bytes[i] = DIGITS[DIGITS.len() - 1];
        } else {
            bytes[i] = DIGITS[d as usize];
            borrow = false;
        }
        i -= 1;
    }
    if borrow {
        if head == b'a' {
            return Some(format!("Z{}", DIGITS[DIGITS.len() - 1] as char));
        }
        if head == b'A' {
            return None;
        }
        let h = head - 1;
        let mut digs = bytes[1..].to_vec();
        if h < b'Z' {
            digs.push(DIGITS[DIGITS.len() - 1]);
        } else {
            digs.pop();
        }
        let mut out = vec![h];
        out.extend(digs);
        String::from_utf8(out).ok()
    } else {
        String::from_utf8(bytes).ok()
    }
}

/// `generateKeyBetween(a, b)`: a key strictly between `a` and `b` (either may be absent), or
/// `None` if the inputs are not valid ordered keys.
pub fn generate_key_between(a: Option<&str>, b: Option<&str>) -> Option<String> {
    if a.is_some_and(|a| !valid_key(a)) || b.is_some_and(|b| !valid_key(b)) {
        return None;
    }
    if let (Some(a), Some(b)) = (a, b)
        && a >= b
    {
        return None;
    }
    match (a, b) {
        (None, None) => Some(format!("a{}", DIGITS[0] as char)),
        (None, Some(b)) => {
            let ib = integer_part(b)?;
            let fb = &b[ib.len()..];
            if ib == format!("A{}", "0".repeat(26)) {
                return Some(format!("{ib}{}", midpoint("", Some(fb))));
            }
            if ib < b {
                return Some(ib.to_string());
            }
            decrement_integer(ib)
        }
        (Some(a), None) => {
            let ia = integer_part(a)?;
            let fa = &a[ia.len()..];
            Some(increment_integer(ia).unwrap_or_else(|| format!("{ia}{}", midpoint(fa, None))))
        }
        (Some(a), Some(b)) => {
            let ia = integer_part(a)?;
            let fa = &a[ia.len()..];
            let ib = integer_part(b)?;
            let fb = &b[ib.len()..];
            if ia == ib {
                return Some(format!("{ia}{}", midpoint(fa, Some(fb))));
            }
            let i = increment_integer(ia)?;
            if i.as_str() < b { Some(i) } else { Some(format!("{ia}{}", midpoint(fa, None))) }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Values from the `fractional-indexing` README / test-suite (base 62).
    #[test]
    fn matches_the_library() {
        assert_eq!(generate_key_between(None, None).unwrap(), "a0");
        assert_eq!(generate_key_between(Some("a0"), None).unwrap(), "a1");
        assert_eq!(generate_key_between(Some("a1"), None).unwrap(), "a2");
        assert_eq!(generate_key_between(None, Some("a0")).unwrap(), "Zz");
        assert_eq!(generate_key_between(None, Some("Zz")).unwrap(), "Zy");
        assert_eq!(generate_key_between(Some("a0"), Some("a1")).unwrap(), "a0V");
        assert_eq!(generate_key_between(Some("a1"), Some("a2")).unwrap(), "a1V");
        assert_eq!(generate_key_between(Some("a0V"), Some("a1")).unwrap(), "a0l");
        assert_eq!(generate_key_between(Some("Zz"), Some("a0")).unwrap(), "ZzV");
        assert_eq!(generate_key_between(Some("Zz"), None).unwrap(), "a0");
        assert_eq!(
            generate_key_between(Some("zzzzzzzzzzzzzzzzzzzzzzzzzzy"), None).unwrap(),
            "zzzzzzzzzzzzzzzzzzzzzzzzzzz"
        );
        assert_eq!(generate_key_between(Some("a1"), Some("a0")), None);
    }

    /// 2400 calls recorded from the real `fractional-indexing` 3.2.0 (see `tools/reference`).
    #[test]
    fn matches_the_real_package_on_random_insertions() {
        #[derive(serde::Deserialize)]
        struct Call {
            a: Option<String>,
            b: Option<String>,
            key: String,
        }
        let calls: Vec<Call> = serde_json::from_str(include_str!("../tests/data/fractional_index.json")).unwrap();
        assert_eq!(calls.len(), 2400);
        for c in calls {
            assert_eq!(
                generate_key_between(c.a.as_deref(), c.b.as_deref()).as_deref(),
                Some(c.key.as_str()),
                "{:?} {:?}",
                c.a,
                c.b
            );
        }
    }

    #[test]
    fn keys_stay_ordered() {
        let mut keys = vec![generate_key_between(None, None).unwrap()];
        for _ in 0..200 {
            let next = generate_key_between(keys.last().map(String::as_str), None).unwrap();
            assert!(next.as_str() > keys.last().unwrap().as_str());
            keys.push(next);
        }
        let mid = generate_key_between(Some(&keys[10]), Some(&keys[11])).unwrap();
        assert!(keys[10] < mid && mid < keys[11]);
    }
}
