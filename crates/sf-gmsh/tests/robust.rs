//! Mutation test: whatever is done to a mesh file, the reader returns a mesh or
//! an error with a line number, and never panics or accepts a non-number.

use std::panic::{catch_unwind, AssertUnwindSafe};

use sf_gmsh::{read_msh, Error};

const BAD: [&str; 14] = [
    "NaN",
    "inf",
    "-1",
    "0",
    "4294967296",
    "99999999999999999999",
    "1.0E+999",
    "abc",
    "é€",
    "",
    "1e300",
    "18446744073709551615",
    "-9223372036854775808",
    "$EndNodes",
];

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n.max(1) as u64) as usize
    }
}

fn base() -> Vec<String> {
    let v41 = "$MeshFormat\n4.1 0 8\n$EndMeshFormat\n$Entities\n1 1 1 1\n1 0 0 0 1 5\n\
1 0 0 0 1 0 0 1 3 2 1 -2\n4 0 0 0 1 1 0 1 7 1 1\n1 0 0 0 1 1 1 1 9 1 4\n$EndEntities\n$Nodes\n\
2 4 1 4\n0 1 0 1\n1\n0 0 0\n3 1 0 3\n2\n3\n4\n1 0 0\n0 1 0\n0 0 1\n$EndNodes\n$Elements\n\
3 3 1 3\n1 1 1 1\n1 1 2\n2 4 2 1\n2 1 2 3\n3 1 4 1\n3 1 2 3 4\n$EndElements\n";
    let v22 = "$MeshFormat\n2.2 0 8\n$EndMeshFormat\n$Nodes\n4\n1 0 0 0\n2 1 0 0\n3 0 1 0\n\
4 0 0 1\n$EndNodes\n$Elements\n3\n1 1 2 3 1 1 2\n2 2 2 7 4 1 2 3\n3 4 2 9 1 1 2 3 4\n\
$EndElements\n";
    vec![v41.to_string(), v22.to_string()]
}

#[test]
fn mutated_meshes_never_panic() {
    let mut cases: Vec<String> = Vec::new();
    for text in base() {
        assert!(read_msh(&text).is_ok(), "the base file must read");
        let mut rng = Rng(0x2545_F491_4F6C_DD1D);
        let lines: Vec<String> = text.lines().map(str::to_string).collect();
        for cut in 0..text.len() {
            cases.push(text.get(..cut).unwrap_or_default().to_string());
        }
        for i in 0..lines.len() {
            let mut fewer = lines.clone();
            fewer.remove(i);
            cases.push(fewer.join("\n"));
            let mut twice = lines.clone();
            twice.insert(i, lines[i].clone());
            cases.push(twice.join("\n"));
            let words: Vec<&str> = lines[i].split_whitespace().collect();
            for w in 0..words.len() {
                for bad in BAD {
                    let mut changed = words.clone();
                    changed[w] = bad;
                    let mut l = lines.clone();
                    l[i] = changed.join(" ");
                    cases.push(l.join("\n"));
                }
            }
        }
        for _ in 0..3000 {
            let mut l = lines.clone();
            for _ in 0..=rng.below(4) {
                let (a, b) = (rng.below(l.len()), rng.below(l.len()));
                match rng.below(3) {
                    0 => l.swap(a, b),
                    1 => {
                        let line = l[a].clone();
                        l.insert(b, line);
                    }
                    _ => l[a] = format!("{} {}", l[a], BAD[rng.below(BAD.len())]),
                }
            }
            cases.push(l.join("\n"));
        }
    }
    println!("sf-gmsh: {} mutated inputs", cases.len());
    for (k, text) in cases.iter().enumerate() {
        let outcome = catch_unwind(AssertUnwindSafe(|| read_msh(text)));
        match outcome {
            Ok(Ok(m)) => assert!(
                m.nodes.values().flatten().all(|v| v.is_finite()),
                "case {k}: a non-number was accepted"
            ),
            Ok(Err(Error::Parse { line, .. })) => assert!(line > 0, "case {k}"),
            Ok(Err(e)) => panic!("case {k}: error without a line: {e}"),
            Err(_) => panic!("case {k} panicked:\n{text}"),
        }
    }
}
