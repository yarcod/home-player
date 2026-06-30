// Thin re-export of RealIpidTransport from core.
// desktop run() constructs it via this path; Plan E's Android entry point uses
// its own transport and never touches this module.
pub use home_player_shell_core::ipid_real::RealIpidTransport;
