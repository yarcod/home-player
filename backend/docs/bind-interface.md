# Backend bind interface

The backend binds to `backend.host:backend.port` from `~/.config/home-player/config.yaml`.

- **Default:** `127.0.0.1:9600` (loopback only). Safe out of the box; no remote exposure.
- **Never** default to `0.0.0.0`. The operator (or IPID) chooses the interface explicitly.

## Binding to the IPID-provided interface

Remote/mobile reach happens over IPID, not a public port or a generic VPN. IPID
provides a network interface (e.g. a virtual/overlay address); set `backend.host`
to that address so the backend is reachable only over the IPID fabric:

```yaml
backend:
  host: 10.42.0.1   # the IPID-provided interface address on this host
  port: 9600
```

IPID authenticates callers at the boundary. The backend trusts the verified
caller identity IPID supplies (see identity passthrough); it writes no auth of
its own. Do not expose this port publicly.

On startup the backend logs the bound interface, e.g.:

```
INFO  Binding Home Player backend to 10.42.0.1:9600
```
