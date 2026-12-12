// k0-plan-gen이 system.toml에서 만든 파일이며 손으로 고치지 않음
// schema 1, features: vault vault-ed25519 console-input terminal
pub const PLAN: k0_plan::Plan = k0_plan::Plan {
    version: 1,
    supervise: k0_plan::Supervise {
        backoff: k0_plan::List::new([1, 4, 16], 0),
        period_ticks: 2,
        poll_wait_ticks: 1,
        vault_follows_terminal: true,
    },
    shared: k0_plan::List::new([
        k0_plan::Shared { kind: k0_plan::Kind::Endpoint, root_va: 0x0, wipe_after: None, wipe_va: 0x0 },
        k0_plan::Shared { kind: k0_plan::Kind::Frame, root_va: 0x0, wipe_after: Some(1), wipe_va: 0x201e4000 },
        k0_plan::Shared { kind: k0_plan::Kind::Frame, root_va: 0x201e0000, wipe_after: None, wipe_va: 0x0 },
    ], k0_plan::Shared::NONE),
    services: k0_plan::List::new([
        k0_plan::Service {
            role: k0_plan::Role::Terminal,
            slab_granules: 16,
            stack_va: 0x520000,
            stack_size: 0x8000,
            erase_on_retire: false,
            reseed_on_restart: false,
            grants: k0_plan::List::new([
                k0_plan::Grant { slot: 1, from: k0_plan::Source::Console, rights: 0x3, badge: 0x0 },
                k0_plan::Grant { slot: 2, from: k0_plan::Source::Shared(0), rights: 0x2, badge: 0xe000000000000 },
            ], k0_plan::Grant::NONE),
            maps: k0_plan::List::new([
                k0_plan::Map { frame: 1, va: 0x5c0000, write: false },
            ], k0_plan::Map::NONE),
        },
        k0_plan::Service {
            role: k0_plan::Role::Vault,
            slab_granules: 16,
            stack_va: 0x520000,
            stack_size: 0x8000,
            erase_on_retire: true,
            reseed_on_restart: false,
            grants: k0_plan::List::new([
                k0_plan::Grant { slot: 1, from: k0_plan::Source::Shared(0), rights: 0x1, badge: 0x0 },
            ], k0_plan::Grant::NONE),
            maps: k0_plan::List::new([
                k0_plan::Map { frame: 2, va: 0x540000, write: false },
                k0_plan::Map { frame: 1, va: 0x590000, write: true },
            ], k0_plan::Map::NONE),
        },
    ], k0_plan::Service::NONE),
};
pub const TERMINAL_SLAB_GRANULES: u64 = 16;
pub const TERMINAL_STACK_VA: u64 = 0x520000;
pub const TERMINAL_STACK_SIZE: u64 = 0x8000;
pub const TERMINAL_GRANT_CONSOLE_SLOT: u64 = 1;
pub const TERMINAL_GRANT_CONSOLE_BADGE: u64 = 0x0;
pub const TERMINAL_GRANT_VAULT_EP_SLOT: u64 = 2;
pub const TERMINAL_GRANT_VAULT_EP_BADGE: u64 = 0xe000000000000;
pub const TERMINAL_MAP_OP_RESP_VA: u64 = 0x5c0000;
pub const VAULT_SLAB_GRANULES: u64 = 16;
pub const VAULT_STACK_VA: u64 = 0x520000;
pub const VAULT_STACK_SIZE: u64 = 0x8000;
pub const VAULT_GRANT_VAULT_EP_SLOT: u64 = 1;
pub const VAULT_GRANT_VAULT_EP_BADGE: u64 = 0x0;
pub const VAULT_MAP_ADMIN_REQ_VA: u64 = 0x540000;
pub const VAULT_MAP_OP_RESP_VA: u64 = 0x590000;
pub const VAULT_EP_ROOT_BADGE_0: u64 = 0xad000000000000;
pub const OP_RESP_WIPE_VA: u64 = 0x201e4000;
pub const ADMIN_REQ_ROOT_VA: u64 = 0x201e0000;
