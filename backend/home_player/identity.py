from __future__ import annotations

# The backend writes NO auth. IPID authenticates the caller at the network
# boundary and supplies the verified DID:IP identity in the X-IPID-Identity
# header. We read and trust it; we do not verify passwords/tokens/OIDC here.
IDENTITY_HEADER = "X-IPID-Identity"


def read_caller_identity(header_value: str | None) -> str | None:
    """Return the IPID-verified caller identity (DID:IP), or None if absent."""
    if header_value is None or not header_value.strip():
        return None
    return header_value.strip()
