use super::*;

use std::collections::{BTreeMap, BTreeSet};

const G: u64 = 4096;
/// 첫 untyped가 들어가는 슬롯
const UT: usize = boot_slot::FIRST_DYNAMIC as usize;

const BOOT: BootObjects = BootObjects {
    tcb: 0x7000_0000,
    addr_space_root: 0x7000_1000,
    addr_space_asid: 1,
    cnode: 0x7000_2000,
    console_rights: rights::R | rights::W,
};

fn r(base: u64, size: u64) -> PhysRegion {
    PhysRegion { base, size }
}

/// 테스트 동안 주소가 고정된 슬롯 배열(해제하지 않음)
fn node(n: usize) -> *mut Slot {
    let v: Vec<Slot> = (0..n).map(|_| Slot::EMPTY).collect();
    Box::into_raw(v.into_boxed_slice()) as *mut Slot
}

fn cref(base: *mut Slot, n: usize) -> CNodeRef {
    unsafe { CNodeRef::new(base, n) }
}

fn get(base: *mut Slot, i: usize) -> Option<Entry> {
    unsafe { read(base.add(i)) }.expect("slot decodes")
}

fn cap_at(base: *mut Slot, i: usize) -> Cap {
    get(base, i).expect("slot is filled").cap
}

fn filled_n(n: usize, memory: &[PhysRegion], reserved: &[PhysRegion]) -> (*mut Slot, u64) {
    let base = node(n);
    let next = unsafe { bootstrap(&cref(base, n), &BOOT, memory, reserved) }.expect("bootstrap");
    (base, next)
}

fn filled(memory: &[PhysRegion], reserved: &[PhysRegion]) -> (*mut Slot, u64) {
    filled_n(64, memory, reserved)
}

fn untypeds(base: *mut Slot, n: usize) -> Vec<(u64, u64, u64)> {
    (1..n)
        .filter_map(|i| match get(base, i) {
            Some(Entry {
                cap: Cap::Untyped { base, size, used },
                ..
            }) => Some((base, size, used)),
            _ => None,
        })
        .collect()
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

/// 제거 순서만 기록하는 단순한 환경
#[derive(Default)]
struct Log {
    removed: Vec<(Cap, bool, bool)>,
    containers: BTreeMap<u64, (*mut Slot, usize)>,
}

impl Env for Log {
    fn removed(&mut self, r: &Removed) {
        assert!(unsafe { read(r.slot) }.unwrap().is_none(), "slot is emptied before the hook");
        self.removed.push((r.cap, r.original, r.bound));
    }

    fn container(&mut self, cap: &Cap) -> Option<(*mut Slot, usize)> {
        match cap {
            Cap::CNode { base, .. } | Cap::Tcb { base } => self.containers.remove(base),
            _ => None,
        }
    }
}

fn ok_prep(pa: u64) -> Option<u64> {
    // 커널의 등록부처럼 루트가 놓인 그래뉼의 번호를 줌(0은 유효한 번호가 아님)
    Some(pa / G)
}

#[test]
fn slot_is_64_bytes_and_zero_is_empty() {
    assert_eq!(size_of::<Slot>(), 64);
    let n = node(4);
    for i in 0..4 {
        assert_eq!(get(n, i), None);
    }
}

#[test]
fn every_kind_round_trips_through_the_raw_words() {
    let map = Some(Mapping {
        asid: 255,
        generation: u64::MAX,
        va: 0x0000_FFFF_FFFF_F000,
        level: 3,
    });
    let caps = [
        Cap::Untyped {
            base: 0x1801,
            size: u64::MAX - 0x1801,
            used: 77,
        },
        Cap::Frame {
            base: 0x4000_1000,
            rights: rights::R | rights::X,
            map,
        },
        Cap::Frame {
            base: 0x0000_FFFF_FFFF_F000,
            rights: rights::R,
            map: None,
        },
        Cap::PageTable {
            base: 0x4000_2000,
            map,
        },
        Cap::PageTable {
            base: 0x4000_2000,
            map: None,
        },
        Cap::Tcb { base: 0x4000_3000 },
        Cap::Endpoint {
            base: 0x4000_4000,
            rights: rights::W,
            badge: u64::MAX,
        },
        Cap::CNode {
            base: 0x4000_5000,
            slots: 256,
        },
        Cap::AddrSpace {
            root_pa: 0x4000_6000,
            asid: 200,
        },
        Cap::Console { rights: rights::W },
        Cap::Console {
            rights: rights::R | rights::W,
        },
    ];
    for cap in caps {
        for flags in [0, FLAG_ORIGINAL, FLAG_BOUND, FLAG_ORIGINAL | FLAG_BOUND] {
            let mut w = encode(&cap);
            w[0] |= flags;
            let e = decode(&w).unwrap().unwrap();
            assert_eq!(e.cap, cap);
            assert_eq!(e.original, flags & FLAG_ORIGINAL != 0);
            assert_eq!(e.bound, flags & FLAG_BOUND != 0);
        }
    }
}

#[test]
fn malformed_words_are_rejected_not_interpreted() {
    let bad: [[u64; 4]; 14] = [
        [0, 1, 0, 0],
        [0, 0, 0, 9],
        [10, 0, 0, 0],
        [15, 0, 0, 0],
        [KIND_TCB | 1 << 11, 0, 0, 0],
        [KIND_TCB | 1 << 48, 0, 0, 0],
        [KIND_TCB | 0x1000, 5, 0, 0],
        [KIND_UNTYPED, 0, 0, 0x1000],
        [KIND_UNTYPED, 0x1000, 0x1001, 0x1000],
        [KIND_UNTYPED, 2, 0, u64::MAX],
        [KIND_FRAME | 0x1000, 0, 0, 0],
        [KIND_FRAME | 0x1000 | 1 << RIGHTS_SHIFT, 0x2000, 0, 0],
        [KIND_ENDPOINT | 0x1000 | (rights::X as u64) << RIGHTS_SHIFT, 0, 0, 0],
        [KIND_CONSOLE | 0x1000, 0, 0, 0],
    ];
    for w in bad {
        assert_eq!(decode(&w), Err(CapError::Corrupt), "{w:x?}");
    }
    // 주소 공간 번호는 그래뉼 번호라서 0과, 슬롯이 담을 수 있는 PA 밖의 값은
    // 나올 수 없음
    for asid in [0, (BASE_MASK >> 12) + 1, u64::MAX] {
        let mapped_bad_asid = [
            KIND_FRAME | 0x1000 | 1 << RIGHTS_SHIFT | FLAG_MAPPED,
            0x2000,
            asid,
            0,
        ];
        assert_eq!(decode(&mapped_bad_asid), Err(CapError::Corrupt), "{asid:#x}");
        let aspace_bad_asid = [KIND_ADDR_SPACE | 0x1000, asid, 0, 0];
        assert_eq!(decode(&aspace_bad_asid), Err(CapError::Corrupt), "{asid:#x}");
    }
}

#[test]
fn address_space_numbers_wider_than_16_bits_round_trip() {
    for asid in [1, 0xFFFF, 0x1_0000, 0x4_0000, BASE_MASK >> 12] {
        let m = Mapping {
            asid,
            generation: u64::MAX,
            va: 0x7000_0000,
            level: 3,
        };
        let frame = Cap::Frame {
            base: 0x1000,
            rights: rights::R,
            map: Some(m),
        };
        assert_eq!(decode(&encode(&frame)).unwrap().unwrap().cap, frame);
        let aspace = Cap::AddrSpace {
            root_pa: 0x1000,
            asid,
        };
        assert_eq!(decode(&encode(&aspace)).unwrap().unwrap().cap, aspace);
    }
}

#[test]
fn an_empty_slot_that_is_still_linked_is_corrupt() {
    let n = node(2);
    unsafe {
        (*n.add(1)).depth = 1;
        assert_eq!(read(n.add(1)), Err(CapError::Corrupt));
    }
}

#[test]
fn fixed_slots_come_first() {
    let (c, next) = filled(&[r(0x4000_0000, 0x10_0000)], &[]);
    assert_eq!(get(c, 0), None);
    assert_eq!(cap_at(c, 1), Cap::Tcb { base: BOOT.tcb });
    assert_eq!(
        cap_at(c, 2),
        Cap::AddrSpace {
            root_pa: BOOT.addr_space_root,
            asid: 1
        }
    );
    assert_eq!(
        cap_at(c, 3),
        Cap::Console {
            rights: rights::R | rights::W
        }
    );
    assert_eq!(
        cap_at(c, 4),
        Cap::CNode {
            base: BOOT.cnode,
            slots: 64
        }
    );
    assert_eq!(cap_at(c, 5), Cap::PartCtl);
    assert_eq!(untypeds(c, 64), vec![(0x4000_0000, 0x10_0000, 0)]);
    assert_eq!(next, 7);
    for i in 1..7 {
        let e = get(c, i).unwrap();
        assert!(e.original && !e.bound);
        unsafe {
            assert!(!has_descendants(c.add(i)));
            assert_eq!(((*c.add(i)).prev, (*c.add(i)).next, (*c.add(i)).depth), (0, 0, 0));
        }
    }
}

#[test]
fn reserved_region_splits_memory() {
    let (c, _) = filled(&[r(0x1000, 0x9000)], &[r(0x4000, 0x2000)]);
    assert_eq!(untypeds(c, 64), vec![(0x1000, 0x3000, 0), (0x6000, 0x4000, 0)]);
}

#[test]
fn reserved_edges_and_full_cover() {
    let u = |m: &[PhysRegion], x: &[PhysRegion]| untypeds(filled(m, x).0, 64);
    assert_eq!(u(&[r(0x1000, 0x4000)], &[r(0x1000, 0x1000)]), vec![(0x2000, 0x3000, 0)]);
    assert_eq!(u(&[r(0x1000, 0x4000)], &[r(0x4000, 0x1000)]), vec![(0x1000, 0x3000, 0)]);
    assert_eq!(u(&[r(0x1000, 0x4000)], &[r(0x0, 0x9000)]), vec![]);
}

#[test]
fn reserved_straddling_region_start_is_clipped() {
    let (c, _) = filled(&[r(0x4000, 0x4000)], &[r(0x2000, 0x3000)]);
    assert_eq!(untypeds(c, 64), vec![(0x5000, 0x3000, 0)]);
}

#[test]
fn reserved_order_and_overlap_do_not_matter() {
    let mem = [r(0x0, 0x10000)];
    let a = untypeds(filled(&mem, &[r(0x8000, 0x1000), r(0x2000, 0x2000), r(0x3000, 0x2000)]).0, 64);
    let b = untypeds(filled(&mem, &[r(0x2000, 0x3000), r(0x8000, 0x1000)]).0, 64);
    assert_eq!(a, b);
    assert_eq!(a, vec![(0x0, 0x2000, 0), (0x5000, 0x3000, 0), (0x9000, 0x7000, 0)]);
}

#[test]
fn reserved_outside_memory_is_ignored() {
    let (c, _) = filled(&[r(0x10000, 0x1000)], &[r(0x0, 0x1000), r(0x20000, 0x1000)]);
    assert_eq!(untypeds(c, 64), vec![(0x10000, 0x1000, 0)]);
}

#[test]
fn whole_granules_of_a_region() {
    for g in [0x1000u64, 0x4000] {
        // 그래뉼에 맞는 구간은 그대로, 걸친 구간은 안쪽의 온전한 그래뉼만
        assert_eq!(r(4 * g, 3 * g).whole(g), Some((4 * g, 7 * g)));
        assert_eq!(r(4 * g + 8, 3 * g).whole(g), Some((5 * g, 7 * g)));
        assert_eq!(r(4 * g + 8, 2 * g - 8).whole(g), Some((5 * g, 6 * g)));
        // 온전한 그래뉼이 없는 구간: 그래뉼보다 작거나, 두 그래뉼에 걸쳐 있거나
        assert_eq!(r(4 * g, g - 1).whole(g), None);
        assert_eq!(r(4 * g + 1, g).whole(g), None);
        assert_eq!(r(4 * g + g / 2, g + g / 2 - 1).whole(g), None);
        assert_eq!(r(4 * g, 0).whole(g), None);
        // 주소 범위의 맨 끝: 올림이 넘치거나 끝 주소가 넘치면 없는 것으로 다룸
        assert_eq!(r(u64::MAX - 0xFF, 0x80).whole(g), None);
        assert_eq!(r(u64::MAX - 0xFF, 0x1000).whole(g), None);
        assert_eq!(r(u64::MAX - 2 * g + 1, 2 * g).whole(g), None);
        assert_eq!(r(u64::MAX - 2 * g + 1, 2 * g - 1).whole(g), Some((u64::MAX - 2 * g + 1, u64::MAX - g + 1)));
    }
}

#[test]
fn bad_regions_are_rejected() {
    let cases: [(&[PhysRegion], &[PhysRegion]); 6] = [
        (&[r(0x1000, 0)], &[]),
        (&[r(u64::MAX - 0xFFF, 0x1000)], &[]),
        (&[r(0x0, 0x2000), r(0x1000, 0x2000)], &[]),
        (&[r(0x1000, 0x1000), r(0x0, 0x10000)], &[]),
        (&[r(0x0, 0x2000)], &[r(0x1000, 0)]),
        (&[r(0x0, 0x2000)], &[r(u64::MAX - 0xFFF, 0x1000)]),
    ];
    for (memory, reserved) in cases {
        let c = node(64);
        assert_eq!(
            unsafe { bootstrap(&cref(c, 64), &BOOT, memory, reserved) },
            Err(CapError::BadRegion)
        );
        for i in 0..64 {
            assert_eq!(get(c, i), None, "a rejected map must not leave caps behind");
        }
    }
}

#[test]
fn adjacent_memory_regions_are_accepted() {
    let (c, _) = filled(&[r(0x0, 0x1000), r(0x1000, 0x1000)], &[]);
    assert_eq!(untypeds(c, 64), vec![(0x0, 0x1000, 0), (0x1000, 0x1000, 0)]);
}

#[test]
fn too_many_untypeds_run_out_of_slots() {
    let holes: Vec<PhysRegion> = (0..40).map(|i| r(i * 2 * G + G, G)).collect();
    let c = node(32);
    assert_eq!(
        unsafe { bootstrap(&cref(c, 32), &BOOT, &[r(0, 80 * G)], &holes) },
        Err(CapError::OutOfSlots)
    );
}

#[test]
fn a_cnode_too_small_for_the_fixed_slots_is_rejected() {
    let c = node(4);
    assert_eq!(
        unsafe { bootstrap(&cref(c, 4), &BOOT, &[r(0, G)], &[]) },
        Err(CapError::OutOfSlots)
    );
}

#[test]
fn untypeds_cover_exactly_memory_minus_reserved() {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    for _ in 0..2000 {
        let mut memory = Vec::new();
        let mut cursor = rng.below(16);
        for _ in 0..1 + rng.below(3) {
            let size = 1 + rng.below(64);
            memory.push(r(cursor, size));
            cursor += size + rng.below(16);
        }
        let reserved: Vec<PhysRegion> = (0..rng.below(6))
            .map(|_| r(rng.below(cursor + 8), 1 + rng.below(24)))
            .collect();

        let c = node(32);
        match unsafe { bootstrap(&cref(c, 32), &BOOT, &memory, &reserved) } {
            Ok(_) => {}
            Err(CapError::OutOfSlots) => continue,
            Err(e) => panic!("unexpected {e:?} for {memory:?} {reserved:?}"),
        }
        let u = untypeds(c, 32);
        for p in 0..cursor + 32 {
            let in_mem = memory.iter().any(|m| p >= m.base && p < m.end());
            let in_rsv = reserved.iter().any(|x| p >= x.base && p < x.end());
            let hits = u.iter().filter(|&&(b, s, _)| p >= b && p < b + s).count();
            assert_eq!(hits, usize::from(in_mem && !in_rsv), "point {p} in {memory:?} {reserved:?} -> {u:?}");
        }
        assert!(u.iter().all(|&(_, s, used)| s > 0 && used == 0));
    }
}

#[test]
fn slot_lookup_rejects_null_and_out_of_range() {
    let c = cref(node(8), 8);
    assert!(c.slot(0).is_none());
    assert!(c.slot(8).is_none());
    assert!(c.slot(u64::MAX).is_none());
    assert!(c.slot(1).is_some());
    assert!(c.slot(7).is_some());
    assert_eq!(c.len(), 8);
}

#[test]
fn retype_carves_aligned_objects_in_order() {
    let (c, next) = filled(&[r(0x4000_0000, 8 * G)], &[]);
    let ut = unsafe { c.add(UT) };
    let mut seen = Vec::new();
    let kinds = [
        ObjKind::Frame,
        ObjKind::PageTable,
        ObjKind::Tcb,
        ObjKind::Endpoint,
        ObjKind::CNode,
        ObjKind::AddrSpace,
    ];
    for (i, kind) in kinds.into_iter().enumerate() {
        let dest = next as usize + i;
        unsafe {
            retype(ut, c.add(dest), kind, G, |pa| {
                seen.push(pa);
                Some(42)
            })
        }
        .expect("retype");
        let pa = *seen.last().unwrap();
        let e = get(c, dest).unwrap();
        assert!(e.original && !e.bound);
        let want = match kind {
            ObjKind::Frame => Cap::Frame {
                base: pa,
                rights: rights::R | rights::W,
                map: None,
            },
            ObjKind::PageTable => Cap::PageTable { base: pa, map: None },
            ObjKind::Tcb => Cap::Tcb { base: pa },
            ObjKind::Endpoint => Cap::Endpoint {
                base: pa,
                rights: rights::R | rights::W,
                badge: 0,
            },
            ObjKind::CNode => Cap::CNode { base: pa, slots: 64 },
            ObjKind::AddrSpace => Cap::AddrSpace {
                root_pa: pa,
                asid: 42,
            },
        };
        assert_eq!(e.cap, want);
    }
    assert_eq!(
        seen,
        (0..6).map(|i| 0x4000_0000 + i * G).collect::<Vec<_>>()
    );
    assert_eq!(untypeds(c, 64), vec![(0x4000_0000, 8 * G, 6 * G)]);
    assert!(unsafe { has_descendants(ut) });
}

#[test]
fn retyped_frames_never_carry_execute() {
    let (c, next) = filled(&[r(0x4000_0000, 8 * G)], &[]);
    unsafe { retype(c.add(UT), c.add(next as usize), ObjKind::Frame, G, ok_prep) }.unwrap();
    let Cap::Frame { rights: got, .. } = cap_at(c, next as usize) else {
        panic!()
    };
    assert_eq!(got & rights::X, 0);
    // 복사로도 권한은 늘지 않음
    unsafe { copy(c.add(next as usize), c.add(40), rights::ALL, 0, false) }.unwrap();
    let Cap::Frame { rights: got, .. } = cap_at(c, 40) else {
        panic!()
    };
    assert_eq!(got, rights::R | rights::W);
}

#[test]
fn retype_rounds_unaligned_watermark_up() {
    let (c, next) = filled(&[r(0x1800, 0x4000)], &[]);
    let n = next as usize;
    let ut = unsafe { c.add(UT) };
    let mut at = 0;
    unsafe {
        retype(ut, c.add(n), ObjKind::Frame, G, |pa| {
            at = pa;
            Some(0)
        })
    }
    .unwrap();
    assert_eq!(at, 0x2000);
    assert_eq!(untypeds(c, 64), vec![(0x1800, 0x4000, 0x1800)]);
    let at = |want| move |pa| (pa == want).then_some(0);
    assert_eq!(unsafe { retype(ut, c.add(n + 1), ObjKind::Frame, G, at(0x3000)) }, Ok(()));
    assert_eq!(unsafe { retype(ut, c.add(n + 2), ObjKind::Frame, G, at(0x4000)) }, Ok(()));
    assert_eq!(
        unsafe { retype(ut, c.add(n + 3), ObjKind::Frame, G, |_| panic!("prep must not run")) },
        Err(CapError::Exhausted)
    );
    assert_eq!(untypeds(c, 64), vec![(0x1800, 0x4000, 0x3800)]);
    assert_eq!(get(c, n + 3), None);
}

#[test]
fn failed_prep_leaves_state_unchanged() {
    let (c, next) = filled(&[r(0x10000, 4 * G)], &[]);
    let n = next as usize;
    let ut = unsafe { c.add(UT) };
    assert_eq!(
        unsafe { retype(ut, c.add(n), ObjKind::Tcb, G, |_| None) },
        Err(CapError::PrepFailed)
    );
    assert_eq!(get(c, n), None);
    assert_eq!(untypeds(c, 64), vec![(0x10000, 4 * G, 0)]);
    assert!(!unsafe { has_descendants(ut) });
    let mut at = 0;
    unsafe {
        retype(ut, c.add(n), ObjKind::Tcb, G, |pa| {
            at = pa;
            Some(0)
        })
    }
    .unwrap();
    assert_eq!(at, 0x10000);
}

#[test]
fn retype_rejects_bad_sources_and_destinations_without_prep() {
    let (c, next) = filled(&[r(0x10000, 4 * G)], &[]);
    let n = next as usize;
    unsafe { retype(c.add(UT), c.add(n), ObjKind::Frame, G, ok_prep) }.unwrap();
    let never = |_| -> Option<u64> { panic!("prep must not run") };
    for src in [1, 2, 3, 4, boot_slot::PART_CTL as usize, n, n + 1] {
        assert_eq!(
            unsafe { retype(c.add(src), c.add(n + 2), ObjKind::Frame, G, never) },
            Err(CapError::NotUntyped),
            "source {src}"
        );
    }
    for dest in [1, 5, UT, n] {
        assert_eq!(
            unsafe { retype(c.add(UT), c.add(dest), ObjKind::Frame, G, never) },
            Err(CapError::Occupied),
            "dest {dest}"
        );
    }
    assert_eq!(untypeds(c, 64), vec![(0x10000, 4 * G, G)]);
}

#[test]
fn retype_near_address_space_top_does_not_overflow() {
    let c = node(8);
    unsafe {
        insert_root(
            c.add(1),
            Cap::Untyped {
                base: u64::MAX - G + 2,
                size: G - 2,
                used: 0,
            },
        )
        .unwrap();
        assert_eq!(
            retype(c.add(1), c.add(2), ObjKind::Frame, G, |_| panic!("prep must not run")),
            Err(CapError::Exhausted)
        );
    }
}

#[test]
fn objects_cannot_be_carved_beyond_the_encodable_physical_range() {
    let c = node(8);
    unsafe {
        insert_root(
            c.add(1),
            Cap::Untyped {
                base: 1 << 48,
                size: 16 * G,
                used: 0,
            },
        )
        .unwrap();
        assert_eq!(
            retype(c.add(1), c.add(2), ObjKind::Frame, G, |_| panic!("prep must not run")),
            Err(CapError::Exhausted)
        );
        assert_eq!(get(c, 2), None);
    }
}

#[test]
fn random_retypes_never_overlap() {
    let mut rng = Rng(0xD1B5_4A32_D192_ED03);
    for granule in [4096u64, 16384] {
        for _ in 0..200 {
            let memory: Vec<PhysRegion> = (0..1 + rng.below(3))
                .map(|i| r(i * 0x100_0000 + rng.below(4) * 0x800, granule * (1 + rng.below(12))))
                .collect();
            let (c, next) = filled(&memory, &[]);
            let sources: Vec<usize> = (UT..next as usize).collect();
            let mut dest = next as usize;
            let mut carved: Vec<u64> = Vec::new();
            for _ in 0..40 {
                let src = sources[rng.below(sources.len() as u64) as usize];
                let Cap::Untyped { base, size, used } = cap_at(c, src) else {
                    unreachable!()
                };
                let mut at = None;
                match unsafe {
                    retype(c.add(src), c.add(dest), ObjKind::Frame, granule, |pa| {
                        at = Some(pa);
                        Some(0)
                    })
                } {
                    Ok(()) => {
                        let pa = at.unwrap();
                        assert_eq!(pa % granule, 0);
                        assert!(pa >= base + used && pa + granule <= base + size);
                        assert!(carved.iter().all(|&o| o + granule <= pa || pa + granule <= o));
                        carved.push(pa);
                        dest += 1;
                    }
                    Err(CapError::Exhausted) => assert!(at.is_none()),
                    Err(e) => panic!("unexpected {e:?}"),
                }
            }
        }
    }
}

#[test]
fn console_rights_only_shrink() {
    let (c, _) = filled(&[r(0x4000_0000, 16 * G)], &[]);
    let both = Cap::Console {
        rights: rights::R | rights::W,
    };
    unsafe {
        assert_eq!(cap_at(c, 3), both);
        // 다 사라지는 복사, 콘솔에 없는 권한만 남기는 복사, 배지를 붙이는 복사는 거부
        assert_eq!(copy(c.add(3), c.add(30), 0, 0, false), Err(CapError::NoRights));
        assert_eq!(copy(c.add(3), c.add(30), rights::X, 0, false), Err(CapError::NoRights));
        assert_eq!(copy(c.add(3), c.add(30), rights::ALL, 5, false), Err(CapError::BadBadge));
        assert_eq!(get(c, 30), None);
        // 출력만 남긴 복사본에서는 입력 권한을 되살릴 수 없음
        copy(c.add(3), c.add(30), rights::W, 0, false).unwrap();
        assert_eq!(cap_at(c, 30), Cap::Console { rights: rights::W });
        copy(c.add(30), c.add(31), rights::ALL, 0, false).unwrap();
        assert_eq!(cap_at(c, 31), Cap::Console { rights: rights::W });
        assert_eq!(copy(c.add(30), c.add(32), rights::R, 0, false), Err(CapError::NoRights));
        // 입력만 남긴 복사본도 마찬가지
        copy(c.add(3), c.add(32), rights::R, 0, false).unwrap();
        assert_eq!(cap_at(c, 32), Cap::Console { rights: rights::R });
        assert_eq!(copy(c.add(32), c.add(33), rights::W, 0, false), Err(CapError::NoRights));
        // 전부 남기는 복사와 이동은 권한을 그대로 옮김
        copy(c.add(3), c.add(33), rights::ALL, 0, false).unwrap();
        assert_eq!(cap_at(c, 33), both);
        move_cap(c.add(33), c.add(34)).unwrap();
        assert_eq!(cap_at(c, 34), both);
        // 원본을 회수하면 복사본이 전부 사라짐
        let mut log = Log::default();
        revoke(c.add(3), &mut log).unwrap();
        for i in 30..35 {
            assert_eq!(get(c, i), None);
        }
        assert_eq!(cap_at(c, 3), both);
    }
}

#[test]
fn the_partition_control_cannot_be_copied() {
    let (c, _) = filled(&[r(0x4000_0000, 16 * G)], &[]);
    let at = boot_slot::PART_CTL as usize;
    unsafe {
        assert_eq!(cap_at(c, at), Cap::PartCtl);
        // 권한을 어떻게 고르든, 배지가 있든 없든 복사본은 생기지 않음
        for mask in [0, rights::R, rights::W, rights::ALL] {
            for badge in [0, 7] {
                assert_eq!(copy(c.add(at), c.add(30), mask, badge, false), Err(CapError::NotCopyable));
            }
        }
        assert_eq!(get(c, 30), None);
        // 이동은 되고, 옮겨 간 자리에서도 복사는 안 됨
        move_cap(c.add(at), c.add(31)).unwrap();
        assert_eq!(get(c, at), None);
        assert_eq!(cap_at(c, 31), Cap::PartCtl);
        assert_eq!(copy(c.add(31), c.add(30), rights::ALL, 0, false), Err(CapError::NotCopyable));
        // 삭제하면 어디에도 남지 않음
        let mut log = Log::default();
        delete(c.add(31), &mut log).unwrap();
        for i in 1..48 {
            assert!(get(c, i).is_none_or(|e| e.cap != Cap::PartCtl));
        }
    }
}

#[test]
fn a_partition_control_word_carries_nothing_else() {
    let w = [KIND_PART_CTL, 0, 0, 0];
    assert_eq!(decode(&w).unwrap().unwrap().cap, Cap::PartCtl);
    // 권한 비트, 오브젝트 주소, 매핑 기록, 꼬리 워드가 있으면 손상으로 봄
    for rights in 1u64..8 {
        assert_eq!(decode(&[w[0] | rights << RIGHTS_SHIFT, 0, 0, 0]), Err(CapError::Corrupt));
    }
    assert_eq!(decode(&[w[0] | 0x1000, 0, 0, 0]), Err(CapError::Corrupt));
    assert_eq!(decode(&[w[0] | FLAG_MAPPED, 0, 0, 0]), Err(CapError::Corrupt));
    assert_eq!(decode(&[w[0], 1, 0, 0]), Err(CapError::Corrupt));
    assert_eq!(decode(&[w[0], 0, 1, 0]), Err(CapError::Corrupt));
    assert_eq!(decode(&[w[0], 0, 0, 1]), Err(CapError::Corrupt));
}

#[test]
fn a_console_word_without_rights_or_with_execute_is_corrupt() {
    for rights in [0u64, 4, 5, 6, 7] {
        assert_eq!(decode(&[KIND_CONSOLE | rights << RIGHTS_SHIFT, 0, 0, 0]), Err(CapError::Corrupt));
    }
    for rights in [1u64, 2, 3] {
        let w = [KIND_CONSOLE | rights << RIGHTS_SHIFT, 0, 0, 0];
        assert_eq!(decode(&w).unwrap().unwrap().cap, Cap::Console { rights: rights as u8 });
        // 콘솔에는 오브젝트도 매핑 기록도 꼬리 워드도 없음
        assert_eq!(decode(&[w[0] | 0x1000, 0, 0, 0]), Err(CapError::Corrupt));
        assert_eq!(decode(&[w[0] | FLAG_MAPPED, 0, 0, 0]), Err(CapError::Corrupt));
        assert_eq!(decode(&[w[0], 1, 0, 0]), Err(CapError::Corrupt));
        assert_eq!(decode(&[w[0], 0, 0, 1]), Err(CapError::Corrupt));
    }
}

#[test]
fn copy_rules_per_kind() {
    let (c, next) = filled(&[r(0x4000_0000, 16 * G)], &[]);
    let n = next as usize;
    let ut = unsafe { c.add(UT) };
    unsafe {
        retype(ut, c.add(n), ObjKind::Frame, G, ok_prep).unwrap();
        retype(ut, c.add(n + 1), ObjKind::PageTable, G, ok_prep).unwrap();
        retype(ut, c.add(n + 2), ObjKind::Endpoint, G, ok_prep).unwrap();
        retype(ut, c.add(n + 3), ObjKind::Tcb, G, ok_prep).unwrap();

        // untyped와 페이지 테이블은 복사 불가
        assert_eq!(copy(ut, c.add(30), rights::ALL, 0, false), Err(CapError::NotCopyable));
        assert_eq!(copy(c.add(n + 1), c.add(30), rights::ALL, 0, false), Err(CapError::NotCopyable));
        // 빈 원본, 점유된 목적지, 자기 자신으로의 복사
        assert_eq!(copy(c.add(50), c.add(30), rights::ALL, 0, false), Err(CapError::Empty));
        assert_eq!(copy(c.add(n), c.add(n + 2), rights::ALL, 0, false), Err(CapError::Occupied));
        assert_eq!(copy(c.add(n), c.add(n), rights::ALL, 0, false), Err(CapError::Occupied));
        // 권한은 줄기만 하고, 다 사라지는 복사는 거부
        assert_eq!(copy(c.add(n), c.add(30), rights::X, 0, false), Err(CapError::NoRights));
        copy(c.add(n), c.add(30), rights::R, 0, false).unwrap();
        assert!(matches!(cap_at(c, 30), Cap::Frame { rights: 1, map: None, .. }));
        assert_eq!(copy(c.add(30), c.add(31), rights::W, 0, false), Err(CapError::NoRights));
        copy(c.add(30), c.add(31), rights::ALL, 0, false).unwrap();
        assert!(matches!(cap_at(c, 31), Cap::Frame { rights: 1, .. }));
        // 배지는 엔드포인트에만, 한 번만
        assert_eq!(copy(c.add(n), c.add(32), rights::ALL, 7, false), Err(CapError::BadBadge));
        assert_eq!(copy(c.add(n + 3), c.add(32), rights::ALL, 7, false), Err(CapError::BadBadge));
        copy(c.add(n + 2), c.add(32), rights::W, 7, false).unwrap();
        assert_eq!(
            cap_at(c, 32),
            Cap::Endpoint {
                base: 0x4000_2000,
                rights: rights::W,
                badge: 7
            }
        );
        assert_eq!(copy(c.add(32), c.add(33), rights::ALL, 8, false), Err(CapError::BadBadge));
        copy(c.add(32), c.add(33), rights::ALL, 0, false).unwrap();
        copy(c.add(32), c.add(34), rights::ALL, 7, false).unwrap();
        for i in [33, 34] {
            assert!(matches!(cap_at(c, i), Cap::Endpoint { rights: 2, badge: 7, .. }));
        }
        assert_eq!(copy(c.add(32), c.add(35), rights::R, 0, false), Err(CapError::NoRights));
        // 복사본은 원본이 아니고, 실패한 복사는 흔적을 남기지 않음
        for i in [30, 31, 32, 33, 34] {
            assert!(!get(c, i).unwrap().original);
        }
        assert_eq!(get(c, 35), None);
    }
}

#[test]
fn a_copy_never_inherits_the_mapping_record() {
    let (c, next) = filled(&[r(0x4000_0000, 16 * G)], &[]);
    let n = next as usize;
    let m = Some(Mapping {
        asid: 3,
        generation: 9,
        va: 0x20_0000,
        level: 3,
    });
    unsafe {
        retype(c.add(UT), c.add(n), ObjKind::Frame, G, ok_prep).unwrap();
        update(
            c.add(n),
            Cap::Frame {
                base: 0x4000_0000,
                rights: rights::R | rights::W,
                map: m,
            },
        )
        .unwrap();
        assert!(get(c, n).unwrap().original);
        copy(c.add(n), c.add(n + 1), rights::ALL, 0, false).unwrap();
        assert!(matches!(cap_at(c, n + 1), Cap::Frame { map: None, .. }));
        assert!(matches!(cap_at(c, n), Cap::Frame { map: Some(_), .. }));
        // 이동은 기록과 원본 표시를 그대로 옮김
        move_cap(c.add(n), c.add(n + 2)).unwrap();
        assert_eq!(get(c, n), None);
        let e = get(c, n + 2).unwrap();
        assert!(e.original);
        assert!(matches!(e.cap, Cap::Frame { map, .. } if map == m));
    }
}

#[test]
fn update_only_changes_watermark_and_mapping() {
    let (c, next) = filled(&[r(0x4000_0000, 16 * G)], &[]);
    let n = next as usize;
    unsafe {
        retype(c.add(UT), c.add(n), ObjKind::Frame, G, ok_prep).unwrap();
        retype(c.add(UT), c.add(n + 1), ObjKind::Endpoint, G, ok_prep).unwrap();
        let frame = |base, rights| Cap::Frame {
            base,
            rights,
            map: None,
        };
        assert_eq!(update(c.add(n), frame(0x4000_1000, 3)), Err(CapError::Corrupt));
        assert_eq!(update(c.add(n), frame(0x4000_0000, 7)), Err(CapError::Corrupt));
        assert_eq!(update(c.add(n), Cap::Tcb { base: 0x4000_0000 }), Err(CapError::Corrupt));
        assert_eq!(
            update(
                c.add(n + 1),
                Cap::Endpoint {
                    base: 0x4000_1000,
                    rights: 3,
                    badge: 1
                }
            ),
            Err(CapError::Corrupt)
        );
        assert_eq!(update(c.add(50), frame(0, 1)), Err(CapError::Empty));
        let ut = |used| Cap::Untyped {
            base: 0x4000_0000,
            size: 16 * G,
            used,
        };
        assert_eq!(update(c.add(UT), ut(17 * G)), Err(CapError::Corrupt));
        update(c.add(UT), ut(3 * G)).unwrap();
        assert_eq!(untypeds(c, 64), vec![(0x4000_0000, 16 * G, 3 * G)]);
    }
}

#[test]
fn move_keeps_the_subtree_attached() {
    let (c, next) = filled(&[r(0x4000_0000, 16 * G)], &[]);
    let n = next as usize;
    let other = node(16);
    unsafe {
        retype(c.add(UT), c.add(n), ObjKind::Endpoint, G, ok_prep).unwrap();
        copy(c.add(n), c.add(20), rights::ALL, 1, false).unwrap();
        copy(c.add(20), c.add(21), rights::ALL, 0, false).unwrap();
        // 가운데 노드를 다른 CNode로 옮김
        move_cap(c.add(20), other.add(3)).unwrap();
        assert_eq!(move_cap(c.add(20), other.add(4)), Err(CapError::Empty));
        assert_eq!(move_cap(c.add(n), other.add(3)), Err(CapError::Occupied));
        // untyped도 옮길 수는 있고, 옮긴 뒤에도 자손이 붙어 있음
        move_cap(c.add(UT), other.add(5)).unwrap();
        assert!(has_descendants(other.add(5)));

        let mut log = Log::default();
        revoke(other.add(3), &mut log).unwrap();
        assert_eq!(log.removed.len(), 1);
        assert_eq!(get(c, 21), None);
        assert!(get(other, 3).is_some());

        revoke(other.add(5), &mut log).unwrap();
        assert_eq!(get(c, n), None);
        assert_eq!(get(other, 3), None);
        assert!(!has_descendants(other.add(5)));
        assert_eq!(log.removed.iter().filter(|x| x.1).count(), 1, "one object finalized");
    }
}

#[test]
fn delete_removes_descendants_and_finalizes_only_with_the_original() {
    let (c, next) = filled(&[r(0x4000_0000, 16 * G)], &[]);
    let n = next as usize;
    unsafe {
        retype(c.add(UT), c.add(n), ObjKind::Endpoint, G, ok_prep).unwrap();
        copy(c.add(n), c.add(20), rights::ALL, 0, false).unwrap();
        copy(c.add(20), c.add(21), rights::ALL, 0, false).unwrap();
        copy(c.add(n), c.add(22), rights::ALL, 0, false).unwrap();

        let mut log = Log::default();
        // 복사본 삭제: 그 자손만 함께 사라지고 오브젝트는 살아 있음
        delete(c.add(20), &mut log).unwrap();
        assert_eq!(log.removed.len(), 2);
        assert!(log.removed.iter().all(|x| !x.1));
        assert_eq!(get(c, 20), None);
        assert_eq!(get(c, 21), None);
        assert!(get(c, 22).is_some());
        assert!(get(c, n).is_some());

        // 빈 슬롯 삭제와 회수는 아무 일도 하지 않음
        delete(c.add(20), &mut log).unwrap();
        revoke(c.add(20), &mut log).unwrap();
        assert_eq!(log.removed.len(), 2);

        // 원본 삭제: 남은 복사본이 먼저 사라지고 마지막에 원본이 제거됨
        delete(c.add(n), &mut log).unwrap();
        assert_eq!(log.removed.len(), 4);
        assert!(!log.removed[2].1);
        assert!(log.removed[3].1, "the original is the last cap of its object");
        assert_eq!(get(c, 22), None);
        assert!(!has_descendants(c.add(UT)));
    }
}

#[test]
fn revoking_an_ancestor_may_report_the_original_before_its_copies() {
    let (c, next) = filled(&[r(0x4000_0000, 16 * G)], &[]);
    let n = next as usize;
    let mut log = Log::default();
    unsafe {
        retype(c.add(UT), c.add(n), ObjKind::Endpoint, G, ok_prep).unwrap();
        copy(c.add(n), c.add(20), rights::ALL, 3, false).unwrap();
        copy(c.add(20), c.add(21), rights::ALL, 0, false).unwrap();
        // 조상(untyped)의 회수는 리스트 순서대로 지움: 원본이 먼저, 복사본이 나중.
        // 콜백 구현은 이 순서를 견뎌야 하고, 반환 시점에는 전부 사라져 있어야 함
        revoke(c.add(UT), &mut log).unwrap();
    }
    let order: Vec<bool> = log.removed.iter().map(|x| x.1).collect();
    assert_eq!(order, vec![true, false, false]);
    for i in [n, 20, 21] {
        assert_eq!(get(c, i), None);
    }
    assert!(!unsafe { has_descendants(c.add(UT)) });
}

#[test]
fn untyped_memory_is_reused_only_when_nothing_is_left() {
    let (c, next) = filled(&[r(0x4000_0000, 4 * G)], &[]);
    let n = next as usize;
    let ut = unsafe { c.add(UT) };
    let mut log = Log::default();
    unsafe {
        for i in 0..4 {
            retype(ut, c.add(n + i), ObjKind::Frame, G, ok_prep).unwrap();
        }
        assert_eq!(retype(ut, c.add(40), ObjKind::Frame, G, ok_prep), Err(CapError::Exhausted));

        // 하나라도 살아 있으면 워터마크는 그대로
        for i in 0..3 {
            delete(c.add(n + i), &mut log).unwrap();
        }
        assert_eq!(retype(ut, c.add(40), ObjKind::Frame, G, ok_prep), Err(CapError::Exhausted));
        assert_eq!(untypeds(c, 64), vec![(0x4000_0000, 4 * G, 4 * G)]);

        // 전부 사라지면 처음부터 다시 잘라냄
        delete(c.add(n + 3), &mut log).unwrap();
        let mut at = 0;
        retype(ut, c.add(40), ObjKind::Tcb, G, |pa| {
            at = pa;
            Some(0)
        })
        .unwrap();
        assert_eq!(at, 0x4000_0000);
        assert_eq!(untypeds(c, 64), vec![(0x4000_0000, 4 * G, G)]);

        // 회수도 같은 효과
        retype(ut, c.add(41), ObjKind::Frame, G, ok_prep).unwrap();
        revoke(ut, &mut log).unwrap();
        assert_eq!(get(c, 40), None);
        assert_eq!(get(c, 41), None);
        retype(ut, c.add(41), ObjKind::Frame, G, |pa| (pa == 0x4000_0000).then_some(0)).unwrap();
    }
}

#[test]
fn destroying_a_cnode_deletes_what_it_holds() {
    let (c, next) = filled(&[r(0x4000_0000, 16 * G), r(0x5000_0000, 16 * G)], &[]);
    let n = next as usize;
    let inner = node(64);
    let mut log = Log::default();
    unsafe {
        // 첫 untyped에서 CNode, 둘째 untyped에서 엔드포인트
        retype(c.add(UT), c.add(n), ObjKind::CNode, G, ok_prep).unwrap();
        retype(c.add(UT + 1), c.add(n + 1), ObjKind::Endpoint, G, ok_prep).unwrap();
        log.containers.insert(0x4000_0000, (inner, 64));
        // 엔드포인트의 원본을 CNode 안으로 옮기고 바깥에 복사본을 둠
        move_cap(c.add(n + 1), inner.add(9)).unwrap();
        copy(inner.add(9), c.add(30), rights::ALL, 5, false).unwrap();
        // CNode 안에 다른 것의 복사본도 넣음
        copy(c.add(3), inner.add(10), rights::ALL, 0, false).unwrap();

        // 첫 untyped만 회수: CNode가 종료되면서 안에 든 케이퍼빌리티가 전부
        // 삭제되고, 그중 원본이던 엔드포인트도 종료되어 바깥 복사본이 사라짐
        revoke(c.add(UT), &mut log).unwrap();
        assert_eq!(get(c, n), None);
        assert_eq!(get(c, 30), None);
        for i in 0..64 {
            assert_eq!(get(inner, i), None);
            assert_eq!(((*inner.add(i)).next, (*inner.add(i)).aux), (0, 0));
        }
        assert!(get(c, 3).is_some(), "the console original outside survives");
        assert!(!has_descendants(c.add(3)));
        assert!(!has_descendants(c.add(UT + 1)), "the endpoint in the other untyped is gone");
        let originals: Vec<Cap> = log.removed.iter().filter(|x| x.1).map(|x| x.0).collect();
        assert_eq!(originals.len(), 2);
        assert!(matches!(originals[0], Cap::CNode { .. }));
        assert!(matches!(originals[1], Cap::Endpoint { .. }));
    }
}

#[test]
fn bound_copies_are_reported_and_cannot_move() {
    let (c, next) = filled(&[r(0x4000_0000, 16 * G)], &[]);
    let n = next as usize;
    let tcb = node(3);
    let mut log = Log::default();
    unsafe {
        retype(c.add(UT), c.add(n), ObjKind::CNode, G, ok_prep).unwrap();
        copy(c.add(n), tcb.add(1), rights::ALL, 0, true).unwrap();
        assert!(get(tcb, 1).unwrap().bound);
        assert_eq!(move_cap(tcb.add(1), c.add(40)), Err(CapError::NotCopyable));
        // 묶인 케이퍼빌리티의 복사본은 묶이지 않음
        copy(tcb.add(1), c.add(40), rights::ALL, 0, false).unwrap();
        assert!(!get(c, 40).unwrap().bound);

        log.containers.insert(0x4000_0000, (node(64), 64));
        revoke(c.add(n), &mut log).unwrap();
        assert_eq!(log.removed.len(), 2);
        assert!(log.removed.iter().any(|x| x.2), "the bound copy is flagged for its TCB");
        assert_eq!(get(tcb, 1), None);
    }
}

#[test]
fn a_pair_copy_is_all_or_nothing() {
    let (c, next) = filled(&[r(0x4000_0000, 16 * G)], &[]);
    let n = next as usize;
    let tcb = node(3);
    unsafe {
        retype(c.add(UT), c.add(n), ObjKind::CNode, G, ok_prep).unwrap();
        retype(c.add(UT), c.add(n + 1), ObjKind::AddrSpace, G, ok_prep).unwrap();
        retype(c.add(UT), c.add(n + 2), ObjKind::PageTable, G, ok_prep).unwrap();

        // 둘째가 복사 불가, 비어 있음, 깊이 초과인 경우 첫째도 들어가지 않음
        assert_eq!(
            copy_pair_bound(c.add(n), tcb.add(1), c.add(n + 2), tcb.add(2)),
            Err(CapError::NotCopyable)
        );
        assert_eq!(
            copy_pair_bound(c.add(n), tcb.add(1), c.add(50), tcb.add(2)),
            Err(CapError::Empty)
        );
        (*c.add(n + 1)).depth = MAX_DEPTH;
        assert_eq!(
            copy_pair_bound(c.add(n), tcb.add(1), c.add(n + 1), tcb.add(2)),
            Err(CapError::TooDeep)
        );
        (*c.add(n + 1)).depth = 1;
        // 겹치는 목적지
        assert_eq!(
            copy_pair_bound(c.add(n), tcb.add(1), c.add(n + 1), tcb.add(1)),
            Err(CapError::Occupied)
        );
        for i in 0..3 {
            assert_eq!(get(tcb, i), None);
        }
        assert!(!has_descendants(c.add(n)));
        assert!(!has_descendants(c.add(n + 1)));

        copy_pair_bound(c.add(n), tcb.add(1), c.add(n + 1), tcb.add(2)).unwrap();
        for i in [1, 2] {
            let e = get(tcb, i).unwrap();
            assert!(e.bound && !e.original);
        }
        assert!(matches!(cap_at(tcb, 1), Cap::CNode { .. }));
        assert!(matches!(cap_at(tcb, 2), Cap::AddrSpace { .. }));
        // 이미 채워진 내장 슬롯에 다시 구성할 수 없음
        assert_eq!(
            copy_pair_bound(c.add(n), tcb.add(1), c.add(n + 1), tcb.add(2)),
            Err(CapError::Occupied)
        );
    }
}

#[test]
fn derivation_depth_is_bounded() {
    let (c, _) = filled(&[r(0x4000_0000, 16 * G)], &[]);
    unsafe {
        (*c.add(3)).depth = MAX_DEPTH;
        assert_eq!(copy(c.add(3), c.add(20), rights::ALL, 0, false), Err(CapError::TooDeep));
        assert_eq!(get(c, 20), None);
        (*c.add(UT)).depth = MAX_DEPTH;
        assert_eq!(
            retype(c.add(UT), c.add(20), ObjKind::Frame, G, |_| panic!("prep must not run")),
            Err(CapError::TooDeep)
        );
        (*c.add(3)).depth = u64::MAX;
        assert_eq!(copy(c.add(3), c.add(20), rights::ALL, 0, false), Err(CapError::TooDeep));
    }
}

#[test]
fn broken_links_stop_the_operation() {
    let (c, next) = filled(&[r(0x4000_0000, 16 * G)], &[]);
    let n = next as usize;
    let mut log = Log::default();
    unsafe {
        retype(c.add(UT), c.add(n), ObjKind::Endpoint, G, ok_prep).unwrap();
        copy(c.add(n), c.add(20), rights::ALL, 0, false).unwrap();
        // 자식의 역링크를 망가뜨림
        (*c.add(20)).prev = c.add(3) as u64;
        assert_eq!(revoke(c.add(n), &mut log), Err(CapError::Corrupt));
        assert_eq!(move_cap(c.add(20), c.add(21)), Err(CapError::Corrupt));
        assert!(log.removed.is_empty());
        assert!(get(c, 20).is_some());
    }
}

#[test]
fn a_container_whose_null_slot_is_used_is_refused() {
    let (c, next) = filled(&[r(0x4000_0000, 16 * G)], &[]);
    let n = next as usize;
    let inner = node(8);
    let mut log = Log::default();
    unsafe {
        retype(c.add(UT), c.add(n), ObjKind::CNode, G, ok_prep).unwrap();
        (*inner).aux = 1;
        log.containers.insert(0x4000_0000, (inner, 8));
        assert_eq!(delete(c.add(n), &mut log), Err(CapError::Corrupt));
    }
}

fn on_small_stack(f: impl FnOnce() + Send + 'static) {
    // 커널 스택(64 KiB)보다 넉넉하지 않은 스택에서 돌려, 깊이에 비례하는
    // 스택 사용이 생기면 넘치게 함
    std::thread::Builder::new()
        .stack_size(128 * 1024)
        .spawn(f)
        .unwrap()
        .join()
        .expect("ran within a small fixed stack");
}

#[test]
fn a_very_deep_derivation_chain_is_deleted_iteratively() {
    on_small_stack(|| {
        const N: usize = 60_000;
        let c = node(N + 8);
        let mut log = Log::default();
        unsafe {
            insert_root(c.add(1), Cap::Console { rights: rights::W }).unwrap();
            for i in 1..N {
                copy(c.add(i), c.add(i + 1), rights::ALL, 0, false).unwrap();
            }
            assert_eq!((*c.add(N)).depth, N as u64 - 1);
            delete(c.add(1), &mut log).unwrap();
        }
        assert_eq!(log.removed.len(), N);
        assert!(log.removed.last().unwrap().1);
        assert_eq!(get(c, N), None);
    });
}

#[test]
fn deeply_nested_cnodes_are_destroyed_iteratively() {
    on_small_stack(|| {
        const N: usize = 3_000;
        let root = node(8);
        let mut log = Log::default();
        unsafe {
            insert_root(
                root.add(1),
                Cap::Untyped {
                    base: 0x4000_0000,
                    size: (N as u64 + 1) * G,
                    used: 0,
                },
            )
            .unwrap();
            // 각 CNode의 원본을 직전 CNode 안에 넣어 N겹으로 중첩
            let mut holder = root;
            for i in 0..N {
                let pa = 0x4000_0000 + i as u64 * G;
                let inner = node(4);
                retype(root.add(1), holder.add(2), ObjKind::CNode, G, |p| (p == pa).then_some(0)).unwrap();
                log.containers.insert(pa, (inner, 4));
                holder = inner;
            }
            // 가장 바깥 원본만 지워도 전부 연쇄 종료됨. untyped를 회수하지 않으므로
            // 정리는 오로지 컨테이너 비우기로만 진행됨
            delete(root.add(2), &mut log).unwrap();
            assert!(!has_descendants(root.add(1)));
        }
        assert_eq!(log.removed.len(), N);
        assert!(log.removed.iter().all(|x| x.1));
        assert!(log.containers.is_empty());
    });
}

// 분할: untyped에서 더 작은 untyped를 잘라냄

#[test]
fn split_carves_an_aligned_child_and_moves_the_parents_watermark() {
    for g in [4096u64, 16384] {
        // 구간의 시작이 그래뉼 경계가 아니어도 자식은 경계에서 시작함
        let (c, next) = filled(&[r(0x4000_0800, 40 * g)], &[]);
        let n = next as usize;
        let ut = unsafe { c.add(UT) };
        let Cap::Untyped { base, size, used: 0 } = cap_at(c, UT) else {
            unreachable!()
        };
        let first = base.next_multiple_of(g);
        unsafe {
            split(ut, c.add(n), 5, g).unwrap();
            let e = get(c, n).unwrap();
            assert_eq!(e.cap, Cap::Untyped { base: first, size: 5 * g, used: 0 });
            assert!(e.original && !e.bound);
            assert_eq!(((*c.add(n)).prev, (*c.add(n)).depth), (ut as u64, 1));
            assert_eq!((*ut).next, c.add(n) as u64);
            assert_eq!(cap_at(c, UT), Cap::Untyped { base, size, used: first + 5 * g - base });
            // 다음 것은 오브젝트든 자식이든 그 자식 바로 뒤에서 나옴
            retype(ut, c.add(n + 1), ObjKind::Frame, g, |pa| (pa == first + 5 * g).then_some(0)).unwrap();
            split(ut, c.add(n + 2), 2, g).unwrap();
            assert_eq!(cap_at(c, n + 2), Cap::Untyped { base: first + 6 * g, size: 2 * g, used: 0 });
            // 가장 새 자식이 부모 바로 뒤에 놓임
            assert_eq!((*ut).next, c.add(n + 2) as u64);
            assert_eq!(cap_at(c, UT), Cap::Untyped { base, size, used: first + 8 * g - base });
        }
    }
}

#[test]
fn split_refusals_change_nothing() {
    for g in [4096u64, 16384] {
        let (c, next) = filled(&[r(0x4000_0000, 8 * g)], &[]);
        let n = next as usize;
        let ut = unsafe { c.add(UT) };
        let state = |s: *mut Slot| unsafe { ((*s).w, (*s).prev, (*s).next, (*s).depth, (*s).aux) };
        unsafe {
            // 워터마크가 처음이 아닌 상태에서 봄(일곱 그래뉼이 남음)
            retype(ut, c.add(n), ObjKind::Frame, g, ok_prep).unwrap();
            let all = || (state(ut), state(c.add(n)), state(c.add(n + 1)), state(c.add(n + 2)));
            let before = all();
            let console = c.add(boot_slot::CONSOLE as usize);
            let cases = [
                (ut, c.add(n + 1), 0, CapError::BadSize),
                (ut, c.add(n + 1), 8, CapError::Exhausted),
                (ut, c.add(n + 1), u64::MAX, CapError::Exhausted),
                // 그래뉼 수와 그래뉼의 곱이 64비트를 넘음
                (ut, c.add(n + 1), u64::MAX / g + 1, CapError::Exhausted),
                // 곱은 들어가지만 구간보다 훨씬 큼
                (ut, c.add(n + 1), (1 << 62) / g, CapError::Exhausted),
                (ut, c.add(n), 1, CapError::Occupied),
                (ut, ut, 1, CapError::Occupied),
                (c.add(n + 1), c.add(n + 2), 1, CapError::NotUntyped),
                (c.add(n), c.add(n + 1), 1, CapError::NotUntyped),
                (console, c.add(n + 1), 1, CapError::NotUntyped),
            ];
            for (src, dst, count, want) in cases {
                assert_eq!(split(src, dst, count, g), Err(want), "{count} granules");
                assert_eq!(all(), before, "a refused split changed a slot");
            }
            // 검사 순서: 원본의 종류, 목적지, 크기
            assert_eq!(split(c.add(n), c.add(n), 0, g), Err(CapError::NotUntyped));
            assert_eq!(split(ut, c.add(n), 0, g), Err(CapError::Occupied));
            // 그래뉼이 2의 거듭제곱이 아니거나 슬롯보다 작으면 아무것도 자르지 않음
            assert_eq!(split(ut, c.add(n + 1), 1, 3000), Err(CapError::Exhausted));
            assert_eq!(split(ut, c.add(n + 1), 1, 32), Err(CapError::Exhausted));
            assert_eq!(all(), before);
            // 남은 것 전부는 내줄 수 있고, 그 뒤에는 아무것도 남지 않음
            split(ut, c.add(n + 1), 7, g).unwrap();
            assert_eq!(cap_at(c, n + 1), Cap::Untyped { base: 0x4000_0000 + g, size: 7 * g, used: 0 });
            assert_eq!(split(ut, c.add(n + 2), 1, g), Err(CapError::Exhausted));
            assert_eq!(
                retype(ut, c.add(n + 2), ObjKind::Frame, g, |_| panic!("prep must not run")),
                Err(CapError::Exhausted)
            );
        }
    }
}

#[test]
fn split_near_the_top_of_the_address_space_does_not_overflow() {
    let c = node(8);
    unsafe {
        // 워터마크를 올림 정렬하는 덧셈이 넘침
        let low = Cap::Untyped { base: u64::MAX - G + 2, size: G - 2, used: 0 };
        insert_root(c.add(1), low).unwrap();
        for count in [1, 2, u64::MAX / G, u64::MAX] {
            assert_eq!(split(c.add(1), c.add(2), count, G), Err(CapError::Exhausted));
        }
        assert_eq!((get(c, 2), cap_at(c, 1)), (None, low));

        // 정렬은 되지만 자식의 끝이 넘치거나 인코딩 범위 밖임
        let top = Cap::Untyped { base: u64::MAX - 4 * G + 1, size: 4 * G - 1, used: 0 };
        insert_root(c.add(3), top).unwrap();
        for count in [1, 3, 4, 5, u64::MAX / G] {
            assert_eq!(split(c.add(3), c.add(4), count, G), Err(CapError::Exhausted));
        }
        assert_eq!((get(c, 4), cap_at(c, 3)), (None, top));
    }
}

#[test]
fn a_child_beyond_the_encodable_range_is_refused() {
    let c = node(8);
    unsafe {
        // 오브젝트의 주소로 쓸 수 있는 마지막 두 그래뉼과 그 뒤의 두 그래뉼
        let top = 1u64 << 48;
        insert_root(c.add(1), Cap::Untyped { base: top - 2 * G, size: 4 * G, used: 0 }).unwrap();
        // 마지막 그래뉼이 오브젝트가 될 수 없는 자식은 만들지 않음
        assert_eq!(split(c.add(1), c.add(2), 3, G), Err(CapError::Exhausted));
        assert_eq!(split(c.add(1), c.add(2), 4, G), Err(CapError::Exhausted));
        assert_eq!(get(c, 2), None);
        // 범위 안의 둘은 자를 수 있고, 거기서 정확히 오브젝트 둘이 나옴
        split(c.add(1), c.add(2), 2, G).unwrap();
        retype(c.add(2), c.add(3), ObjKind::Frame, G, |pa| (pa == top - 2 * G).then_some(0)).unwrap();
        retype(c.add(2), c.add(4), ObjKind::Frame, G, |pa| (pa == top - G).then_some(0)).unwrap();
        assert_eq!(
            retype(c.add(2), c.add(5), ObjKind::Frame, G, |_| panic!("prep must not run")),
            Err(CapError::Exhausted)
        );
        // 부모에 남은 두 그래뉼은 오브젝트도 자식도 될 수 없음
        assert_eq!(split(c.add(1), c.add(5), 1, G), Err(CapError::Exhausted));
        assert_eq!(
            retype(c.add(1), c.add(5), ObjKind::Frame, G, |_| panic!("prep must not run")),
            Err(CapError::Exhausted)
        );
    }
}

#[test]
fn a_child_yields_exactly_its_granules_and_the_parent_keeps_the_rest() {
    for g in [4096u64, 16384] {
        let (c, next) = filled(&[r(0x4000_0000, 12 * g)], &[]);
        let n = next as usize;
        let ut = unsafe { c.add(UT) };
        unsafe {
            split(ut, c.add(n), 5, g).unwrap();
            let child = c.add(n);
            let mut seen = Vec::new();
            for i in 0..5 {
                retype(child, c.add(n + 1 + i), ObjKind::Frame, g, |pa| {
                    seen.push(pa);
                    Some(0)
                })
                .unwrap();
            }
            assert_eq!(seen, (0..5).map(|i| 0x4000_0000 + i * g).collect::<Vec<_>>());
            assert_eq!(
                retype(child, c.add(n + 6), ObjKind::Frame, g, |_| panic!("prep must not run")),
                Err(CapError::Exhausted)
            );
            assert_eq!(split(child, c.add(n + 6), 1, g), Err(CapError::Exhausted));
            // 자식이 다 찼어도 부모에는 나머지 일곱이 그대로 있음
            let mut rest = Vec::new();
            for i in 0..7 {
                retype(ut, c.add(n + 6 + i), ObjKind::Frame, g, |pa| {
                    rest.push(pa);
                    Some(0)
                })
                .unwrap();
            }
            assert_eq!(rest, (5..12).map(|i| 0x4000_0000 + i * g).collect::<Vec<_>>());
            assert_eq!(
                retype(ut, c.add(n + 13), ObjKind::Frame, g, |_| panic!("prep must not run")),
                Err(CapError::Exhausted)
            );
        }
    }
}

#[test]
fn children_and_objects_of_one_parent_never_overlap() {
    let mut rng = Rng(0x6A09_E667_F3BC_C908);
    let (mut cuts, mut frames) = (0, 0);
    for g in [4096u64, 16384] {
        for _ in 0..200 {
            let memory = [r(0x4000_0000 + rng.below(3) * 0x800, g * (8 + rng.below(40)))];
            let (c, next) = filled_n(160, &memory, &[]);
            let Cap::Untyped { base, size, .. } = cap_at(c, UT) else {
                unreachable!()
            };
            // (슬롯, 구간의 시작과 끝, 거기서 잘라낸 구간들)
            let mut uts = vec![(UT, base, base + size, Vec::<(u64, u64)>::new())];
            let mut objects = Vec::new();
            let mut dest = next as usize;
            for _ in 0..120 {
                let k = rng.below(uts.len() as u64) as usize;
                let (slot, lo, hi) = (uts[k].0, uts[k].1, uts[k].2);
                let (from, to) = if rng.below(3) == 0 {
                    let count = 1 + rng.below(4);
                    match unsafe { split(c.add(slot), c.add(dest), count, g) } {
                        Ok(()) => {
                            let Cap::Untyped { base, size, used } = cap_at(c, dest) else {
                                unreachable!()
                            };
                            assert_eq!((size, used), (count * g, 0));
                            uts.push((dest, base, base + size, Vec::new()));
                            cuts += 1;
                            (base, base + size)
                        }
                        Err(CapError::Exhausted) => continue,
                        Err(e) => panic!("unexpected {e:?}"),
                    }
                } else {
                    let mut at = None;
                    match unsafe {
                        retype(c.add(slot), c.add(dest), ObjKind::Frame, g, |pa| {
                            at = Some(pa);
                            Some(0)
                        })
                    } {
                        Ok(()) => {
                            let pa = at.unwrap();
                            objects.push(pa);
                            frames += 1;
                            (pa, pa + g)
                        }
                        Err(CapError::Exhausted) => continue,
                        Err(e) => panic!("unexpected {e:?}"),
                    }
                };
                dest += 1;
                assert!(from % g == 0 && from >= lo && to <= hi, "a carve left its untyped");
                assert!(uts[k].3.iter().all(|&(a, b)| to <= a || from >= b), "two carves of one untyped overlap");
                uts[k].3.push((from, to));
            }
            // 어느 untyped에서 나왔든 오브젝트끼리는 겹치지 않음
            objects.sort_unstable();
            assert!(objects.windows(2).all(|w| w[0] + g <= w[1]), "two objects share a granule");
        }
    }
    assert!(cuts > 2_000 && frames > 5_000, "only {cuts} splits and {frames} objects");
}

#[test]
fn revoking_a_child_restarts_the_child_and_not_the_parent() {
    for g in [4096u64, 16384] {
        let (c, next) = filled(&[r(0x4000_0000, 12 * g)], &[]);
        let n = next as usize;
        let ut = unsafe { c.add(UT) };
        let mut log = Log::default();
        unsafe {
            retype(ut, c.add(n), ObjKind::Frame, g, ok_prep).unwrap();
            split(ut, c.add(n + 1), 4, g).unwrap();
            let child = c.add(n + 1);
            for i in 0..4 {
                retype(child, c.add(n + 2 + i), ObjKind::Endpoint, g, ok_prep).unwrap();
            }
            copy(c.add(n + 2), c.add(n + 6), rights::R, 0, false).unwrap();
            let parent = (*ut).w;
            revoke(child, &mut log).unwrap();
            // 자식 아래의 것만 사라짐: 원본 넷과 사본 하나
            assert_eq!(log.removed.len(), 5);
            assert_eq!(log.removed.iter().filter(|r| r.1).count(), 4);
            for i in 2..7 {
                assert_eq!(get(c, n + i), None);
            }
            // 자식은 남고, 부모의 워터마크와 부모의 다른 자식은 그대로임
            assert!(get(c, n + 1).is_some() && get(c, n).is_some());
            assert_eq!((*ut).w, parent);
            assert!(!has_descendants(child) && has_descendants(ut));
            // 자식은 자기 구간의 처음부터 다시 나가고, 부모는 자식 뒤에서 이어짐
            retype(child, c.add(n + 2), ObjKind::Tcb, g, |pa| (pa == 0x4000_0000 + g).then_some(0)).unwrap();
            retype(ut, c.add(n + 3), ObjKind::Frame, g, |pa| (pa == 0x4000_0000 + 5 * g).then_some(0)).unwrap();
        }
    }
}

#[test]
fn deleting_a_child_returns_nothing_until_the_parent_is_empty() {
    for g in [4096u64, 16384] {
        let (c, next) = filled(&[r(0x4000_0000, 6 * g)], &[]);
        let n = next as usize;
        let ut = unsafe { c.add(UT) };
        let mut log = Log::default();
        let full = |dest: *mut Slot| unsafe {
            retype(ut, dest, ObjKind::Frame, g, |_| panic!("prep must not run")) == Err(CapError::Exhausted)
                && split(ut, dest, 1, g) == Err(CapError::Exhausted)
        };
        unsafe {
            retype(ut, c.add(n), ObjKind::Frame, g, ok_prep).unwrap();
            split(ut, c.add(n + 1), 4, g).unwrap();
            retype(ut, c.add(n + 2), ObjKind::Frame, g, ok_prep).unwrap();
            assert!(full(c.add(n + 3)));
            retype(c.add(n + 1), c.add(n + 3), ObjKind::Frame, g, ok_prep).unwrap();
            delete(c.add(n + 1), &mut log).unwrap();
            assert_eq!((get(c, n + 1), get(c, n + 3)), (None, None));
            // 자식의 네 그래뉼은 부모에게 돌아오지 않음
            assert!(full(c.add(n + 3)));
            delete(c.add(n), &mut log).unwrap();
            assert!(full(c.add(n + 3)), "one object of the parent is still alive");
            // 부모에서 나온 것이 하나도 남지 않으면 전부가 한꺼번에 돌아옴
            delete(c.add(n + 2), &mut log).unwrap();
            split(ut, c.add(n + 3), 6, g).unwrap();
            assert_eq!(cap_at(c, n + 3), Cap::Untyped { base: 0x4000_0000, size: 6 * g, used: 0 });
        }
    }
}

#[test]
fn a_child_cannot_be_copied_and_moves_with_its_subtree() {
    let (c, next) = filled(&[r(0x4000_0000, 8 * G)], &[]);
    let n = next as usize;
    let other = node(16);
    let mut log = Log::default();
    unsafe {
        let ut = c.add(UT);
        split(ut, c.add(n), 4, G).unwrap();
        // 구간마다 워터마크는 하나: 사본을 만들 수 없음
        assert_eq!(copy(c.add(n), c.add(n + 1), rights::ALL, 0, false), Err(CapError::NotCopyable));
        assert_eq!(copy(c.add(n), c.add(n + 1), rights::ALL, 0, true), Err(CapError::NotCopyable));
        assert_eq!(get(c, n + 1), None);
        retype(c.add(n), c.add(n + 1), ObjKind::Endpoint, G, ok_prep).unwrap();
        split(c.add(n), c.add(n + 2), 1, G).unwrap();
        // 다른 CNode로 옮기면 워터마크와 깊이와 자손이 그대로 따라감
        let before = get(c, n);
        move_cap(c.add(n), other.add(5)).unwrap();
        assert_eq!(get(c, n), None);
        assert_eq!(get(other, 5), before);
        assert_eq!((*other.add(5)).depth, 1);
        assert!(has_descendants(other.add(5)));
        // 옮긴 자리에서 이어서 잘라냄
        retype(other.add(5), other.add(6), ObjKind::Frame, G, |pa| (pa == 0x4000_0000 + 2 * G).then_some(0)).unwrap();
        // 부모를 회수하면 옮겨 간 자식과 그 아래의 것이 전부 사라짐
        revoke(ut, &mut log).unwrap();
        assert_eq!((get(other, 5), get(other, 6), get(c, n + 1), get(c, n + 2)), (None, None, None, None));
        assert_eq!(log.removed.len(), 4);
    }
}

#[test]
fn revoking_an_ancestor_removes_nested_children_and_their_objects() {
    let (c, next) = filled(&[r(0x4000_0000, 16 * G)], &[]);
    let n = next as usize;
    let mut log = Log::default();
    unsafe {
        let ut = c.add(UT);
        // A는 여덟 그래뉼, B는 A의 앞쪽 넷, C는 B 전체. 셋 다 같은 자리에서 시작함
        split(ut, c.add(n), 8, G).unwrap();
        split(c.add(n), c.add(n + 1), 4, G).unwrap();
        split(c.add(n + 1), c.add(n + 2), 4, G).unwrap();
        assert_eq!(cap_at(c, n + 1), Cap::Untyped { base: 0x4000_0000, size: 4 * G, used: 4 * G });
        assert_eq!(cap_at(c, n + 2), Cap::Untyped { base: 0x4000_0000, size: 4 * G, used: 0 });
        assert_eq!(((*c.add(n)).depth, (*c.add(n + 1)).depth, (*c.add(n + 2)).depth), (1, 2, 3));
        // 전부를 내준 B는 더 자를 수 없고, 같은 구간의 C만 자를 수 있음
        assert_eq!(
            retype(c.add(n + 1), c.add(n + 3), ObjKind::Frame, G, |_| panic!("prep must not run")),
            Err(CapError::Exhausted)
        );
        retype(c.add(n + 2), c.add(n + 3), ObjKind::Frame, G, |pa| (pa == 0x4000_0000).then_some(0)).unwrap();
        retype(c.add(n), c.add(n + 4), ObjKind::Frame, G, |pa| (pa == 0x4000_0000 + 4 * G).then_some(0)).unwrap();
        // A를 회수하면 B, C와 두 프레임이 사라지고 A는 남음
        revoke(c.add(n), &mut log).unwrap();
        for i in 1..5 {
            assert_eq!(get(c, n + i), None);
        }
        assert_eq!(log.removed.len(), 4);
        assert!(log.removed.iter().all(|r| r.1 && !r.2));
        assert_eq!(log.removed.iter().filter(|r| matches!(r.0, Cap::Untyped { .. })).count(), 2);
        assert!(get(c, n).is_some() && !has_descendants(c.add(n)) && has_descendants(ut));
        // 맨 위를 삭제하면 A도 사라짐
        delete(ut, &mut log).unwrap();
        assert_eq!((get(c, n), get(c, UT)), (None, None));
    }
}

#[test]
fn split_depth_is_bounded() {
    let (c, _) = filled(&[r(0x4000_0000, 16 * G)], &[]);
    unsafe {
        (*c.add(UT)).depth = MAX_DEPTH;
        let before = (*c.add(UT)).w;
        assert_eq!(split(c.add(UT), c.add(20), 1, G), Err(CapError::TooDeep));
        assert_eq!(get(c, 20), None);
        assert_eq!((*c.add(UT)).w, before);
        // 상한에 닿는 자식까지는 만들 수 있고, 그 자식은 더 자를 수 없음
        (*c.add(UT)).depth = MAX_DEPTH - 1;
        split(c.add(UT), c.add(20), 2, G).unwrap();
        assert_eq!((*c.add(20)).depth, MAX_DEPTH);
        assert_eq!(split(c.add(20), c.add(21), 1, G), Err(CapError::TooDeep));
        assert_eq!(
            retype(c.add(20), c.add(21), ObjKind::Frame, G, |_| panic!("prep must not run")),
            Err(CapError::TooDeep)
        );
        assert_eq!(get(c, 21), None);
    }
}

#[test]
fn removing_a_child_untyped_reports_it_once_as_an_original() {
    let (c, next) = filled(&[r(0x4000_0000, 8 * G)], &[]);
    let n = next as usize;
    let mut log = Log::default();
    unsafe {
        split(c.add(UT), c.add(n), 3, G).unwrap();
        retype(c.add(n), c.add(n + 1), ObjKind::Frame, G, ok_prep).unwrap();
        delete(c.add(n), &mut log).unwrap();
        // 프레임 하나와 자식 untyped 하나, 각각 한 번씩
        assert_eq!(log.removed.len(), 2);
        let child = Cap::Untyped { base: 0x4000_0000, size: 3 * G, used: G };
        assert_eq!(log.removed.iter().filter(|r| r.0 == child).collect::<Vec<_>>(), [&(child, true, false)]);
        // 이미 사라진 슬롯을 다시 지워도 아무것도 알리지 않음
        delete(c.add(n), &mut log).unwrap();
        assert_eq!(log.removed.len(), 2);
    }
}

#[test]
fn the_supervisor_recipe_reuses_the_slab_in_place() {
    for g in [4096u64, 16384] {
        let mut w = World::with(g, 32);
        let root = w.root();
        let at = |i: u64| 0x4000_0000 + i * g;
        unsafe {
            // 슬랩은 감독자의 CNode에 남음
            w.cut(root.add(UT), root.add(10), 16);
            let slab = root.add(10);
            for round in 0..3 {
                // 서비스의 뼈대: CNode, TCB, 주소 공간. TCB는 둘에 묶임
                let (c_pa, c) = w.make(slab, root.add(11), ObjKind::CNode);
                let (t_pa, t) = w.make(slab, root.add(12), ObjKind::Tcb);
                let (a_pa, _) = w.make(slab, root.add(13), ObjKind::AddrSpace);
                copy_pair_bound(root.add(11), t.add(1), root.add(13), t.add(2)).unwrap();
                // 예산: 슬랩의 나머지에서 잘라 서비스의 CNode로 옮김
                w.cut(slab, root.add(14), 8);
                move_cap(root.add(14), c.add(2)).unwrap();
                // 서비스가 예산으로 하는 일: 오브젝트, 사본, 다시 자르기
                let (f_pa, _) = w.make(c.add(2), c.add(3), ObjKind::Frame);
                copy(c.add(3), c.add(4), rights::R, 0, false).unwrap();
                w.cut(c.add(2), c.add(5), 2);
                let (e_pa, _) = w.make(c.add(5), c.add(6), ObjKind::Endpoint);
                w.check();
                // 회차마다 같은 자리가 나옴
                assert_eq!([c_pa, t_pa, a_pa, f_pa, e_pa], [0, 1, 2, 3, 4].map(at), "round {round}");
                // 슬랩에는 뼈대 셋과 예산 여덟 뒤의 다섯이 남아 있음
                let (rest, _) = w.make(slab, root.add(15), ObjKind::Frame);
                assert_eq!(rest, at(11));
                // 재시작: 슬랩을 회수하면 한 번에 전부 사라지고 슬랩은 남음
                revoke(slab, &mut w).unwrap();
                w.check();
                for pa in [c_pa, t_pa, a_pa, f_pa, e_pa, rest] {
                    assert!(!w.objs.contains(&(2, pa)), "round {round}");
                }
                assert!(w.torn.contains(&(t as u64)));
                assert!(read(slab).unwrap().is_some() && !has_descendants(slab));
                for i in 11..16 {
                    assert_eq!(get(root, i), None);
                }
                assert_eq!(w.uts.get(&(at(0), 16 * g)), Some(&1));
                assert!(!w.uts.contains_key(&(at(3), 8 * g)), "the budget went with the slab");
            }
            // 슬랩 밖의 부모는 슬랩 뒤에서 이어짐
            let (pa, _) = w.make(root.add(UT), root.add(11), ObjKind::Frame);
            assert_eq!(pa, at(16));
            w.check();
        }
    }
}

#[test]
fn revoking_a_child_parked_under_itself_deletes_it() {
    for g in [4096u64, 16384] {
        let mut w = World::with(g, 16);
        let root = w.root();
        unsafe {
            // 자식에서 CNode를 만들고 자식 자신을 그 안에 둠
            w.cut(root.add(UT), root.add(10), 4);
            let (y_pa, y) = w.make(root.add(10), root.add(11), ObjKind::CNode);
            move_cap(root.add(10), y.add(2)).unwrap();
            w.check();
            // 그 슬롯으로 회수: CNode가 종료되고, 그 안을 비우면서 자식도 삭제됨
            revoke(y.add(2), &mut w).unwrap();
            w.check();
            assert!(!w.objs.contains(&(2, y_pa)));
            assert!(read(y.add(2)).unwrap().is_none(), "the child was deleted by its own revoke");
            assert!(!w.uts.contains_key(&(0x4000_0000, 4 * g)));
            // 부모에는 자손이 없으므로 처음부터 다시 나감
            assert!(!has_descendants(root.add(UT)));
            let (pa, _) = w.make(root.add(UT), root.add(10), ObjKind::Frame);
            assert_eq!(pa, 0x4000_0000);
            w.check();
        }
    }
}

#[test]
fn revoking_a_child_deletes_a_parent_parked_under_it() {
    for g in [4096u64, 16384] {
        let mut w = World::with(g, 16);
        let root = w.root();
        unsafe {
            // 슬랩에서 예산을 자르고, 예산에서 만든 CNode 안에 슬랩을 둠
            w.cut(root.add(UT), root.add(10), 8);
            w.cut(root.add(10), root.add(11), 4);
            let (f_pa, _) = w.make(root.add(10), root.add(12), ObjKind::Frame);
            let (y_pa, y) = w.make(root.add(11), root.add(13), ObjKind::CNode);
            move_cap(root.add(10), y.add(3)).unwrap();
            w.check();
            // 예산을 회수: CNode가 종료되면서 그 안의 슬랩이 삭제되고, 슬랩의
            // 자손인 예산 자신과 슬랩의 다른 자식도 함께 사라짐
            revoke(root.add(11), &mut w).unwrap();
            w.check();
            assert!(!w.objs.contains(&(2, y_pa)) && !w.objs.contains(&(2, f_pa)));
            assert!(read(root.add(11)).unwrap().is_none(), "the revoked child went with its parent");
            assert_eq!(w.uts.len(), 2, "only the boot untypeds are left");
            assert!(!has_descendants(root.add(UT)));
        }
    }
}

#[test]
fn scrubbing_a_revoked_child_needs_its_granules_held() {
    for g in [4096u64, 16384] {
        let (c, next) = filled(&[r(0x4000_0000, 12 * g)], &[]);
        let n = next as usize;
        let mut log = Log::default();
        let first = 0x4000_0000 + g;
        unsafe {
            let ut = c.add(UT);
            retype(ut, c.add(n), ObjKind::Frame, g, ok_prep).unwrap();
            split(ut, c.add(n + 1), 6, g).unwrap();
            let slab = c.add(n + 1);
            // 하나씩 만들고 지우면 그때마다 자손이 없어져 첫 그래뉼만 다시 나옴
            for _ in 0..6 {
                retype(slab, c.add(n + 2), ObjKind::Frame, g, |pa| (pa == first).then_some(0)).unwrap();
                delete(c.add(n + 2), &mut log).unwrap();
            }
            // 전부 쥔 채로 만들면 그래뉼마다 한 번씩, 정확히 여섯 번 나오고 끝남
            let mut seen = Vec::new();
            for i in 0..6 {
                retype(slab, c.add(n + 2 + i), ObjKind::Frame, g, |pa| {
                    seen.push(pa);
                    Some(0)
                })
                .unwrap();
            }
            assert_eq!(seen, (0..6).map(|i| first + i * g).collect::<Vec<_>>());
            assert_eq!(
                retype(slab, c.add(n + 8), ObjKind::Frame, g, |_| panic!("prep must not run")),
                Err(CapError::Exhausted)
            );
            // 하나를 쥐고 나머지를 하나씩 만들고 지워도 끝까지 감
            revoke(slab, &mut log).unwrap();
            retype(slab, c.add(n + 2), ObjKind::Frame, g, |pa| (pa == first).then_some(0)).unwrap();
            for i in 1..6 {
                retype(slab, c.add(n + 3), ObjKind::Frame, g, |pa| (pa == first + i * g).then_some(0)).unwrap();
                delete(c.add(n + 3), &mut log).unwrap();
            }
            assert_eq!(
                retype(slab, c.add(n + 3), ObjKind::Frame, g, |_| panic!("prep must not run")),
                Err(CapError::Exhausted)
            );
        }
    }
}

#[test]
fn a_very_deep_chain_of_nested_children_is_deleted_iteratively() {
    on_small_stack(|| {
        const N: usize = 60_000;
        let c = node(N + 8);
        let mut log = Log::default();
        unsafe {
            // 그래뉼 하나짜리 untyped를 층마다 통째로 자식에게 줌
            insert_root(c.add(1), Cap::Untyped { base: 0x4000_0000, size: G, used: 0 }).unwrap();
            for i in 1..N {
                split(c.add(i), c.add(i + 1), 1, G).unwrap();
            }
            assert_eq!((*c.add(N)).depth, N as u64 - 1);
            // 오브젝트는 맨 아래 것에서만 나옴
            assert_eq!(
                retype(c.add(1), c.add(N + 1), ObjKind::Frame, G, |_| panic!("prep must not run")),
                Err(CapError::Exhausted)
            );
            retype(c.add(N), c.add(N + 1), ObjKind::Frame, G, ok_prep).unwrap();
            delete(c.add(1), &mut log).unwrap();
        }
        assert_eq!(log.removed.len(), N + 1);
        assert_eq!((get(c, N), get(c, N + 1)), (None, None));
    });
}

// 무작위 연산열에 대한 모델 검사

const ROOT_N: usize = 48;
const TCB_N: usize = 3;

fn ident(cap: &Cap) -> (u8, u64) {
    match *cap {
        Cap::Untyped { base, .. } => (0, base),
        Cap::Console { .. } => (1, 0),
        Cap::PartCtl => (3, 0),
        Cap::Frame { base, .. }
        | Cap::PageTable { base, .. }
        | Cap::Tcb { base }
        | Cap::Endpoint { base, .. }
        | Cap::CNode { base, .. } => (2, base),
        Cap::AddrSpace { root_pa, .. } => (2, root_pa),
    }
}

fn cap_rights(cap: &Cap) -> u8 {
    match *cap {
        Cap::Frame { rights, .. } | Cap::Endpoint { rights, .. } | Cap::Console { rights } => rights,
        _ => 0,
    }
}

struct World {
    granule: u64,
    /// 살아 있는 슬롯 배열: 오브젝트 PA -> (선두, 슬롯 수)
    containers: BTreeMap<u64, (*mut Slot, usize)>,
    /// 종료된 슬롯 배열, 끝까지 비어 있어야 함
    graveyard: Vec<(*mut Slot, usize)>,
    /// 살아 있는 오브젝트
    objs: BTreeSet<(u8, u64)>,
    /// 묶인 케이퍼빌리티가 제거된 TCB(슬롯 배열 선두 주소)
    torn: BTreeSet<u64>,
    finalized: u64,
    /// 한 번이라도 오브젝트였던 PA와, 그런 자리를 다시 잘라낸 횟수
    ever: BTreeSet<u64>,
    reused: u64,
    /// 살아 있는 untyped: (base, size) -> 그 구간을 가리키는 케이퍼빌리티 수.
    /// 자식이 부모와 같은 자리에서 시작하거나 부모 전체를 차지할 수 있어서
    /// 주소만으로는 구별되지 않음
    uts: BTreeMap<(u64, u64), u32>,
    /// 성공한 분할, 그중 자식을 다시 자른 것
    splits: u64,
    nested: u64,
    /// 자식 untyped에서 만든 오브젝트, 그중 전에 쓰인 자리를 다시 쓴 것
    child_objs: u64,
    child_reused: u64,
}

impl Env for World {
    fn removed(&mut self, r: &Removed) {
        // 콜백 시점의 불변식: 슬롯은 이미 리스트에서 빠져 완전히 비어 있음
        unsafe {
            assert!(read(r.slot).unwrap().is_none());
            assert_eq!(((*r.slot).prev, (*r.slot).next, (*r.slot).depth), (0, 0, 0));
        }
        if r.bound {
            let owner = self
                .containers
                .values()
                .chain(self.graveyard.iter())
                .find(|(b, n)| {
                    let a = r.slot as u64;
                    a >= *b as u64 && a < *b as u64 + (*n * SLOT_SIZE) as u64
                })
                .expect("bound slot belongs to a known TCB");
            assert_eq!(owner.1, TCB_N);
            self.torn.insert(owner.0 as u64);
        }
        if r.original {
            if let Cap::Untyped { base, size, .. } = r.cap {
                let n = self.uts.get_mut(&(base, size)).expect("an untyped that was never made is removed");
                *n -= 1;
                if *n == 0 {
                    self.uts.remove(&(base, size));
                }
            } else {
                assert!(self.objs.remove(&ident(&r.cap)), "object finalized twice: {:?}", r.cap);
            }
            self.finalized += 1;
        }
    }

    fn container(&mut self, cap: &Cap) -> Option<(*mut Slot, usize)> {
        match cap {
            Cap::CNode { base, .. } | Cap::Tcb { base } => {
                let c = self.containers.remove(base).expect("container exists exactly once");
                self.graveyard.push(c);
                Some(c)
            }
            _ => None,
        }
    }
}

impl World {
    fn new(granule: u64, rng: &mut Rng) -> Self {
        let root = node(ROOT_N);
        let memory = [
            r(0x4000_0000 + rng.below(3) * 0x800, granule * (4 + rng.below(8))),
            r(0x5000_0000, granule * (2 + rng.below(6))),
        ];
        unsafe { bootstrap(&cref(root, ROOT_N), &BOOT, &memory, &[]) }.unwrap();
        World::adopt(granule, root)
    }

    /// 부트스트랩을 마친 루트 CNode에서 모형을 만드는 함수입니다.
    fn adopt(granule: u64, root: *mut Slot) -> Self {
        let mut w = World {
            granule,
            containers: BTreeMap::new(),
            graveyard: Vec::new(),
            objs: BTreeSet::new(),
            torn: BTreeSet::new(),
            finalized: 0,
            ever: BTreeSet::new(),
            reused: 0,
            uts: BTreeMap::new(),
            splits: 0,
            nested: 0,
            child_objs: 0,
            child_reused: 0,
        };
        w.containers.insert(BOOT.cnode, (root, ROOT_N));
        // 루트 TCB도 슬롯을 담는 오브젝트
        w.containers.insert(BOOT.tcb, (node(TCB_N), TCB_N));
        for i in 1..ROOT_N {
            match get(root, i) {
                Some(Entry { cap: Cap::Untyped { base, size, .. }, .. }) => {
                    *w.uts.entry((base, size)).or_default() += 1;
                }
                Some(e) => {
                    w.objs.insert(ident(&e.cap));
                }
                None => {}
            }
        }
        w
    }

    /// 살아 있는 CNode 중 하나의 임의 슬롯(0번 제외)
    fn any_slot(&self, rng: &mut Rng) -> *mut Slot {
        let cnodes: Vec<&(*mut Slot, usize)> =
            self.containers.values().filter(|c| c.1 != TCB_N).collect();
        if cnodes.is_empty() {
            return std::ptr::null_mut();
        }
        let (base, n) = *cnodes[rng.below(cnodes.len() as u64) as usize];
        unsafe { base.add(1 + rng.below(n as u64 - 1) as usize) }
    }

    /// 조건에 맞는 CNode 슬롯 하나, 대부분은 조건을 지키고 가끔은 아무 슬롯이나
    /// 골라 거부 경로도 밟게 함
    fn pick(&self, rng: &mut Rng, want: impl Fn(Option<Entry>) -> bool) -> *mut Slot {
        if rng.below(8) == 0 {
            return self.any_slot(rng);
        }
        let mut c = Vec::new();
        for &(base, n) in self.containers.values().filter(|c| c.1 != TCB_N) {
            for i in 1..n {
                let s = unsafe { base.add(i) };
                if want(unsafe { read(s) }.unwrap()) {
                    c.push(s);
                }
            }
        }
        if c.is_empty() {
            self.any_slot(rng)
        } else {
            c[rng.below(c.len() as u64) as usize]
        }
    }

    fn any_tcb_slot(&self, rng: &mut Rng) -> *mut Slot {
        let tcbs: Vec<&(*mut Slot, usize)> =
            self.containers.values().filter(|c| c.1 == TCB_N).collect();
        if tcbs.is_empty() {
            return std::ptr::null_mut();
        }
        let (base, _) = *tcbs[rng.below(tcbs.len() as u64) as usize];
        unsafe { base.add(1 + rng.below(2) as usize) }
    }

    fn step(&mut self, rng: &mut Rng) {
        let filled = |e: Option<Entry>| e.is_some();
        let empty = |e: Option<Entry>| e.is_none();
        let untyped = |e: Option<Entry>| matches!(e, Some(Entry { cap: Cap::Untyped { .. }, .. }));
        match rng.below(100) {
            0..=7 => {
                let (a, b) = (self.pick(rng, untyped), self.pick(rng, empty));
                if a.is_null() || b.is_null() {
                    return;
                }
                let g = self.granule;
                let (ea, eb) = unsafe { (read(a).unwrap(), read(b).unwrap()) };
                // 장부만으로 남은 그래뉼 수를 셈(자손이 없으면 처음부터)
                let left = match ea {
                    Some(Entry { cap: Cap::Untyped { base, size, used }, .. }) => {
                        let used = if unsafe { has_descendants(a) } { used } else { 0 };
                        (base + size).saturating_sub((base + used).next_multiple_of(g)) / g
                    }
                    _ => 0,
                };
                let n = match rng.below(10) {
                    0 => 0,
                    1 | 2 => left,
                    3 => left + 1 + rng.below(3),
                    4 => u64::MAX / g + 1,
                    _ => 1 + rng.below(3),
                };
                let expect = match ea {
                    Some(Entry { cap: Cap::Untyped { .. }, .. }) => {
                        if eb.is_some() {
                            Err(CapError::Occupied)
                        } else if n == 0 {
                            Err(CapError::BadSize)
                        } else if n > left {
                            Err(CapError::Exhausted)
                        } else {
                            Ok(())
                        }
                    }
                    _ => Err(CapError::NotUntyped),
                };
                let state = |s: *mut Slot| unsafe { ((*s).w, (*s).prev, (*s).next, (*s).depth, (*s).aux) };
                let (before, level) = ((state(a), state(b)), unsafe { (*a).depth });
                let res = unsafe { split(a, b, n, g) };
                assert_eq!(res, expect, "split of {n} granules with {left} left");
                if res.is_err() {
                    assert_eq!((state(a), state(b)), before, "a refused split changes nothing");
                    return;
                }
                let child = unsafe { read(b) }.unwrap().expect("the child exists");
                let Cap::Untyped { base, size, used } = child.cap else {
                    panic!("a split made {:?}", child.cap)
                };
                assert!(child.original && !child.bound);
                assert_eq!((size, used, base % g), (n * g, 0, 0));
                assert_eq!(unsafe { ((*b).prev, (*b).depth) }, (a as u64, level + 1));
                *self.uts.entry((base, size)).or_default() += 1;
                self.splits += 1;
                if level >= 1 {
                    self.nested += 1;
                }
            }
            8..=39 => {
                let (a, b) = (self.pick(rng, untyped), self.pick(rng, empty));
                if a.is_null() || b.is_null() {
                    return;
                }
                let from_child = unsafe { (*a).depth } >= 1;
                let kind = [
                    ObjKind::Frame,
                    ObjKind::PageTable,
                    ObjKind::Tcb,
                    ObjKind::Endpoint,
                    ObjKind::CNode,
                    ObjKind::AddrSpace,
                ][rng.below(6) as usize];
                let g = self.granule;
                let mut at = None;
                let objs = &self.objs;
                let res = unsafe {
                    retype(a, b, kind, g, |pa| {
                        // 재사용 안전성: 잘라낸 자리에 살아 있는 오브젝트가 없어야 함
                        assert!(!objs.contains(&(2, pa)), "retype handed out a live object's memory");
                        at = Some(pa);
                        Some(7)
                    })
                };
                if res.is_ok() {
                    let pa = at.unwrap();
                    assert!(self.objs.insert((2, pa)));
                    let again = !self.ever.insert(pa);
                    if again {
                        self.reused += 1;
                    }
                    if from_child {
                        self.child_objs += 1;
                        self.child_reused += again as u64;
                    }
                    match kind {
                        ObjKind::CNode => {
                            let n = (g / SLOT_SIZE as u64) as usize;
                            self.containers.insert(pa, (node(n), n));
                        }
                        ObjKind::Tcb => {
                            self.containers.insert(pa, (node(TCB_N), TCB_N));
                        }
                        _ => {}
                    }
                } else {
                    assert!(at.is_none());
                }
            }
            40..=62 => {
                let (a, b) = (self.pick(rng, filled), self.pick(rng, empty));
                if a.is_null() || b.is_null() {
                    return;
                }
                let mask = [rights::ALL, rights::R, rights::W, rights::R | rights::W][rng.below(4) as usize];
                let badge = [0, 0, 1, 2][rng.below(4) as usize];
                // 가끔은 원본에 매핑 기록을 달아 둠: 복사본은 기록 없이 시작해야 하고
                // 이동은 기록을 그대로 옮겨야 함
                if rng.below(3) == 0
                    && let Ok(Some(Entry { cap: Cap::Frame { base, rights, map }, .. })) = unsafe { read(a) }
                {
                    let map = match map {
                        Some(_) => None,
                        None => Some(Mapping {
                            asid: 1 + rng.below(200),
                            generation: rng.next(),
                            va: rng.below(1 << 20) << 14,
                            level: 3,
                        }),
                    };
                    unsafe { update(a, Cap::Frame { base, rights, map }) }.unwrap();
                }
                if unsafe { copy(a, b, mask, badge, false) }.is_ok()
                    && let Some(Entry { cap: Cap::Frame { map, .. }, .. }) = unsafe { read(b) }.unwrap()
                {
                    assert_eq!(map, None, "a copy starts unmapped");
                }
            }
            63..=65 => {
                let (a, t) = (self.pick(rng, filled), self.any_tcb_slot(rng));
                if !a.is_null() && !t.is_null() {
                    let _ = unsafe { copy(a, t, rights::ALL, 0, true) };
                }
            }
            66..=69 => {
                // 커널이 태스크를 묶을 때 쓰는 쌍 복사. 원본 둘은 같을 수도 있고
                // 서로 부모-자식일 수도 있음. 실패하면 두 목적지 모두 그대로여야 함
                let (a, c) = (self.pick(rng, filled), self.pick(rng, filled));
                let t = self.any_tcb_slot(rng);
                if a.is_null() || c.is_null() || t.is_null() {
                    return;
                }
                let owner = self
                    .containers
                    .values()
                    .find(|(b, n)| *n == TCB_N && (t as u64) > *b as u64 && (t as u64) < *b as u64 + (TCB_N * SLOT_SIZE) as u64)
                    .map(|c| c.0)
                    .unwrap();
                let (d1, d2) = unsafe { (owner.add(1), owner.add(2)) };
                let before = unsafe { (read(d1).unwrap(), read(d2).unwrap()) };
                if unsafe { copy_pair_bound(a, d1, c, d2) }.is_err() {
                    assert_eq!(unsafe { (read(d1).unwrap(), read(d2).unwrap()) }, before);
                }
            }
            70..=79 => {
                let (a, b) = (self.pick(rng, filled), self.pick(rng, empty));
                if a.is_null() || b.is_null() {
                    return;
                }
                let before = unsafe { read(a) }.unwrap();
                if unsafe { move_cap(a, b) }.is_ok() {
                    assert_eq!(unsafe { read(b) }.unwrap(), before, "a move carries the cap unchanged");
                    assert_eq!(unsafe { read(a) }.unwrap(), None);
                }
            }
            op => {
                let a = self.pick(rng, filled);
                if a.is_null() {
                    return;
                }
                // 루트 CNode 자신의 원본을 지우면 세계 전체가 끝나므로 가끔만 허용해
                // 긴 연산열이 유지되게 함
                let root_self = self
                    .containers
                    .get(&BOOT.cnode)
                    .is_some_and(|c| unsafe { c.0.add(boot_slot::CNODE as usize) } == a);
                if root_self && rng.below(40) != 0 {
                    return;
                }
                if op <= 91 {
                    unsafe { delete(a, self) }.unwrap()
                } else {
                    unsafe { revoke(a, self) }.unwrap()
                }
            }
        }
    }

    fn check(&self) {
        // 살아 있는 배열의 0번과 종료된 배열 전체는 완전히 비어 있어야 함
        let zero = |s: *mut Slot| unsafe {
            (*s).w == [0; 4] && (*s).prev == 0 && (*s).next == 0 && (*s).depth == 0 && (*s).aux == 0
        };
        for &(base, n) in &self.graveyard {
            for i in 0..n {
                assert!(zero(unsafe { base.add(i) }), "a destroyed container still holds something");
            }
        }
        let mut valid: BTreeMap<u64, usize> = BTreeMap::new();
        for &(base, n) in self.containers.values() {
            assert!(zero(base));
            for i in 1..n {
                valid.insert(unsafe { base.add(i) } as u64, n);
            }
        }

        let mut heads = Vec::new();
        let mut filled = 0usize;
        for (&addr, &n) in &valid {
            let s = addr as *mut Slot;
            let Some(e) = unsafe { read(s) }.expect("every slot decodes") else {
                continue;
            };
            filled += 1;
            assert_eq!(e.bound, n == TCB_N, "bound caps live exactly in TCB slots");
            match e.cap {
                Cap::Untyped { base, size, .. } => {
                    assert!(self.uts.contains_key(&(base, size)), "an untyped that was removed: {:?}", e.cap)
                }
                _ => assert!(self.objs.contains(&ident(&e.cap)), "cap to a dead object: {:?}", e.cap),
            }
            let (p, nx, d) = unsafe { ((*s).prev, (*s).next, (*s).depth) };
            if p == 0 {
                assert_eq!(d, 0);
                assert!(e.original, "a list head is a boot original");
                heads.push(s);
            } else {
                assert!(d >= 1);
                assert!(valid.contains_key(&p), "prev points outside live slots");
                assert_eq!(unsafe { (*(p as *mut Slot)).next }, addr);
            }
            if nx != 0 {
                assert!(valid.contains_key(&nx), "next points outside live slots");
                assert_eq!(unsafe { (*(nx as *mut Slot)).prev }, addr);
            }
        }

        // 각 리스트를 머리부터 걸으며 전위 순서와 부모-자식 규칙을 확인
        let mut visited = 0usize;
        let mut originals: BTreeMap<(u8, u64), u32> = BTreeMap::new();
        let mut untypeds: BTreeMap<(u64, u64), u32> = BTreeMap::new();
        for head in heads {
            // 깊이, 케이퍼빌리티, 그리고 untyped일 때 그 자식들이 차지한 구간
            let mut stack: Vec<(u64, Entry, Vec<(u64, u64)>)> = Vec::new();
            let mut s = head;
            while !s.is_null() {
                visited += 1;
                assert!(visited <= filled, "cycle in a derivation list");
                let e = unsafe { read(s) }.unwrap().expect("linked slots are filled");
                let d = unsafe { (*s).depth };
                while stack.last().is_some_and(|t| t.0 >= d) {
                    stack.pop();
                }
                if let Some((pd, parent, taken)) = stack.last_mut() {
                    assert_eq!(*pd + 1, d, "a child sits exactly one level below its parent");
                    match parent.cap {
                        Cap::Untyped { base, used, .. } => {
                            assert!(e.original, "an untyped's children are originals");
                            let g = self.granule;
                            let (lo, hi) = match e.cap {
                                // 자식 untyped: 온전한 그래뉼로만 이루어짐
                                Cap::Untyped { base: cb, size: cs, .. } => {
                                    assert!(cs >= g && cb % g == 0 && cs % g == 0, "a child untyped of partial granules");
                                    (cb, cb + cs)
                                }
                                _ => {
                                    let (class, pa) = ident(&e.cap);
                                    assert_eq!(class, 2);
                                    assert_eq!(pa % g, 0);
                                    (pa, pa + g)
                                }
                            };
                            assert!(lo >= base && hi <= base + used, "a child outside the consumed part");
                            // 한 untyped의 자식들은 서로 겹치지 않음
                            for &(a, b) in taken.iter() {
                                assert!(hi <= a || lo >= b, "children of one untyped overlap");
                            }
                            taken.push((lo, hi));
                        }
                        _ => {
                            assert!(!e.original, "a copy is never an original");
                            assert_eq!(ident(&e.cap), ident(&parent.cap), "a copy names its parent's object");
                            assert_eq!(
                                std::mem::discriminant(&e.cap),
                                std::mem::discriminant(&parent.cap)
                            );
                            assert_eq!(cap_rights(&e.cap) & !cap_rights(&parent.cap), 0, "rights only shrink");
                            if let (Cap::Endpoint { badge: pb, .. }, Cap::Endpoint { badge: cb, .. }) =
                                (parent.cap, e.cap)
                                && pb != 0
                            {
                                assert_eq!(pb, cb, "a badge is never replaced");
                            }
                        }
                    }
                } else {
                    assert_eq!(d, 0);
                }
                match e.cap {
                    Cap::Untyped { base, size, .. } => {
                        assert!(e.original, "an untyped is never a copy");
                        *untypeds.entry((base, size)).or_default() += 1;
                    }
                    _ if e.original => *originals.entry(ident(&e.cap)).or_default() += 1,
                    _ => {}
                }
                stack.push((d, e, Vec::new()));
                s = unsafe { (*s).next } as *mut Slot;
            }
        }
        assert_eq!(visited, filled, "every filled slot is reachable from a list head");

        // 살아 있는 오브젝트마다 원본이 정확히 하나
        for o in &self.objs {
            assert_eq!(originals.get(o), Some(&1), "object {o:x?} must have exactly one original");
        }
        assert_eq!(originals.len(), self.objs.len());
        // untyped는 장부에 적힌 수만큼만 있음
        assert_eq!(untypeds, self.uts);
        // 슬롯을 담는 오브젝트는 살아 있는 동안에만 배열을 가짐
        for pa in self.containers.keys() {
            assert!(self.objs.contains(&(2, *pa)));
        }
    }
}

#[test]
fn random_operation_sequences_keep_every_invariant() {
    let mut rng = Rng(0xA076_1D64_78BD_642F);
    let mut finalized = 0;
    let mut torn = 0;
    let mut reused = 0;
    let (mut splits, mut nested, mut child_objs, mut child_reused) = (0, 0, 0, 0);
    for round in 0..160 {
        let granule = if round % 2 == 0 { 4096 } else { 16384 };
        let mut w = World::new(granule, &mut rng);
        w.check();
        for _ in 0..260 {
            w.step(&mut rng);
            w.check();
        }
        finalized += w.finalized;
        torn += w.torn.len();
        reused += w.reused;
        splits += w.splits;
        nested += w.nested;
        child_objs += w.child_objs;
        child_reused += w.child_reused;
    }
    // 연산열이 실제로 종료 경로를 충분히 밟았는지 확인
    assert!(finalized > 1_500, "only {finalized} objects were finalized");
    assert!(torn > 20, "only {torn} TCBs lost a bound cap");
    assert!(reused > 100, "only {reused} retypes reused reclaimed memory");
    // 분할도 마찬가지: 자식을 만들고, 자식을 다시 자르고, 자식에서 오브젝트를
    // 만들고, 비워진 자식의 자리를 다시 썼어야 함
    assert!(splits > 120, "only {splits} splits succeeded");
    assert!(nested > 20, "only {nested} splits cut a child again");
    assert!(child_objs > 150, "only {child_objs} objects came from a child untyped");
    assert!(child_reused > 50, "only {child_reused} retypes reused a child's memory");
}

#[test]
fn revoking_every_untyped_empties_the_world() {
    let mut rng = Rng(0x2545_F491_4F6C_DD1D);
    let mut splits = 0;
    for _ in 0..60 {
        let mut w = World::new(4096, &mut rng);
        for _ in 0..200 {
            w.step(&mut rng);
        }
        w.check();
        // 남아 있는 untyped를 전부 회수하면 재분류로 생긴 오브젝트는 하나도
        // 남지 않아야 함
        let slots: Vec<*mut Slot> = w
            .containers
            .values()
            .flat_map(|&(b, n)| (1..n).map(move |i| unsafe { b.add(i) }))
            .collect();
        for s in slots {
            if w.graveyard.iter().any(|&(b, n)| (s as u64) >= b as u64 && (s as u64) < b as u64 + (n * 64) as u64) {
                continue;
            }
            if let Ok(Some(Entry { cap: Cap::Untyped { .. }, .. })) = unsafe { read(s) } {
                unsafe { revoke(s, &mut w) }.unwrap();
            }
        }
        w.check();
        let boot: BTreeSet<(u8, u64)> = [BOOT.tcb, BOOT.addr_space_root, BOOT.cnode]
            .into_iter()
            .map(|b| (2, b))
            .collect();
        for o in &w.objs {
            // untyped가 삭제돼 버린 경우 그 밑의 오브젝트도 이미 종료됐어야 함
            assert!(o.0 != 2 || boot.contains(o), "object {o:x?} survived the revocation of every untyped");
        }
        // 잘라낸 자식 untyped도 남지 않음. 남은 untyped는 부팅 때 받은 것뿐이고
        // 전부 비어 있음
        for &(b, n) in w.containers.values() {
            for i in 1..n {
                let s = unsafe { b.add(i) };
                if let Some(Entry { cap: Cap::Untyped { .. }, .. }) = unsafe { read(s) }.unwrap() {
                    assert_eq!(unsafe { (*s).depth }, 0, "a child untyped survived the revocation of every untyped");
                    assert!(!unsafe { has_descendants(s) });
                }
            }
        }
        splits += w.splits;
    }
    assert!(splits > 50, "only {splits} splits happened before the revocations");
}

// 자기 참조, 순환, 깊은 중첩: 케이퍼빌리티가 자기를 담은 컨테이너나 자기가
// 나온 untyped를 가리키는 모양에서도 삭제와 회수가 끝나고 불변식이 유지돼야 함

impl World {
    fn with(granule: u64, frames: u64) -> Self {
        let root = node(ROOT_N);
        let memory = [r(0x4000_0000, granule * frames), r(0x5000_0000, granule * 4)];
        unsafe { bootstrap(&cref(root, ROOT_N), &BOOT, &memory, &[]) }.unwrap();
        World::adopt(granule, root)
    }

    fn root(&self) -> *mut Slot {
        self.containers[&BOOT.cnode].0
    }

    /// `step`과 같은 장부로 split하는 함수입니다.
    fn cut(&mut self, ut: *mut Slot, dest: *mut Slot, granules: u64) {
        unsafe { split(ut, dest, granules, self.granule) }.unwrap();
        let Some(Entry { cap: Cap::Untyped { base, size, .. }, .. }) = unsafe { read(dest) }.unwrap() else {
            panic!("a split made no untyped")
        };
        *self.uts.entry((base, size)).or_default() += 1;
    }

    /// `step`과 같은 장부로 retype하는 함수입니다. 새 오브젝트의 주소와, 컨테이너면
    /// 그 슬롯 배열(아니면 null)을 돌려줍니다.
    fn make(&mut self, ut: *mut Slot, dest: *mut Slot, kind: ObjKind) -> (u64, *mut Slot) {
        let g = self.granule;
        let mut at = None;
        unsafe {
            retype(ut, dest, kind, g, |pa| {
                at = Some(pa);
                Some(7)
            })
        }
        .unwrap();
        let pa = at.unwrap();
        assert!(self.objs.insert((2, pa)));
        self.ever.insert(pa);
        let arr = match kind {
            ObjKind::CNode => {
                let n = (g / SLOT_SIZE as u64) as usize;
                let a = node(n);
                self.containers.insert(pa, (a, n));
                a
            }
            ObjKind::Tcb => {
                let a = node(TCB_N);
                self.containers.insert(pa, (a, TCB_N));
                a
            }
            _ => std::ptr::null_mut(),
        };
        (pa, arr)
    }
}

/// 자기 원본을 자기 안에 든 CNode를 만드는 함수입니다.
///
/// CNode C의 원본은 C의 3번 슬롯에, 사본 C'은 루트에 둡니다. 엔드포인트의 원본은
/// C의 4번 슬롯에, 사본은 루트에 둡니다. TCB(원본은 루트)는 C'을 통해 C에
/// 묶습니다. (모형, C의 배열, C'의 슬롯, 엔드포인트 사본의 슬롯, C의 주소,
/// 엔드포인트의 주소, TCB의 배열)을 돌려줍니다.
fn self_holding(granule: u64) -> (World, *mut Slot, *mut Slot, *mut Slot, u64, u64, *mut Slot) {
    let mut w = World::with(granule, 16);
    let root = w.root();
    unsafe {
        let ut = root.add(UT);
        let (c_pa, c) = w.make(ut, root.add(10), ObjKind::CNode);
        copy(root.add(10), root.add(11), rights::ALL, 0, false).unwrap();
        move_cap(root.add(10), c.add(3)).unwrap();
        let (e_pa, _) = w.make(ut, root.add(12), ObjKind::Endpoint);
        copy(root.add(12), root.add(13), rights::ALL, 0, false).unwrap();
        move_cap(root.add(12), c.add(4)).unwrap();
        let (_, t) = w.make(ut, root.add(14), ObjKind::Tcb);
        let (_, _) = w.make(ut, root.add(15), ObjKind::AddrSpace);
        copy_pair_bound(root.add(11), t.add(1), root.add(15), t.add(2)).unwrap();
        w.check();
        (w, c, root.add(11), root.add(13), c_pa, e_pa, t)
    }
}

#[test]
fn a_cnode_holding_its_own_original_revoke_then_delete() {
    for g in [4096u64, 16384] {
        let (mut w, c, c_copy, e_copy, c_pa, e_pa, t) = self_holding(g);
        unsafe {
            // CNode 자신 안에 있는 슬롯으로 원본을 회수함
            revoke(c.add(3), &mut w).unwrap();
            w.check();
            assert!(read(c_copy).unwrap().is_none(), "the copy went away");
            assert!(read(t.add(1)).unwrap().is_none(), "the bound copy went away");
            assert!(w.torn.contains(&(t as u64)), "the bound TCB was told");
            assert!(w.objs.contains(&(2, c_pa)), "the CNode object itself survives a revoke");
            assert!(read(c.add(3)).unwrap().is_some());
            // 두 번째 회수는 아무 일도 하지 않음
            revoke(c.add(3), &mut w).unwrap();
            w.check();
            // 이제 안에서 원본을 삭제함
            delete(c.add(3), &mut w).unwrap();
            w.check();
            assert!(!w.objs.contains(&(2, c_pa)));
            assert!(!w.objs.contains(&(2, e_pa)), "what the CNode held was finalized");
            assert!(read(e_copy).unwrap().is_none(), "copies of what it held are gone too");
        }
    }
}

#[test]
fn a_cnode_holding_its_own_original_delete_first_and_other_orders() {
    for g in [4096u64, 16384] {
        // 곧바로 삭제
        let (mut w, c, c_copy, e_copy, c_pa, e_pa, _t) = self_holding(g);
        unsafe {
            delete(c.add(3), &mut w).unwrap();
            w.check();
            assert!(!w.objs.contains(&(2, c_pa)) && !w.objs.contains(&(2, e_pa)));
            assert!(read(c_copy).unwrap().is_none() && read(e_copy).unwrap().is_none());
            // 죽은 배열의 슬롯을 다시 삭제해도 아무 일도 없음(빈 슬롯)
            delete(c.add(3), &mut w).unwrap();
            w.check();
        }
        // 사본만 삭제: 오브젝트는 루트에서 닿지 않는 채로 남고, untyped를 회수하면 사라짐
        let (mut w, _c, c_copy, _e_copy, c_pa, e_pa, t) = self_holding(g);
        unsafe {
            delete(c_copy, &mut w).unwrap();
            w.check();
            assert!(w.objs.contains(&(2, c_pa)), "orphaned self-holding CNode is still alive");
            assert!(w.torn.contains(&(t as u64)));
            let root = w.root();
            revoke(root.add(UT), &mut w).unwrap();
            w.check();
            assert!(!w.objs.contains(&(2, c_pa)) && !w.objs.contains(&(2, e_pa)));
            assert!(!has_descendants(root.add(UT)));
        }
        // 모든 것이 살아 있는 채로 untyped를 바로 회수
        let (mut w, _c, _c_copy, _e_copy, c_pa, _e_pa, _t) = self_holding(g);
        unsafe {
            let root = w.root();
            revoke(root.add(UT), &mut w).unwrap();
            w.check();
            assert!(!w.objs.contains(&(2, c_pa)));
            // 그 메모리는 처음부터 다시 나감
            let (pa, _) = w.make(root.add(UT), root.add(20), ObjKind::Frame);
            assert_eq!(pa, 0x4000_0000);
            w.check();
        }
        // untyped를 회수가 아니라 삭제
        let (mut w, _c, _c_copy, _e_copy, c_pa, _e_pa, _t) = self_holding(g);
        unsafe {
            let root = w.root();
            delete(root.add(UT), &mut w).unwrap();
            w.check();
            assert!(!w.objs.contains(&(2, c_pa)));
            assert!(read(root.add(UT)).unwrap().is_none());
        }
    }
}

#[test]
fn an_untyped_parked_inside_a_cnode_carved_from_it() {
    for g in [4096u64, 16384] {
        let mut w = World::with(g, 16);
        let root = w.root();
        unsafe {
            let (c_pa, c) = w.make(root.add(UT), root.add(10), ObjKind::CNode);
            let (f_pa, _) = w.make(root.add(UT), root.add(11), ObjKind::Frame);
            // untyped 자신을, 거기서 떼어 만든 CNode 안에 넣음
            move_cap(root.add(UT), c.add(7)).unwrap();
            w.check();
            // 그 슬롯으로 회수: CNode가 죽고, 그 안을 비우면서 untyped 케이퍼빌리티도 삭제됨
            revoke(c.add(7), &mut w).unwrap();
            w.check();
            assert!(!w.objs.contains(&(2, c_pa)) && !w.objs.contains(&(2, f_pa)));
            assert!(!w.uts.contains_key(&(0x4000_0000, 16 * g)), "the untyped cap was destroyed with its holder");
        }
        // 삭제로도 같고, CNode의 원본까지 자기 안에 있어도 같음
        let mut w = World::with(g, 16);
        let root = w.root();
        unsafe {
            let (c_pa, c) = w.make(root.add(UT), root.add(10), ObjKind::CNode);
            move_cap(root.add(UT), c.add(7)).unwrap();
            move_cap(root.add(10), c.add(8)).unwrap();
            w.check();
            delete(c.add(7), &mut w).unwrap();
            w.check();
            assert!(!w.objs.contains(&(2, c_pa)));
        }
    }
}

#[test]
fn two_cnodes_holding_each_others_original() {
    for order in 0..4 {
        let mut w = World::with(4096, 16);
        let root = w.root();
        unsafe {
            let (a_pa, a) = w.make(root.add(UT), root.add(10), ObjKind::CNode);
            let (b_pa, b) = w.make(root.add(UT), root.add(11), ObjKind::CNode);
            copy(root.add(10), root.add(12), rights::ALL, 0, false).unwrap();
            copy(root.add(11), root.add(13), rights::ALL, 0, false).unwrap();
            // A의 원본은 B에, B의 원본은 A에 둠
            move_cap(root.add(10), b.add(1)).unwrap();
            move_cap(root.add(11), a.add(1)).unwrap();
            w.check();
            match order {
                // B를 통해 A를 삭제, A를 통해 B를 삭제
                0 => delete(b.add(1), &mut w).unwrap(),
                1 => delete(a.add(1), &mut w).unwrap(),
                2 => {
                    revoke(b.add(1), &mut w).unwrap();
                    w.check();
                    revoke(a.add(1), &mut w).unwrap();
                    w.check();
                    // 둘 다 루트에서 닿지 않음. untyped로만 되찾을 수 있음
                    assert!(w.objs.contains(&(2, a_pa)) && w.objs.contains(&(2, b_pa)));
                    revoke(root.add(UT), &mut w).unwrap()
                }
                _ => {
                    delete(root.add(12), &mut w).unwrap();
                    delete(root.add(13), &mut w).unwrap();
                    w.check();
                    revoke(root.add(UT), &mut w).unwrap()
                }
            }
            w.check();
            assert!(!w.objs.contains(&(2, a_pa)) && !w.objs.contains(&(2, b_pa)), "order {order}");
        }
    }
}

#[test]
fn cnodes_nested_through_cnodes_with_tcbs_bound_across_levels() {
    on_small_stack(|| {
        const DEPTH: usize = 400;
        let mut w = World::with(4096, 3 * DEPTH as u64 + 8);
        let root = w.root();
        unsafe {
            let ut = root.add(UT);
            // i번째 층: CNode_i의 원본은 CNode_{i-1}의 1번 슬롯에 있음. CNode_i의 2번
            // 슬롯에는 TCB의 원본이 있고, 그 TCB의 묶인 슬롯에는 CNode_i와 CNode_i의
            // 3번 슬롯에 있는 주소 공간의 사본이 있음
            let mut holder = root.add(10);
            let mut top = std::ptr::null_mut();
            for i in 0..DEPTH {
                let (_, c) = w.make(ut, root.add(20), ObjKind::CNode);
                let (_, t) = w.make(ut, c.add(2), ObjKind::Tcb);
                let (_, _) = w.make(ut, c.add(3), ObjKind::AddrSpace);
                copy_pair_bound(root.add(20), t.add(1), c.add(3), t.add(2)).unwrap();
                move_cap(root.add(20), holder).unwrap();
                if i == 0 {
                    top = holder;
                }
                holder = c.add(1);
            }
            w.check();
            let before = w.finalized;
            delete(top, &mut w).unwrap();
            w.check();
            assert_eq!(w.finalized - before, 3 * DEPTH as u64);
            assert_eq!(w.torn.len(), DEPTH);
            assert!(!has_descendants(ut));
        }
    });
}

/// 위의 무작위 모형 검사에 자기 참조를 노리는 연산 둘을 더한 것입니다. 컨테이너의
/// 원본을 그 컨테이너 안에 넣는 것과, untyped를 CNode 안에 넣는 것입니다(그
/// untyped에서 떼어 만든 CNode일 때가 많음). 씨앗과 회차도 다릅니다.
#[test]
fn random_sequences_with_self_reference_keep_every_invariant() {
    let mut finalized = 0;
    let mut selfs = 0;
    let (mut splits, mut nested, mut child_objs, mut child_reused) = (0, 0, 0, 0);
    for seed in [0x9E37_79B9_7F4A_7C15u64, 0xD1B5_4A32_D192_ED03, 0x1234_5678_9ABC_DEF1, 0x0F0F_1E1E_2D2D_3C3C] {
        let mut rng = Rng(seed);
        for round in 0..250 {
            let granule = if round % 2 == 0 { 4096 } else { 16384 };
            let mut w = World::new(granule, &mut rng);
            for _ in 0..300 {
                if rng.below(9) == 0 {
                    // 컨테이너의 원본을 자기 안에 넣음(또는 untyped를 아무 CNode에나 넣음)
                    let mut cands = Vec::new();
                    for &(base, n) in w.containers.values().filter(|c| c.1 != TCB_N) {
                        for i in 1..n {
                            let s = unsafe { base.add(i) };
                            if let Some(e) = unsafe { read(s) }.unwrap() {
                                match e.cap {
                                    Cap::CNode { base: pa, .. } if e.original => {
                                        if let Some(&(arr, m)) = w.containers.get(&pa) {
                                            cands.push((s, arr, m));
                                        }
                                    }
                                    Cap::Untyped { .. } => {
                                        // 루트가 아닌 살아 있는 CNode 아무거나
                                        for (&pa, &(arr, m)) in w.containers.iter() {
                                            if m != TCB_N && pa != BOOT.cnode {
                                                cands.push((s, arr, m));
                                                break;
                                            }
                                        }
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }
                    if !cands.is_empty() {
                        let (s, arr, m) = cands[rng.below(cands.len() as u64) as usize];
                        let d = unsafe { arr.add(1 + rng.below(m as u64 - 1) as usize) };
                        if unsafe { move_cap(s, d) }.is_ok() {
                            selfs += 1;
                        }
                    }
                } else {
                    w.step(&mut rng);
                }
                w.check();
            }
            finalized += w.finalized;
            splits += w.splits;
            nested += w.nested;
            child_objs += w.child_objs;
            child_reused += w.child_reused;
        }
    }
    assert!(finalized > 5_000, "only {finalized} finalized");
    assert!(splits > 600, "only {splits} splits succeeded");
    assert!(nested > 90, "only {nested} splits cut a child again");
    assert!(child_objs > 700, "only {child_objs} objects came from a child untyped");
    assert!(child_reused > 150, "only {child_reused} retypes reused a child's memory");
    assert!(selfs > 300, "only {selfs} self-parking moves happened");
}

/// 온전한 그래뉼이 없는 untyped에서는 아무것도 만들 수 없고, 메모리를 준비하는
/// 콜백에도 닿지 않습니다. 커널은 그런 틈을 untyped로 넘기지 않지만, 넘어왔다고
/// 해도 이 층에서 막힙니다.
#[test]
fn an_untyped_without_a_whole_granule_never_yields_an_object() {
    let mut rng = Rng(0x5DEE_CE66_D1CE_4E5B);
    let mut tried = 0;
    for g in [4096u64, 16384] {
        for _ in 0..4000 {
            // 구간 안에 그래뉼 경계에 맞는 그래뉼이 하나도 없게 시작과 크기를 고름
            let page = 0x4000_0000 + rng.below(1 << 20) * g;
            let off = 1 + rng.below(g - 1);
            let base = page + off;
            let size = 1 + rng.below(2 * g - off - 1);
            assert_eq!(r(base, size).whole(g), None);
            tried += 1;
            let c = node(8);
            unsafe {
                insert_root(c.add(1), Cap::Untyped { base, size, used: 0 }).unwrap();
                for kind in [ObjKind::Frame, ObjKind::PageTable, ObjKind::Tcb, ObjKind::Endpoint, ObjKind::CNode, ObjKind::AddrSpace] {
                    let r = retype(c.add(1), c.add(2), kind, g, |_| panic!("prep reached for a gap without a granule"));
                    assert_eq!(r, Err(CapError::Exhausted));
                }
                assert_eq!(copy(c.add(1), c.add(2), rights::ALL, 0, false), Err(CapError::NotCopyable));
                assert_eq!(cap_at(c, 1), Cap::Untyped { base, size, used: 0 });
            }
        }
    }
    assert!(tried > 4000, "only {tried} gaps without a granule were tried");
}
