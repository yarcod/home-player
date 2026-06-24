/// `RealIpidTransport` — the single real IPID transport.
///
/// Backed by the `ipid-ipc` gRPC daemon client (spec R3/R9).
/// There is NO `ipid_node` / `DirectController`; one crate only.
///
/// # Integration gate
///
/// Before wiring the real calls, run:
/// ```bash
/// cargo doc -p ipid-ipc --no-deps --open
/// ```
/// Inspect the daemon-client type (e.g. `DaemonController`), its constructor
/// (→ `connect`), and its endpoint-resolution method (→ `backend_base_url`).
/// Record the confirmed type/method names inline here, then replace the
/// `Err(IpidError::Unavailable("ipid-ipc wiring pending integration"))` stubs
/// with real calls.  Until that step is done the shell degrades gracefully:
/// callers receive `Err` and exit cleanly; nothing panics.
///
/// TODO(ipid-ipc integration gate): replace the two stubs below with real
/// `ipid-ipc` calls once `cargo doc -p ipid-ipc` confirms the surface.

use async_trait::async_trait;

use crate::ipid::{assemble_base_url, IpidError, IpidTransport};

/// The single real IPID transport, backed by the `ipid-ipc` gRPC daemon client.
#[derive(Debug)]
pub struct RealIpidTransport {
    // TODO(ipid-ipc integration gate): replace with the confirmed ipid-ipc
    // daemon-client handle (e.g. `DaemonController`).  Until then we keep only
    // `backend_did` so the struct is non-empty and the stubs are reachable.
    #[allow(dead_code)]
    backend_did: String,
}

impl RealIpidTransport {
    /// Connect to the IPID daemon and prepare to resolve `backend_did`.
    ///
    /// `daemon_endpoint` — the ipid-ipc daemon IPC address (e.g. the embedded
    /// sidecar socket on Android).  `backend_did` — the home backend's DID:IP.
    ///
    /// Returns `Err(IpidError::Unavailable)` until the `cargo doc -p ipid-ipc`
    /// integration gate is cleared; never panics.
    pub async fn connect(daemon_endpoint: &str, backend_did: &str) -> Result<Self, IpidError> {
        // TODO(ipid-ipc integration gate): wire to the real ipid-ipc
        // daemon-client constructor confirmed via `cargo doc -p ipid-ipc`.
        let _ = (daemon_endpoint, backend_did);
        Err(IpidError::Unavailable(
            "ipid-ipc wiring pending integration".into(),
        ))
    }

    /// Constructor for tests: build a `RealIpidTransport` directly without
    /// going through the integration gate.
    #[cfg(test)]
    fn new_for_test(backend_did: &str) -> Self {
        Self {
            backend_did: backend_did.into(),
        }
    }
}

#[async_trait]
impl IpidTransport for RealIpidTransport {
    fn local_did(&self) -> String {
        // TODO(ipid-ipc integration gate): return the local DID from the
        // connected ipid-ipc daemon client.
        String::new()
    }

    async fn backend_base_url(&self) -> Result<String, IpidError> {
        // TODO(ipid-ipc integration gate): call the ipid-ipc endpoint-
        // resolution method, then pass the resolved host/port through
        // `assemble_base_url(host, port)`.
        let _ = assemble_base_url; // reused once the endpoint resolves
        Err(IpidError::Unavailable(
            "ipid-ipc wiring pending integration".into(),
        ))
    }
}

// ── Tests ──────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    /// `connect()` must return Err, not panic — shell degrades gracefully.
    #[tokio::test]
    async fn connect_returns_err_not_panic() {
        let result = RealIpidTransport::connect("unix:///tmp/ipid.sock", "did:ip:backend").await;
        assert!(
            matches!(result, Err(IpidError::Unavailable(ref msg)) if msg.contains("ipid-ipc wiring pending integration")),
            "expected Unavailable stub error, got: {result:?}"
        );
    }

    /// `backend_base_url()` must return Err, not panic — symmetric to `connect_returns_err_not_panic`.
    #[tokio::test]
    async fn backend_base_url_returns_err_not_panic() {
        let transport = RealIpidTransport::new_for_test("did:ip:backend");
        let result = transport.backend_base_url().await;
        assert!(
            matches!(result, Err(IpidError::Unavailable(ref msg)) if msg.contains("ipid-ipc wiring pending integration")),
            "expected Unavailable stub error, got: {result:?}"
        );
    }
}
