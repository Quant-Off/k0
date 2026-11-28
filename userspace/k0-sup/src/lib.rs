//! 서비스(운영자 터미널과 키 볼트)를 감독하는 정책 크레이트입니다.
//!
//! # Features
//! 루트 태스크는 서비스를 시작한 뒤 일정한 주기로 [Supervisor::poll]을
//! 부릅니다. 이 함수가 서비스의 태스크가 끝났는지 묻고, 끝난 것을 회수하고,
//! 한도 안에서 다시 띄우고, 알릴 줄을 정합니다. 시스템 콜은 쓰지 않고 바깥과는
//! [Host] 트레이트로만 이어지므로, 부팅 자가 시험과 서비스의 폴 루프가 같은
//! 함수를 쓰고 정책 전체를 호스트에서 시험합니다. 할당도 가변 static도
//! `unsafe`도 없습니다.
//!
//! 정책은 다음과 같습니다.
//!
//! - 끝난 서비스는 그 폴에서 곧바로 회수합니다. 다시 띄우지 않을 때도
//!   회수합니다(볼트의 회수에는 메모리 소거가 들어 있음).
//! - 서비스마다 부팅당 다시 띄우는 횟수에 상한이 있고 채워지지 않습니다.
//!   k번째로 다시 띄우기 전에는 [Limits::backoff]의 k번째 값만큼 폴을
//!   기다립니다. 상한을 다 쓴 서비스는 재부팅까지 내려가 있습니다.
//! - 태스크가 왜 끝났는지는 쓰지 않습니다. 종료 코드와 끝나는 방식은 끝나는
//!   태스크가 고르는 값입니다.
//! - 터미널은 콘솔 입력 경로가 없으면 다시 띄우지 않고 한도도 쓰지 않습니다.
//!   입력 경로는 터미널이 끝난 것을 본 뒤와 다시 만들기 직전에만 묻습니다.
//!   살아 있는 터미널의 입력을 건드리지 않으려는 것입니다.
//! - 볼트를 부를 수 있는 태스크는 터미널뿐입니다. 터미널이 완전히 내려가면
//!   살아 있는 볼트도 그 폴에서 내리고 지웁니다. 쓸 태스크가 없는 키를
//!   메모리에 남기지 않습니다.
//! - 모든 서비스가 내려가면 한 줄을 남기고 감독이 끝납니다.
//!
//! 감독자가 서비스에 기대지 않게 하려고, 이 크레이트는 서비스에게 무엇도
//! 묻지 않습니다. 묻는 상대는 언제나 커널입니다([Host::ended],
//! [Host::input_present]).
//!
//! # Errors
//! 이 크레이트의 함수는 실패하지 않습니다. 회수나 다시 만들기가 실패했을 때
//! 무엇을 할지는 [Host]를 구현하는 쪽의 몫입니다(루트 태스크는 볼트의
//! 메모리를 지우기를 시도한 뒤 끝남).

#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]

#[cfg(test)]
mod tests;

/// 감독하는 서비스를 나타내는 열거형입니다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Id {
    /// 운영자 터미널
    Terminal,
    /// 키 볼트
    Vault,
}

/// 감독의 한도를 담는 구조체입니다.
///
/// 한도는 상수가 아니라 값입니다. 부팅 자가 시험은 기다림이 없는 한도로 같은
/// 함수를 돌립니다.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// k번째로 다시 띄우기 전에 기다리는 폴 수입니다. 길이가 곧 서비스마다
    /// 부팅당 다시 띄우는 횟수의 상한입니다. 0이면 끝난 것을 본 폴에서 바로
    /// 다시 만들고, n이면 그 폴에서 n번째 뒤의 폴에서 다시 만듭니다
    pub backoff: &'static [u32],
    /// 폴 한 주기의 틱 수. 알리는 줄에 적는 수에만 씁니다
    pub period: u32,
}

/// 서비스 모드에서 쓰는 한도입니다. 부팅당 3번, 끝난 것을 본 폴부터 적어도
/// 1, 4, 16폴(2, 8, 32틱) 뒤에 다시 띄웁니다.
pub const LIMITS: Limits = Limits {
    backoff: &[1, 4, 16],
    period: 2,
};

/// 서비스가 다시 뜨지 않는 이유를 나타내는 열거형입니다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// 콘솔 입력 경로가 없음(터미널)
    NoInput,
    /// 다시 띄우는 횟수의 상한을 다 씀
    Spent,
    /// 터미널이 완전히 내려가 부를 태스크가 없음(볼트)
    NoTerminal,
}

/// 서비스 하나의 상태를 나타내는 열거형입니다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// 이 이미지에 없는 서비스
    Absent,
    /// 시작돼 있음. 폴마다 끝났는지 물음
    Up,
    /// 회수했고, 이만큼의 폴 뒤에 다시 만듦(1이면 다음 폴)
    Wait(u32),
    /// 내려갔고 이 부팅에서는 다시 띄우지 않음
    Down(Why),
}

/// 감독자가 알리는 줄을 나타내는 열거형입니다.
///
/// 문구는 [Line::write]가 만듭니다. 부팅 시험 스크립트가 실패로 읽는 낱말은
/// 어느 줄에도 들어 있지 않습니다(호스트 시험이 확인함).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line {
    /// 끝난 서비스를 회수했고 다시 띄울 것임
    Restart {
        id: Id,
        /// 몇 번째로 다시 띄우는지(1부터)
        restart: u32,
        /// 상한
        of: u32,
        /// 그 전에 기다리는 최소 틱 수
        ticks: u32,
    },
    /// 서비스를 다시 띄웠음
    Started(Id),
    /// 끝난 서비스를 회수했고 다시 띄우지 않음
    NotAgain(Id, Why),
    /// 살아 있던 볼트를 내리고 지웠음(터미널이 완전히 내려감)
    Stopped,
    /// 모든 서비스가 내려가 감독이 끝남
    Over,
}

impl Line {
    /// 줄의 문구를 조각으로 내보내는 함수입니다. 줄 끝 문자까지 냅니다.
    ///
    /// # Arguments
    /// `out` - 조각을 차례로 받는 함수
    pub fn write(&self, mut out: impl FnMut(&str)) {
        let name = |id: Id| match id {
            Id::Terminal => "root: terminal ended",
            Id::Vault => "root: vault ended and erased",
        };
        match *self {
            Line::Restart { id, restart, of, ticks } => {
                out(name(id));
                out(", restart ");
                number(restart, &mut out);
                out(" of ");
                number(of, &mut out);
                out(" after at least ");
                number(ticks, &mut out);
                out(" ticks");
            }
            Line::Started(Id::Terminal) => out("root: terminal started again"),
            Line::Started(Id::Vault) => out("root: vault started again without a key"),
            Line::NotAgain(id, why) => {
                out(name(id));
                out(match why {
                    Why::NoInput => ", no console input, not started again",
                    Why::Spent => ", restart budget spent, not started again",
                    Why::NoTerminal => ", no terminal, not started again",
                });
            }
            Line::Stopped => out("root: vault stopped and erased, no terminal"),
            Line::Over => out("root: supervision over"),
        }
        out("\n");
    }
}

/// 수를 십진수로 내보내는 함수입니다.
fn number(mut v: u32, out: &mut impl FnMut(&str)) {
    const DIGITS: [&str; 10] = ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"];
    let mut place = 1u32;
    while v / place >= 10 {
        place *= 10;
    }
    loop {
        out(DIGITS[(v / place) as usize]);
        v %= place;
        if place == 1 {
            break;
        }
        place /= 10;
    }
}

/// 감독자가 바깥에 시키는 일을 나타내는 트레이트입니다.
///
/// 루트 태스크는 시스템 콜로 구현하고 호스트 시험은 기록하는 모형으로
/// 구현합니다. 어느 함수도 서비스의 응답을 기다리지 않아야 합니다.
pub trait Host {
    /// 서비스의 태스크가 끝났는지 묻는 함수입니다.
    ///
    /// 시작돼 있는 서비스마다 폴 한 번에 한 번 불립니다.
    fn ended(&mut self, id: Id) -> bool;

    /// 콘솔 입력 경로가 있는지 묻는 함수입니다.
    ///
    /// 터미널이 끝난 것을 보고 회수한 뒤와, 터미널을 다시 만들기 직전에만
    /// 불립니다. 터미널이 시작돼 있는 동안에는 불리지 않습니다.
    fn input_present(&mut self) -> bool;

    /// 서비스의 것을 전부 회수하는 함수입니다. 볼트는 메모리 소거까지 합니다.
    ///
    /// 끝난 서비스에도, 살아 있는 볼트를 내릴 때도 불립니다.
    fn retire(&mut self, id: Id);

    /// 회수한 자리에 서비스를 다시 만들어 시작하는 함수입니다.
    fn rebuild(&mut self, id: Id);

    /// 줄 하나를 알리는 함수입니다.
    fn line(&mut self, line: Line);
}

/// 서비스 하나의 장부입니다.
#[derive(Clone, Copy, Debug)]
struct Slot {
    state: State,
    /// 지금까지 다시 띄우기로 한 횟수
    used: u32,
}

/// 터미널과 볼트를 감독하는 상태 기계를 담는 구조체입니다.
#[derive(Clone, Copy, Debug)]
pub struct Supervisor {
    limits: Limits,
    term: Slot,
    vault: Slot,
    /// 감독이 끝났다는 줄을 이미 냈음
    over: bool,
}

impl Supervisor {
    /// 서비스가 막 시작된 상태의 감독자를 만드는 함수입니다.
    ///
    /// # Arguments
    /// `limits` - 다시 띄우는 한도
    /// `vault` - 이 이미지에 볼트가 있는지
    pub const fn new(limits: Limits, vault: bool) -> Self {
        Supervisor {
            limits,
            term: Slot { state: State::Up, used: 0 },
            vault: Slot {
                state: if vault { State::Up } else { State::Absent },
                used: 0,
            },
            over: false,
        }
    }

    /// 서비스의 상태를 주는 함수입니다.
    pub const fn state(&self, id: Id) -> State {
        match id {
            Id::Terminal => self.term.state,
            Id::Vault => self.vault.state,
        }
    }

    /// 서비스를 지금까지 다시 띄우기로 한 횟수를 주는 함수입니다.
    pub const fn restarts(&self, id: Id) -> u32 {
        match id {
            Id::Terminal => self.term.used,
            Id::Vault => self.vault.used,
        }
    }

    /// 감독할 서비스가 하나도 남지 않았는지 주는 함수입니다.
    pub const fn is_over(&self) -> bool {
        !matches!(self.term.state, State::Up | State::Wait(_))
            && !matches!(self.vault.state, State::Up | State::Wait(_))
    }

    /// 폴 한 번을 처리하는 함수입니다. 감독할 서비스가 남아 있으면 `true`
    ///
    /// 터미널을 먼저 봅니다. 터미널이 이 폴에서 완전히 내려가면 볼트도 같은
    /// 폴에서 내립니다. 감독이 끝나면 그 줄을 한 번만 냅니다.
    ///
    /// # Arguments
    /// `host` - 묻고 시킬 상대
    pub fn poll(&mut self, host: &mut impl Host) -> bool {
        self.step(Id::Terminal, host);
        if matches!(self.term.state, State::Down(_)) {
            match self.vault.state {
                // 볼트를 부를 수 있는 태스크가 없음: 키를 남기지 않음
                State::Up => {
                    host.retire(Id::Vault);
                    host.line(Line::Stopped);
                    self.vault.state = State::Down(Why::NoTerminal);
                }
                // 이미 회수하고 지운 자리
                State::Wait(_) => {
                    host.line(Line::NotAgain(Id::Vault, Why::NoTerminal));
                    self.vault.state = State::Down(Why::NoTerminal);
                }
                State::Absent | State::Down(_) => {}
            }
        } else {
            self.step(Id::Vault, host);
        }
        if self.is_over() && !self.over {
            self.over = true;
            host.line(Line::Over);
        }
        !self.is_over()
    }

    fn slot(&mut self, id: Id) -> &mut Slot {
        match id {
            Id::Terminal => &mut self.term,
            Id::Vault => &mut self.vault,
        }
    }

    /// 다시 띄워도 되는지 묻는 함수입니다. 터미널만 입력 경로를 묻습니다.
    fn wanted(id: Id, host: &mut impl Host) -> bool {
        match id {
            Id::Terminal => host.input_present(),
            Id::Vault => true,
        }
    }

    fn rebuild(&mut self, id: Id, host: &mut impl Host) {
        host.rebuild(id);
        host.line(Line::Started(id));
        self.slot(id).state = State::Up;
    }

    fn down(&mut self, id: Id, why: Why, host: &mut impl Host) {
        host.line(Line::NotAgain(id, why));
        self.slot(id).state = State::Down(why);
    }

    /// 서비스 하나의 폴 한 번을 처리하는 함수입니다.
    fn step(&mut self, id: Id, host: &mut impl Host) {
        let limits = self.limits;
        let Slot { state, used } = *self.slot(id);
        match state {
            State::Absent | State::Down(_) => {}
            State::Up => {
                if !host.ended(id) {
                    return;
                }
                // 끝난 것은 다시 띄우든 아니든 회수함
                host.retire(id);
                if !Self::wanted(id, host) {
                    return self.down(id, Why::NoInput, host);
                }
                let Some(&wait) = limits.backoff.get(used as usize) else {
                    return self.down(id, Why::Spent, host);
                };
                // 횟수는 다시 띄우기로 정한 때에 셈(성공했을 때가 아님)
                self.slot(id).used = used + 1;
                host.line(Line::Restart {
                    id,
                    restart: used + 1,
                    of: limits.backoff.len() as u32,
                    ticks: wait.saturating_mul(limits.period),
                });
                if wait == 0 {
                    self.rebuild(id, host);
                } else {
                    self.slot(id).state = State::Wait(wait);
                }
            }
            State::Wait(n) if n > 1 => self.slot(id).state = State::Wait(n - 1),
            State::Wait(_) => {
                // 기다리는 동안 입력 경로가 꺼졌을 수 있으므로 다시 물음
                if Self::wanted(id, host) {
                    self.rebuild(id, host);
                } else {
                    self.down(id, Why::NoInput, host);
                }
            }
        }
    }
}
