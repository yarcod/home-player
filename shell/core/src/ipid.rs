/// IPID seam — spec R3/R9.
///
/// This module owns the single cross-plan `IpidTransport` trait and the
/// `IpidError` enum.  `RealIpidTransport` lives in `ipid_real.rs` and wraps
/// the `ipid-ipc` gRPC daemon client (see the integration gate comment there).
/// Plan E's Android entry point injects a `Box<dyn IpidTransport>` into
/// `run_shell` (Task 14) so the shell never hard-codes a transport.

use async_trait::async_trait;

// ── Error ──────────────────────────────────────────────────────────────────

/// All errors the IPID seam surfaces to callers.
///
/// Callers must handle `Unavailable` gracefully (exit cleanly, never panic) so
/// the shell degrades when the IPID daemon is absent.
#[derive(Debug, thiserror::Error)]
pub enum IpidError {
    #[error("ipid unavailable: {0}")]
    Unavailable(String),
}

// ── Trait ──────────────────────────────────────────────────────────────────

/// The single IPID seam (spec R3/R9).
///
/// `local_did()` returns this node's `DID:IP` identity string.
/// `backend_base_url()` resolves the home backend to a reqwest-usable base URL
/// over the overlay.  The real implementation (`RealIpidTransport`) awaits the
/// `ipid-ipc` daemon client; tests and Plan E Android inject fakes/mocks.
#[async_trait]
pub trait IpidTransport: Send + Sync {
    /// This node's DID:IP identity string, e.g. `"did:ip:…"`.
    fn local_did(&self) -> String;

    /// Resolve the home backend to a reqwest-usable base URL over the overlay.
    async fn backend_base_url(&self) -> Result<String, IpidError>;
}

// ── Pure URL builder ───────────────────────────────────────────────────────

/// Build the base URL the web UI uses for `/rows`, `/ws`, `/proxy`, `/stream`.
///
/// IPv6 literals are bracketed per RFC 2732.  This function is pure;
/// `RealIpidTransport::backend_base_url` calls it once it has resolved the
/// endpoint host/port from the overlay.
pub fn assemble_base_url(host: &str, port: u16) -> String {
    let host = if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]")
    } else {
        host.to_string()
    };
    format!("http://{host}:{port}")
}

// ── Offline fallback transport ─────────────────────────────────────────────

/// A no-op `IpidTransport` used when the IPID daemon is unavailable at startup.
///
/// `backend_base_url()` always returns `Err(IpidError::Unavailable)`, which
/// `run_shell` already handles gracefully: it logs the error and the web UI
/// falls back to its built-in default backend (`http://127.0.0.1:9600`).
/// This lets the kiosk start for local/LAN use without any IPID daemon present.
pub struct OfflineTransport;

#[async_trait]
impl IpidTransport for OfflineTransport {
    fn local_did(&self) -> String {
        String::new()
    }

    async fn backend_base_url(&self) -> Result<String, IpidError> {
        Err(IpidError::Unavailable(
            "ipid offline; web UI uses its default backend".into(),
        ))
    }
}

// ── Tests ──────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    // ── assemble_base_url ──────────────────────────────────────────────────

    #[test]
    fn ipv4_url() {
        assert_eq!(assemble_base_url("10.0.0.5", 9600), "http://10.0.0.5:9600");
    }

    #[test]
    fn ipv6_url_is_bracketed() {
        assert_eq!(
            assemble_base_url("fd00::1", 9600),
            "http://[fd00::1]:9600"
        );
    }

    #[test]
    fn already_bracketed_ipv6_is_left_alone() {
        assert_eq!(
            assemble_base_url("[fd00::1]", 9600),
            "http://[fd00::1]:9600"
        );
    }

    // ── FakeTransport — proves the trait is usable and object-safe ─────────

    struct FakeTransport;

    #[async_trait]
    impl IpidTransport for FakeTransport {
        fn local_did(&self) -> String {
            "did:ip:test-node".into()
        }
        async fn backend_base_url(&self) -> Result<String, IpidError> {
            Ok(assemble_base_url("10.0.0.5", 9600))
        }
    }

    #[tokio::test]
    async fn fake_transport_reports_did_and_url() {
        let t = FakeTransport;
        assert_eq!(t.local_did(), "did:ip:test-node");
        assert_eq!(
            t.backend_base_url().await.unwrap(),
            "http://10.0.0.5:9600"
        );
    }

    /// Verify the trait is object-safe (Box<dyn IpidTransport> must compile —
    /// Plan E's Android entry passes one to run_shell).
    #[tokio::test]
    async fn trait_is_object_safe_via_boxed_dyn() {
        let t: Box<dyn IpidTransport> = Box::new(FakeTransport);
        assert_eq!(t.local_did(), "did:ip:test-node");
        assert_eq!(t.backend_base_url().await.unwrap(), "http://10.0.0.5:9600");
    }

    // ── OfflineTransport ───────────────────────────────────────────────────

    /// OfflineTransport returns Err(Unavailable) and empty DID; must not panic.
    #[tokio::test]
    async fn offline_transport_returns_err_and_is_boxable() {
        let t: Box<dyn IpidTransport> = Box::new(OfflineTransport);
        assert_eq!(t.local_did(), "");
        let result = t.backend_base_url().await;
        assert!(
            matches!(result, Err(IpidError::Unavailable(_))),
            "expected Err(Unavailable), got {result:?}"
        );
    }
}
