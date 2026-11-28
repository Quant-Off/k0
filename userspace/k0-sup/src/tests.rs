use super::*;

/// 폴 사이에 서비스가 한 일과, 감독자가 시킨 일을 기록하는 모형입니다.
#[derive(Default)]
struct Mock {
    /// 지금 끝나 있는 서비스
    term_ended: bool,
    vault_ended: bool,
    /// 입력 경로가 없음
    no_input: bool,
    /// 불린 순서대로의 기록
    log: Vec<Call>,
    lines: Vec<Line>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    Ended(Id),
    Input,
    Retire(Id),
    Rebuild(Id),
}

impl Host for Mock {
    fn ended(&mut self, id: Id) -> bool {
        self.log.push(Call::Ended(id));
        match id {
            Id::Terminal => self.term_ended,
            Id::Vault => self.vault_ended,
        }
    }

    fn input_present(&mut self) -> bool {
        self.log.push(Call::Input);
        !self.no_input
    }

    fn retire(&mut self, id: Id) {
        self.log.push(Call::Retire(id));
    }

    fn rebuild(&mut self, id: Id) {
        self.log.push(Call::Rebuild(id));
        // 다시 만든 태스크는 살아 있음
        match id {
            Id::Terminal => self.term_ended = false,
            Id::Vault => self.vault_ended = false,
        }
    }

    fn line(&mut self, line: Line) {
        self.lines.push(line);
    }
}

impl Mock {
    fn count(&self, call: Call) -> usize {
        self.log.iter().filter(|c| **c == call).count()
    }

    /// 지금까지의 기록을 비우고 돌려줌
    fn take(&mut self) -> (Vec<Call>, Vec<Line>) {
        (std::mem::take(&mut self.log), std::mem::take(&mut self.lines))
    }
}

fn text(line: Line) -> String {
    let mut s = String::new();
    line.write(|piece| s.push_str(piece));
    s
}

const T: Id = Id::Terminal;
const V: Id = Id::Vault;

#[test]
fn a_service_that_stays_up_is_left_alone() {
    let mut sup = Supervisor::new(LIMITS, true);
    let mut m = Mock::default();
    for _ in 0..1000 {
        assert!(sup.poll(&mut m));
    }
    // 폴마다 끝났는지만 물음. 회수도, 다시 만들기도, 줄도, 입력 질문도 없음
    assert_eq!(m.log.len(), 2000);
    assert_eq!((m.count(Call::Ended(T)), m.count(Call::Ended(V))), (1000, 1000));
    assert!(m.lines.is_empty());
    assert_eq!((sup.state(T), sup.state(V)), (State::Up, State::Up));
    assert_eq!((sup.restarts(T), sup.restarts(V)), (0, 0));
}

#[test]
fn an_ended_service_is_retired_at_once_and_rebuilt_after_its_backoff() {
    for id in [T, V] {
        let mut sup = Supervisor::new(Limits { backoff: &[3], period: 2 }, true);
        let mut m = Mock::default();
        let other = if id == T { V } else { T };
        match id {
            Id::Terminal => m.term_ended = true,
            Id::Vault => m.vault_ended = true,
        }
        // 끝난 것을 본 폴: 그 자리에서 회수하고 기다리기 시작함
        assert!(sup.poll(&mut m));
        let (log, lines) = m.take();
        assert!(log.contains(&Call::Retire(id)) && !log.contains(&Call::Rebuild(id)));
        assert!(!log.contains(&Call::Retire(other)));
        assert_eq!(lines, [Line::Restart { id, restart: 1, of: 1, ticks: 6 }]);
        assert_eq!(sup.state(id), State::Wait(3));
        // 그 뒤 두 번의 폴에서는 그 서비스에 대해 아무 일도 하지 않음
        for left in [2, 1] {
            assert!(sup.poll(&mut m));
            let (log, lines) = m.take();
            assert_eq!(log, [Call::Ended(other)]);
            assert!(lines.is_empty());
            assert_eq!(sup.state(id), State::Wait(left));
        }
        // 세 번째 폴에서 다시 만듦
        assert!(sup.poll(&mut m));
        let (log, lines) = m.take();
        assert_eq!(log.iter().filter(|c| **c == Call::Rebuild(id)).count(), 1);
        assert!(!log.contains(&Call::Retire(id)));
        assert_eq!(lines, [Line::Started(id)]);
        assert_eq!((sup.state(id), sup.restarts(id)), (State::Up, 1));
        // 다시 만든 것은 다시 폴마다 물음
        assert!(sup.poll(&mut m));
        assert!(m.log.contains(&Call::Ended(id)));
    }
}

#[test]
fn the_backoff_grows_with_every_restart() {
    let mut sup = Supervisor::new(LIMITS, false);
    let mut m = Mock::default();
    let mut waits = Vec::new();
    for _ in 0..3 {
        m.term_ended = true;
        let mut polls = 0;
        // 끝난 것을 본 폴을 0으로 세고, 다시 만든 폴까지의 거리를 잼
        while m.count(Call::Rebuild(T)) == 0 {
            assert!(sup.poll(&mut m));
            polls += 1;
        }
        waits.push(polls - 1);
        m.take();
    }
    assert_eq!(waits, [1, 4, 16]);
    assert_eq!(sup.restarts(T), 3);
    // 줄에 적는 수는 폴 수에 주기를 곱한 틱 수
    let mut sup = Supervisor::new(LIMITS, false);
    let mut m = Mock::default();
    for want in [2, 8, 32] {
        m.term_ended = true;
        while m.count(Call::Rebuild(T)) == 0 {
            sup.poll(&mut m);
        }
        let (_, lines) = m.take();
        let Line::Restart { ticks, of, .. } = lines[0] else {
            panic!("the first line of a restart is {:?}", lines[0])
        };
        assert_eq!((ticks, of), (want, 3));
    }
}

#[test]
fn the_budget_ends_in_a_final_state() {
    let mut sup = Supervisor::new(Limits { backoff: &[1, 1], period: 2 }, false);
    let mut m = Mock::default();
    for _ in 0..2 {
        m.term_ended = true;
        assert!(sup.poll(&mut m));
        assert!(sup.poll(&mut m));
        assert_eq!(sup.state(T), State::Up);
    }
    m.take();
    // 세 번째로 끝나면 회수는 하되 다시 띄우지 않고 감독이 끝남
    m.term_ended = true;
    assert!(!sup.poll(&mut m));
    let (log, lines) = m.take();
    assert_eq!(log, [Call::Ended(T), Call::Retire(T), Call::Input]);
    assert_eq!(lines, [Line::NotAgain(T, Why::Spent), Line::Over]);
    assert_eq!((sup.state(T), sup.restarts(T)), (State::Down(Why::Spent), 2));
    assert!(sup.is_over());
}

#[test]
fn a_terminal_without_input_goes_down_without_using_budget() {
    let mut sup = Supervisor::new(LIMITS, false);
    let mut m = Mock { term_ended: true, no_input: true, ..Mock::default() };
    assert!(!sup.poll(&mut m));
    let (log, lines) = m.take();
    // 끝난 것은 회수하고, 그 뒤에 입력 경로를 물음
    assert_eq!(log, [Call::Ended(T), Call::Retire(T), Call::Input]);
    assert_eq!(lines, [Line::NotAgain(T, Why::NoInput), Line::Over]);
    assert_eq!((sup.state(T), sup.restarts(T)), (State::Down(Why::NoInput), 0));
}

#[test]
fn the_input_is_asked_again_before_the_rebuild() {
    let mut sup = Supervisor::new(Limits { backoff: &[4], period: 2 }, false);
    let mut m = Mock { term_ended: true, ..Mock::default() };
    assert!(sup.poll(&mut m));
    assert_eq!(m.count(Call::Input), 1);
    // 기다리는 동안에는 묻지 않음
    for _ in 0..3 {
        assert!(sup.poll(&mut m));
    }
    assert_eq!(m.count(Call::Input), 1);
    // 그사이 입력 경로가 꺼졌으면 다시 만들지 않음. 쓴 횟수는 되돌리지 않음
    m.no_input = true;
    assert!(!sup.poll(&mut m));
    assert_eq!((m.count(Call::Input), m.count(Call::Rebuild(T))), (2, 0));
    assert_eq!(m.lines.last(), Some(&Line::Over));
    assert_eq!(m.lines[m.lines.len() - 2], Line::NotAgain(T, Why::NoInput));
    assert_eq!((sup.state(T), sup.restarts(T)), (State::Down(Why::NoInput), 1));
}

#[test]
fn the_input_is_not_asked_while_the_terminal_is_up() {
    // 살아 있는 터미널이 받을 입력을 감독자가 가져가면 안 됨
    let mut sup = Supervisor::new(LIMITS, true);
    let mut m = Mock::default();
    for round in 0..200 {
        // 볼트만 가끔 끝남
        m.vault_ended = round % 50 == 7;
        sup.poll(&mut m);
    }
    assert_eq!(sup.state(T), State::Up);
    assert!(m.count(Call::Retire(V)) >= 3);
    assert_eq!(m.count(Call::Input), 0);
}

#[test]
fn down_ignores_everything() {
    let mut sup = Supervisor::new(Limits { backoff: &[], period: 2 }, true);
    let mut m = Mock { term_ended: true, ..Mock::default() };
    assert!(!sup.poll(&mut m));
    m.take();
    // 내려간 뒤에는 무엇이 어떻게 되든 묻지도 시키지도 알리지도 않음
    for i in 0..100 {
        m.term_ended = i % 2 == 0;
        m.vault_ended = i % 3 == 0;
        m.no_input = i % 5 == 0;
        assert!(!sup.poll(&mut m));
    }
    assert!(m.log.is_empty() && m.lines.is_empty());
    assert!(matches!((sup.state(T), sup.state(V)), (State::Down(_), State::Down(_))));
}

#[test]
fn the_two_services_keep_separate_budgets() {
    let mut sup = Supervisor::new(Limits { backoff: &[1, 1, 1], period: 2 }, true);
    let mut m = Mock::default();
    // 볼트만 상한까지 다시 띄움
    for _ in 0..3 {
        m.vault_ended = true;
        assert!(sup.poll(&mut m));
        assert!(sup.poll(&mut m));
    }
    assert_eq!((sup.restarts(V), sup.restarts(T)), (3, 0));
    m.vault_ended = true;
    assert!(sup.poll(&mut m), "the terminal is still supervised");
    assert_eq!(sup.state(V), State::Down(Why::Spent));
    assert_eq!(m.lines.last(), Some(&Line::NotAgain(V, Why::Spent)));
    // 터미널의 한도는 그대로 남아 있음
    for used in 1..=3 {
        m.term_ended = true;
        assert!(sup.poll(&mut m));
        assert!(sup.poll(&mut m));
        assert_eq!((sup.state(T), sup.restarts(T)), (State::Up, used));
    }
}

#[test]
fn a_living_vault_is_stopped_and_erased_when_the_terminal_is_down_for_good() {
    // 터미널이 한도를 다 쓴 경우와 입력 경로가 없어진 경우
    for no_input in [false, true] {
        let mut sup = Supervisor::new(Limits { backoff: &[], period: 2 }, true);
        let mut m = Mock { term_ended: true, no_input, ..Mock::default() };
        assert!(!sup.poll(&mut m));
        let (log, lines) = m.take();
        // 같은 폴에서 볼트를 내리고 지움. 볼트에게는 끝났는지 묻지도 않음
        assert_eq!(log, [Call::Ended(T), Call::Retire(T), Call::Input, Call::Retire(V)]);
        let why = if no_input { Why::NoInput } else { Why::Spent };
        assert_eq!(lines, [Line::NotAgain(T, why), Line::Stopped, Line::Over]);
        assert_eq!(sup.state(V), State::Down(Why::NoTerminal));
        assert!(sup.is_over());
    }
}

#[test]
fn a_vault_that_waits_is_not_rebuilt_when_the_terminal_goes_down() {
    let mut sup = Supervisor::new(Limits { backoff: &[5], period: 2 }, true);
    let mut m = Mock { vault_ended: true, ..Mock::default() };
    assert!(sup.poll(&mut m));
    assert_eq!(sup.state(V), State::Wait(5));
    m.take();
    // 볼트가 기다리는 동안 터미널이 한 번 다시 뜨고, 또 끝나 한도를 다 씀
    m.term_ended = true;
    assert!(sup.poll(&mut m));
    for _ in 0..5 {
        sup.poll(&mut m);
    }
    assert_eq!((sup.state(T), sup.state(V)), (State::Up, State::Up));
    m.take();
    m.vault_ended = true;
    assert!(sup.poll(&mut m));
    assert_eq!(sup.state(V), State::Down(Why::Spent));
    m.take();
    let mut sup = Supervisor::new(Limits { backoff: &[5], period: 2 }, true);
    m.vault_ended = true;
    m.term_ended = false;
    assert!(sup.poll(&mut m));
    m.take();
    // 이번에는 볼트가 기다리는 중에 터미널이 완전히 내려감
    m.term_ended = true;
    m.no_input = true;
    assert!(!sup.poll(&mut m));
    let (log, lines) = m.take();
    // 볼트는 이미 회수하고 지운 자리라 다시 회수하지 않고, 다시 만들지도 않음
    assert_eq!(log, [Call::Ended(T), Call::Retire(T), Call::Input]);
    assert_eq!(
        lines,
        [Line::NotAgain(T, Why::NoInput), Line::NotAgain(V, Why::NoTerminal), Line::Over]
    );
    assert_eq!(sup.state(V), State::Down(Why::NoTerminal));
}

#[test]
fn a_vault_that_ended_is_always_retired() {
    // 한도가 없어도, 터미널이 같은 폴에서 내려가도, 끝난 볼트의 자리는 회수됨
    let mut sup = Supervisor::new(Limits { backoff: &[], period: 2 }, true);
    let mut m = Mock { vault_ended: true, ..Mock::default() };
    assert!(sup.poll(&mut m));
    assert_eq!(m.count(Call::Retire(V)), 1);
    assert_eq!(m.lines, [Line::NotAgain(V, Why::Spent)]);

    let mut sup = Supervisor::new(Limits { backoff: &[], period: 2 }, true);
    let mut m = Mock { vault_ended: true, term_ended: true, ..Mock::default() };
    assert!(!sup.poll(&mut m));
    assert_eq!(m.count(Call::Retire(V)), 1);
    assert_eq!(m.count(Call::Rebuild(V)), 0);
}

#[test]
fn supervision_is_over_once_and_only_when_everything_is_down() {
    let mut sup = Supervisor::new(Limits { backoff: &[2], period: 2 }, true);
    let mut m = Mock::default();
    // 기다리는 서비스가 있으면 끝난 것이 아님
    m.term_ended = true;
    assert!(sup.poll(&mut m));
    assert!(!sup.is_over() && !m.lines.contains(&Line::Over));
    assert!(sup.poll(&mut m));
    assert!(sup.poll(&mut m));
    assert_eq!(sup.state(T), State::Up);
    m.term_ended = true;
    assert!(!sup.poll(&mut m));
    for _ in 0..10 {
        assert!(!sup.poll(&mut m));
    }
    assert_eq!(m.lines.iter().filter(|l| **l == Line::Over).count(), 1);
    assert_eq!(m.lines.last(), Some(&Line::Over));
}

#[test]
fn an_image_without_a_vault_supervises_only_the_terminal() {
    let mut sup = Supervisor::new(LIMITS, false);
    let mut m = Mock { vault_ended: true, ..Mock::default() };
    for _ in 0..50 {
        assert!(sup.poll(&mut m));
    }
    assert_eq!(sup.state(V), State::Absent);
    assert!(m.log.iter().all(|c| *c == Call::Ended(T)));
    assert!(m.lines.is_empty());
    m.term_ended = true;
    m.no_input = true;
    assert!(!sup.poll(&mut m));
    assert_eq!(m.lines, [Line::NotAgain(T, Why::NoInput), Line::Over]);
    assert!(m.log.iter().all(|c| !matches!(c, Call::Retire(Id::Vault) | Call::Rebuild(Id::Vault))));
}

#[test]
fn a_backoff_of_zero_rebuilds_in_the_same_poll() {
    // 부팅 자가 시험이 쓰는 한도: 기다림 없이 두 번
    let mut sup = Supervisor::new(Limits { backoff: &[0, 0], period: 2 }, true);
    let mut m = Mock::default();
    for (id, restart) in [(T, 1), (V, 1), (T, 2), (V, 2)] {
        match id {
            Id::Terminal => m.term_ended = true,
            Id::Vault => m.vault_ended = true,
        }
        assert!(sup.poll(&mut m));
        let (log, lines) = m.take();
        let at = |c: Call| log.iter().position(|x| *x == c).unwrap();
        assert!(at(Call::Ended(id)) < at(Call::Retire(id)) && at(Call::Retire(id)) < at(Call::Rebuild(id)));
        assert_eq!(lines, [Line::Restart { id, restart, of: 2, ticks: 0 }, Line::Started(id)]);
        assert_eq!((sup.state(id), sup.restarts(id)), (State::Up, restart));
    }
}

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }
}

#[test]
fn no_history_gives_more_rebuilds_than_the_budget() {
    let tables: [&'static [u32]; 5] = [&[], &[0], &[1, 4, 16], &[0, 0, 0, 0], &[2, 1, 3, 1, 2]];
    let mut rng = Rng(0x243F_6A88_85A3_08D3);
    let (mut rebuilds, mut overs) = (0, 0);
    for round in 0..4000 {
        let backoff = tables[round % tables.len()];
        let vault = rng.below(4) != 0;
        let mut sup = Supervisor::new(Limits { backoff, period: 2 }, vault);
        let mut m = Mock::default();
        let mut alive = true;
        for _ in 0..(20 + rng.below(200)) {
            // 살아 있는 서비스는 아무 때나 끝나고, 입력 경로는 가끔 꺼졌다 켜짐
            if rng.below(3) == 0 {
                m.term_ended = true;
            }
            if rng.below(4) == 0 {
                m.vault_ended = true;
            }
            m.no_input = rng.below(40) == 0;
            let before = (sup.state(T), sup.state(V));
            let more = sup.poll(&mut m);
            assert_eq!(more, !sup.is_over());
            // 한 번 끝난 감독은 다시 살아나지 않음
            assert!(alive || !more, "supervision came back to life");
            alive = more;
            // 내려간 서비스는 내려간 채로 있음
            for (id, was) in [(T, before.0), (V, before.1)] {
                if matches!(was, State::Down(_) | State::Absent) {
                    assert_eq!(sup.state(id), was);
                }
            }
        }
        let budget = backoff.len();
        for id in [T, V] {
            let built = m.count(Call::Rebuild(id));
            assert!(built <= budget, "{built} rebuilds of {id:?} with a budget of {budget}");
            assert!(built <= sup.restarts(id) as usize && sup.restarts(id) as usize <= budget);
            // 회수는 시작한 횟수를 넘지 않음(처음 시작 한 번과 다시 만든 횟수)
            assert!(m.count(Call::Retire(id)) <= built + 1);
            rebuilds += built;
        }
        if !vault {
            assert!(m.log.iter().all(|c| !matches!(c, Call::Ended(Id::Vault) | Call::Retire(Id::Vault))));
        }
        // 볼트는 터미널이 내려간 뒤로는 다시 만들어지지 않음
        if let Some(down) = m.lines.iter().position(|l| matches!(l, Line::NotAgain(Id::Terminal, _))) {
            assert!(!m.lines[down..].contains(&Line::Started(V)));
        }
        let over = m.lines.iter().filter(|l| **l == Line::Over).count();
        assert_eq!(over, usize::from(sup.is_over()));
        overs += over;
    }
    assert!(rebuilds > 3_000 && overs > 1_000, "only {rebuilds} rebuilds and {overs} ends");
}

/// 부팅 시험 스크립트(`tools/qemu-boot-test.sh`)가 실패로 읽는 낱말들입니다.
/// 그 스크립트의 `fail_re`와 같아야 합니다.
const FAIL_WORDS: [&str; 14] = [
    "root: FAIL",
    "k0: EXCEPTION",
    "k0: PANIC",
    "k0: FATAL",
    "k0: UNEXPECTED",
    "rejected",
    "failed",
    "check fail",
    "k0: all tasks",
    "corrupt",
    "overflow",
    "no frame window",
    "too many root task segments",
    "k0-loader: refused",
];

fn every_line() -> Vec<Line> {
    let mut all = vec![Line::Stopped, Line::Over];
    for id in [T, V] {
        all.push(Line::Started(id));
        for why in [Why::NoInput, Why::Spent, Why::NoTerminal] {
            all.push(Line::NotAgain(id, why));
        }
        for (restart, of, ticks) in [(1, 3, 2), (2, 3, 8), (3, 3, 32), (1, 2, 0), (10, 4_294_967_295, 1_000_000)] {
            all.push(Line::Restart { id, restart, of, ticks });
        }
    }
    all
}

#[test]
fn no_line_looks_like_a_failure_to_the_boot_harness() {
    for line in every_line() {
        let s = text(line);
        for word in FAIL_WORDS {
            assert!(!s.contains(word), "{s:?} contains {word:?}");
        }
        // 한 줄이고, 루트 태스크의 줄이며, 콘솔 필터가 바꾸지 않는 글자뿐임
        assert!(s.starts_with("root: ") && s.ends_with('\n'), "{s:?}");
        let body = &s[..s.len() - 1];
        assert!(body.bytes().all(|b| (0x20..=0x7E).contains(&b)), "{s:?}");
        assert!(body.len() <= 96, "{s:?} is too long for a log line");
        // 부팅 시험이 순서대로 찾는 줄의 머리와 겹치지 않음
        for marker in ["root: service started", "root: vault seeded", "root: vault has no seed", "root: terminal wiring"] {
            assert!(!s.starts_with(marker), "{s:?} looks like {marker:?}");
        }
    }
}

#[test]
fn the_fail_words_match_the_boot_harness() {
    let script = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tools/qemu-boot-test.sh"))
        .expect("the boot test script is readable");
    let line = script
        .lines()
        .find_map(|l| l.strip_prefix("fail_re='"))
        .expect("the script defines fail_re");
    let words: Vec<&str> = line.trim_end_matches('\'').split('|').collect();
    assert_eq!(words, FAIL_WORDS);
}

#[test]
fn the_lines_read_as_written_in_the_documents() {
    assert_eq!(
        text(Line::Restart { id: T, restart: 1, of: 3, ticks: 2 }),
        "root: terminal ended, restart 1 of 3 after at least 2 ticks\n"
    );
    assert_eq!(
        text(Line::Restart { id: V, restart: 3, of: 3, ticks: 32 }),
        "root: vault ended and erased, restart 3 of 3 after at least 32 ticks\n"
    );
    assert_eq!(text(Line::Started(T)), "root: terminal started again\n");
    assert_eq!(text(Line::Started(V)), "root: vault started again without a key\n");
    assert_eq!(
        text(Line::NotAgain(T, Why::NoInput)),
        "root: terminal ended, no console input, not started again\n"
    );
    assert_eq!(
        text(Line::NotAgain(T, Why::Spent)),
        "root: terminal ended, restart budget spent, not started again\n"
    );
    assert_eq!(
        text(Line::NotAgain(V, Why::Spent)),
        "root: vault ended and erased, restart budget spent, not started again\n"
    );
    assert_eq!(
        text(Line::NotAgain(V, Why::NoTerminal)),
        "root: vault ended and erased, no terminal, not started again\n"
    );
    assert_eq!(text(Line::Stopped), "root: vault stopped and erased, no terminal\n");
    assert_eq!(text(Line::Over), "root: supervision over\n");
}

#[test]
fn numbers_are_written_in_decimal() {
    for v in [0u32, 1, 9, 10, 11, 99, 100, 101, 4096, 65_535, 1_000_000, u32::MAX - 1, u32::MAX] {
        let mut s = String::new();
        number(v, &mut |piece: &str| s.push_str(piece));
        assert_eq!(s, v.to_string());
    }
}
