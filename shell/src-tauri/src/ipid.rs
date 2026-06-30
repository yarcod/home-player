// Thin re-export of the IPID seam from core.
// Plan E's Android entry point and tests import from here so the import path
// is stable across the workspace.
pub use home_player_shell_core::ipid::{assemble_base_url, IpidError, IpidTransport, OfflineTransport};
