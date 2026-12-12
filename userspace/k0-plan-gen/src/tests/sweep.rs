use super::{ALL, EXAMPLE, GOLDEN_VAULT, feats};
use crate::{COMBOS, MAX_INPUT, generate};

const SEED: u64 = 0x6b30_706c_616e_6765;
const MUTATIONS: usize = 20_000;
const INSERTS: &[u8] = b"[]=\"#,._-x0 \t\n";

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

// 깨진 UTF-8은 대체 문자로 바꿔 넘김, 생성기는 &str만 받음
fn check(bytes: &[u8], bits: u8) -> bool {
    let src = String::from_utf8_lossy(bytes);
    let a = generate(&src, feats(bits));
    let b = generate(&src, feats(bits));
    assert_eq!(a, b, "not deterministic for {src:?}");
    match a {
        Ok(text) => {
            assert!(text.len() <= MAX_INPUT);
            // vault 기능이 꺼진 빌드에서 받아들인 표에는 볼트 서비스가 없음
            assert!(bits & 1 != 0 || !text.contains("k0_plan::Role::Vault"), "{src:?}");
            true
        }
        Err(d) => {
            assert!(!d.is_empty() && d.len() <= MAX_INPUT);
            assert!(d.iter().all(|x| !x.message.contains('\n')));
            false
        }
    }
}

fn mutate(rng: &mut Rng, src: &[u8]) -> Vec<u8> {
    let mut b = src.to_vec();
    match rng.below(5) {
        0 => {
            let i = rng.below(b.len());
            b[i] ^= 1 << rng.below(8);
        }
        1 => {
            b.remove(rng.below(b.len()));
        }
        op @ (2 | 3) => {
            let lines: Vec<&[u8]> = src.split_inclusive(|&c| c == b'\n').collect();
            let k = rng.below(lines.len());
            b.clear();
            for (j, l) in lines.iter().enumerate() {
                if j != k || op == 2 {
                    b.extend_from_slice(l);
                }
                if j == k && op == 2 {
                    b.extend_from_slice(l);
                }
            }
        }
        _ => {
            let i = rng.below(b.len() + 1);
            b.insert(i, INSERTS[rng.below(INSERTS.len())]);
        }
    }
    b
}

#[test]
fn mutations_never_panic_and_are_deterministic() {
    let mut rng = Rng(SEED);
    let mut accepted = 0;
    for _ in 0..MUTATIONS {
        let m = mutate(&mut rng, EXAMPLE.as_bytes());
        let bits = COMBOS[rng.below(COMBOS.len())];
        if check(&m, bits) {
            accepted += 1;
        }
    }
    assert!(accepted > 0 && accepted < MUTATIONS, "accepted {accepted}");
    assert_eq!(generate(EXAMPLE, ALL).unwrap(), GOLDEN_VAULT);
}

#[test]
fn every_prefix_truncation() {
    let b = EXAMPLE.as_bytes();
    for n in 0..=b.len() {
        check(&b[..n], 15);
    }
    assert!(check(b, 15));
}
