//! Test helpers: a tiny deterministic mutation fuzzer for the parsers (no panics allowed).
#![cfg(test)]

/// Run `f` over `rounds` pseudo-random mutations of `seed` (xorshift, fixed seed).
pub fn mutate(seed: &str, rounds: usize, f: impl Fn(&str)) {
    let mut s: u64 = 0x9e37_79b9_7f4a_7c15;
    let mut next = move || {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        s
    };
    let alphabet: Vec<char> = "{}[]():,'\"#\n\t -_%$@!|>&*~=\\\u{e9}\u{1f600}0aZ"
        .chars()
        .collect();
    for _ in 0..rounds {
        let mut chars: Vec<char> = seed.chars().collect();
        for _ in 0..(1 + next() % 6) {
            if chars.is_empty() {
                break;
            }
            let i = (next() as usize) % chars.len();
            match next() % 5 {
                0 => {
                    chars.remove(i);
                }
                1 => chars.insert(i, alphabet[(next() as usize) % alphabet.len()]),
                2 => {
                    let j = (next() as usize) % chars.len();
                    chars.swap(i, j);
                }
                3 => {
                    let end = (i + (next() as usize) % 8).min(chars.len());
                    let dup: Vec<char> = chars[i..end].to_vec();
                    for (k, c) in dup.into_iter().enumerate() {
                        chars.insert(i + k, c);
                    }
                }
                _ => chars.truncate(i.max(1)),
            }
        }
        f(&chars.into_iter().collect::<String>());
    }
}
