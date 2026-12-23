//! Programs approved ahead of time by path and SHA-256, for runs where nobody
//! can answer the question "may this program run?".

use serde::{Deserialize, Serialize};
use std::io::Read;
use std::path::Path;

/// A program approved by its contents.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Approved {
    pub path: String,
    /// 64 hexadecimal digits.
    pub sha256: String,
}

impl Approved {
    /// `path=sha256`, as `--trust` takes it.
    pub fn parse(text: &str) -> Result<Approved, String> {
        let bad = || format!("--trust wants <program>=<sha256>, not '{text}'");
        let (path, hash) = text.rsplit_once('=').ok_or_else(bad)?;
        let hash = hash.trim();
        if path.trim().is_empty()
            || hash.len() != 64
            || !hash.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err(bad());
        }
        let path = std::path::absolute(path.trim()).map_err(|e| format!("{path}: {e}"))?;
        Ok(Approved {
            path: path.display().to_string(),
            sha256: hash.to_ascii_lowercase(),
        })
    }
}

/// Whether the file at `path` is one of the approved ones, contents and all.
pub fn is_approved(list: &[Approved], path: &Path) -> bool {
    let name = path.display().to_string().to_lowercase();
    let mut matching = list
        .iter()
        .filter(|a| a.path.to_lowercase() == name)
        .peekable();
    if matching.peek().is_none() {
        return false;
    }
    let Ok(hash) = sha256_file(path) else {
        return false;
    };
    matching.any(|a| a.sha256.eq_ignore_ascii_case(&hash))
}

/// The refusal a script or an unattended run gets for a program nobody allowed.
pub fn refusal(path: &Path) -> String {
    let hash = sha256_file(path).unwrap_or_else(|_| "<sha256>".into());
    format!(
        "{p} has not been allowed to run. Run it once from the window and confirm it, name its \
         folder with --solvers, or approve exactly this file with --trust \"{p}={hash}\" (setting \
         analysis.approved).",
        p = path.display()
    )
}

pub fn sha256_file(path: &Path) -> std::io::Result<String> {
    let mut file = std::fs::File::open(path)?;
    let mut hash = Sha256::new();
    let mut buffer = vec![0u8; 1 << 16];
    loop {
        let n = file.read(&mut buffer)?;
        if n == 0 {
            return Ok(hash.finish());
        }
        hash.update(&buffer[..n]);
    }
}

/// SHA-256 as in FIPS 180-4.
struct Sha256 {
    state: [u32; 8],
    block: [u8; 64],
    held: usize,
    length: u64,
}

const K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

impl Sha256 {
    fn new() -> Sha256 {
        Sha256 {
            state: [
                0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
                0x5be0cd19,
            ],
            block: [0; 64],
            held: 0,
            length: 0,
        }
    }

    fn update(&mut self, data: &[u8]) {
        self.length = self.length.wrapping_add(data.len() as u64);
        for &byte in data {
            self.block[self.held] = byte;
            self.held += 1;
            if self.held == 64 {
                self.compress();
                self.held = 0;
            }
        }
    }

    fn compress(&mut self) {
        let mut w = [0u32; 64];
        for (i, c) in self.block.as_chunks::<4>().0.iter().enumerate() {
            w[i] = u32::from_be_bytes([c[0], c[1], c[2], c[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = self.state;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ (!e & g);
            let t1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (s, v) in self.state.iter_mut().zip([a, b, c, d, e, f, g, h]) {
            *s = s.wrapping_add(v);
        }
    }

    fn finish(mut self) -> String {
        let bits = self.length.wrapping_mul(8);
        self.update(&[0x80]);
        while self.held != 56 {
            self.update(&[0]);
        }
        self.update(&bits.to_be_bytes());
        self.state.iter().map(|w| format!("{w:08x}")).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(data: &[u8]) -> String {
        let mut h = Sha256::new();
        h.update(data);
        h.finish()
    }

    #[test]
    fn published_vectors() {
        assert_eq!(
            of(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            of(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            of(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
    }

    #[test]
    fn approval_is_of_the_contents() {
        let dir = std::env::temp_dir().join(format!("sf-approve-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("program.exe");
        std::fs::write(&file, b"abc").unwrap();
        let text = format!(
            "{}=ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
            file.display()
        );
        let list = vec![Approved::parse(&text).unwrap()];
        assert!(is_approved(&list, &file));
        assert!(refusal(&file).contains("--trust"));
        std::fs::write(&file, b"abd").unwrap();
        assert!(!is_approved(&list, &file));
        assert!(Approved::parse("x.exe=123").is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
