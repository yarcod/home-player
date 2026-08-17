# gpu-manager Daemon Implementation Plan (Plan 1 of 2)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A single Go binary on the Proxmox host that reconciles GPU-slice claims into vGPU/VM reality and serves the declarative HTTP+SSE contract from the spec.

**Architecture:** One serialized reconcile loop is the sole mutator of `qm` and mdev sysfs. Claims (one per VM) + observed reality (qm status, mdev sysfs, Sunshine session files) feed a pure solver (activity-aware priorities, homogeneous layout) and a pure planner (step list); an executor runs steps through injected driver interfaces and broadcasts a versioned state doc after every step. HTTP/SSE is a thin veneer over the state doc.

**Tech Stack:** Go 1.22+, stdlib `net/http` (incl. SSE), `gopkg.in/yaml.v3`. No other deps. New repo at `/home/daniele/Repos/gpu-manager`.

**Spec:** `home-player/docs/superpowers/specs/2026-07-03-gpu-orchestration-design.md` (§4 is this plan's contract).

## Global Constraints

- Valid A5000 layouts are homogeneous: profiles map with `Q-8C` (8192 MB, 3 slices, `nvidia-259`), `Q-12C` (12288 MB, 2, `nvidia-260`), `Q-24C` (24576 MB, 1, `nvidia-261`); PCI `0000:41:00.0`. All configurable, never hardcoded outside config/tests.
- Effective priority: `preempt_active` (4) > active game session (3) > ai (2) > idle game (1) > background (0).
- Claim statuses: `satisfied | pending | reconciling | failed`; pending claims blocked by an active session must carry `blocked_by_active: [vm...]`.
- `qm suspend --todisk` leaves the VM `stopped` (state saved); `qm start` resumes it. There is no separate resume path.
- Safety gate: never create mdevs until `/sys/bus/mdev/devices/` is verified empty (with timeout).
- Destructive steps are never retried in a tight loop: on executor failure, exponential backoff (5s doubling, cap 5min).
- API: `GET /v1/state`, `PUT /v1/claims/{vm}`, `DELETE /v1/claims/{vm}`, `GET /v1/events` (SSE, full state doc per event). No auth (LAN-trusted, accepted risk).
- HTTP port default 8080. All external effects go through the `Runner`/driver interfaces so tests never touch qm/sysfs.
- Commits use conventional commits, one topic per commit, high-level "what/why" bodies (IPID conventions).

---

### Task 1: Repo scaffold + config package

**Files:**
- Create: `go.mod` (module `edholm.dev/gpu-manager`), `.gitignore`
- Create: `internal/config/config.go`
- Create: `config.example.yaml`
- Test: `internal/config/config_test.go`

**Interfaces:**
- Produces: `config.Load(path string) (*Config, error)`, `Config{Listen, PCIAddress string; SunshinePort, GracePeriodS int; SessionDir string; Profiles map[string]Profile; VMs map[string]VM}`, `Profile{VRAMMB, MaxInstances int; MdevType string}`, `VM{VMID int; Tier string; Host string}`, `(*Config).GracePeriod() time.Duration`.

- [ ] **Step 1: Scaffold repo**

```bash
mkdir -p /home/daniele/Repos/gpu-manager && cd /home/daniele/Repos/gpu-manager
git init -b main
go mod init edholm.dev/gpu-manager
go get gopkg.in/yaml.v3
printf 'gpu-manager\n' > .gitignore
```

- [ ] **Step 2: Write the failing test** — `internal/config/config_test.go`

```go
package config

import (
	"os"
	"path/filepath"
	"testing"
	"time"
)

const sample = `
listen: "0.0.0.0:8080"
pci_address: "0000:41:00.0"
sunshine_port: 47989
session_dir: /mnt/sessions
grace_period_s: 300
profiles:
  Q-8C:  {vram_mb: 8192,  max_instances: 3, mdev_type: nvidia-259}
  Q-24C: {vram_mb: 24576, max_instances: 1, mdev_type: nvidia-261}
vms:
  gaming-1: {vmid: 201, tier: game, host: gaming-1.lan}
  ai-vm:    {vmid: 300, tier: ai}
`

func write(t *testing.T, s string) string {
	t.Helper()
	p := filepath.Join(t.TempDir(), "config.yaml")
	if err := os.WriteFile(p, []byte(s), 0o644); err != nil {
		t.Fatal(err)
	}
	return p
}

func TestLoadValid(t *testing.T) {
	c, err := Load(write(t, sample))
	if err != nil {
		t.Fatal(err)
	}
	if c.Profiles["Q-8C"].MaxInstances != 3 || c.VMs["ai-vm"].VMID != 300 {
		t.Fatalf("bad parse: %+v", c)
	}
	if c.GracePeriod() != 300*time.Second {
		t.Fatalf("grace: %v", c.GracePeriod())
	}
}

func TestLoadRejectsBadTier(t *testing.T) {
	bad := sample + `
  bad-vm: {vmid: 999, tier: turbo}
`
	if _, err := Load(write(t, bad)); err == nil {
		t.Fatal("expected tier validation error")
	}
}

func TestLoadRejectsEmptyProfiles(t *testing.T) {
	if _, err := Load(write(t, "listen: :8080\nvms: {a: {vmid: 1, tier: game}}\n")); err == nil {
		t.Fatal("expected profiles validation error")
	}
}
```

- [ ] **Step 3: Run test to verify it fails**

Run: `go test ./internal/config/ -v`
Expected: FAIL (package does not compile — `Load` undefined).

- [ ] **Step 4: Implement** — `internal/config/config.go`

```go
// Package config loads and validates /etc/gpu-manager/config.yaml.
package config

import (
	"fmt"
	"os"
	"time"

	"gopkg.in/yaml.v3"
)

type Profile struct {
	VRAMMB       int    `yaml:"vram_mb"`
	MaxInstances int    `yaml:"max_instances"`
	MdevType     string `yaml:"mdev_type"`
}

type VM struct {
	VMID int    `yaml:"vmid"`
	Tier string `yaml:"tier"` // game | ai | background
	Host string `yaml:"host"` // optional; enables Sunshine reachability probe
}

type Config struct {
	Listen       string             `yaml:"listen"`
	PCIAddress   string             `yaml:"pci_address"`
	SunshinePort int                `yaml:"sunshine_port"`
	SessionDir   string             `yaml:"session_dir"`
	GracePeriodS int                `yaml:"grace_period_s"`
	Profiles     map[string]Profile `yaml:"profiles"`
	VMs          map[string]VM      `yaml:"vms"`
}

func (c *Config) GracePeriod() time.Duration { return time.Duration(c.GracePeriodS) * time.Second }

var validTiers = map[string]bool{"game": true, "ai": true, "background": true}

func (c *Config) validate() error {
	if c.Listen == "" {
		return fmt.Errorf("config: listen is required")
	}
	if len(c.Profiles) == 0 {
		return fmt.Errorf("config: at least one profile is required")
	}
	for name, p := range c.Profiles {
		if p.MaxInstances < 1 || p.MdevType == "" {
			return fmt.Errorf("config: profile %s needs max_instances>=1 and mdev_type", name)
		}
	}
	for name, vm := range c.VMs {
		if !validTiers[vm.Tier] {
			return fmt.Errorf("config: vm %s has invalid tier %q", name, vm.Tier)
		}
		if vm.VMID <= 0 {
			return fmt.Errorf("config: vm %s needs a vmid", name)
		}
	}
	if c.GracePeriodS == 0 {
		c.GracePeriodS = 300
	}
	if c.SunshinePort == 0 {
		c.SunshinePort = 47989
	}
	return nil
}

func Load(path string) (*Config, error) {
	raw, err := os.ReadFile(path)
	if err != nil {
		return nil, err
	}
	var c Config
	if err := yaml.Unmarshal(raw, &c); err != nil {
		return nil, fmt.Errorf("config: %w", err)
	}
	if err := c.validate(); err != nil {
		return nil, err
	}
	return &c, nil
}
```

Also write `config.example.yaml` with the full A5000 profile table (Q-1C/2C/4C/8C/12C/24C per the spec's table) and placeholder VMs, mirroring the test sample.

- [ ] **Step 5: Run test to verify it passes**

Run: `go test ./internal/config/ -v` — Expected: PASS (3 tests).

- [ ] **Step 6: Commit**

```bash
git add -A && git commit -m "feat(config): repo scaffold and validated daemon configuration

Establishes the gpu-manager repo and the config surface terranse will
render: GPU profile table, VM map with tiers, session-activity and
listen settings. Validation fails fast on install mistakes.

Co-authored-by: Claude"
```

---

### Task 2: State document types

**Files:**
- Create: `internal/state/state.go`
- Test: `internal/state/state_test.go`

**Interfaces:**
- Produces: `state.Doc{Seq uint64; GPU GPU; VMs []VMState; Claims []Claim; Reconcile *Reconcile}`, `Claim{VM, Profile string; Tier Tier; PreemptActive bool; Status ClaimStatus; Reason string; BlockedByActive []string}`, `GPU{LayoutProfile string; Slices []Slice}`, `Slice{UUID, VM string}`, `VMState{Name string; VMID int; Power, Session, Slice string; SunshineReachable bool}`, `Reconcile{Phase, Step string; StartedAt time.Time}`, tier consts `TierGame/TierAI/TierBackground`, status consts `ClaimSatisfied/ClaimPending/ClaimReconciling/ClaimFailed`.

- [ ] **Step 1: Write the failing test** — `internal/state/state_test.go` (golden JSON keeps the wire format honest; home-player parses these exact keys)

```go
package state

import (
	"encoding/json"
	"testing"
)

func TestDocJSONShape(t *testing.T) {
	doc := Doc{
		Seq: 7,
		GPU: GPU{LayoutProfile: "Q-8C", Slices: []Slice{{UUID: "u1", VM: "gaming-1"}, {UUID: "u2"}}},
		VMs: []VMState{{Name: "gaming-1", VMID: 201, Power: "running", Session: "active", Slice: "u1", SunshineReachable: true}},
		Claims: []Claim{{VM: "gaming-1", Profile: "Q-12C", Tier: TierGame,
			Status: ClaimPending, Reason: "blocked by active session on gaming-2", BlockedByActive: []string{"gaming-2"}}},
	}
	b, err := json.Marshal(doc)
	if err != nil {
		t.Fatal(err)
	}
	want := `{"seq":7,"gpu":{"layout_profile":"Q-8C","slices":[{"uuid":"u1","vm":"gaming-1"},{"uuid":"u2"}]},` +
		`"vms":[{"name":"gaming-1","vmid":201,"power":"running","session":"active","slice":"u1","sunshine_reachable":true}],` +
		`"claims":[{"vm":"gaming-1","profile":"Q-12C","tier":"game","status":"pending",` +
		`"reason":"blocked by active session on gaming-2","blocked_by_active":["gaming-2"]}]}`
	if string(b) != want {
		t.Fatalf("wire drift:\n got %s\nwant %s", b, want)
	}
}
```

- [ ] **Step 2: Run test to verify it fails** — `go test ./internal/state/ -v` — Expected: FAIL (types undefined).

- [ ] **Step 3: Implement** — `internal/state/state.go`

```go
// Package state defines the versioned state document served to clients.
package state

import "time"

type Tier string

const (
	TierGame       Tier = "game"
	TierAI         Tier = "ai"
	TierBackground Tier = "background"
)

type ClaimStatus string

const (
	ClaimSatisfied   ClaimStatus = "satisfied"
	ClaimPending     ClaimStatus = "pending"
	ClaimReconciling ClaimStatus = "reconciling"
	ClaimFailed      ClaimStatus = "failed"
)

type Claim struct {
	VM              string      `json:"vm"`
	Profile         string      `json:"profile"`
	Tier            Tier        `json:"tier"`
	PreemptActive   bool        `json:"preempt_active,omitempty"`
	Status          ClaimStatus `json:"status"`
	Reason          string      `json:"reason,omitempty"`
	BlockedByActive []string    `json:"blocked_by_active,omitempty"`
}

type Slice struct {
	UUID string `json:"uuid"`
	VM   string `json:"vm,omitempty"`
}

type GPU struct {
	LayoutProfile string  `json:"layout_profile"`
	Slices        []Slice `json:"slices"`
}

type VMState struct {
	Name              string `json:"name"`
	VMID              int    `json:"vmid"`
	Power             string `json:"power"`   // running | stopped | paused
	Session           string `json:"session"` // active | idle
	Slice             string `json:"slice,omitempty"`
	SunshineReachable bool   `json:"sunshine_reachable"`
}

type Reconcile struct {
	Phase     string    `json:"phase"`
	Step      string    `json:"step"`
	StartedAt time.Time `json:"started_at"`
}

type Doc struct {
	Seq       uint64     `json:"seq"`
	GPU       GPU        `json:"gpu"`
	VMs       []VMState  `json:"vms"`
	Claims    []Claim    `json:"claims"`
	Reconcile *Reconcile `json:"reconcile,omitempty"`
}
```

- [ ] **Step 4: Run test to verify it passes** — `go test ./internal/state/ -v` — Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -m "feat(state): versioned state document and claim types

The single JSON document every client consumes; a golden test pins the
wire format so home-player integration cannot drift silently.

Co-authored-by: Claude"
```

---

### Task 3: QM driver (Proxmox VM control)

**Files:**
- Create: `internal/drivers/runner.go`, `internal/drivers/qm.go`
- Test: `internal/drivers/qm_test.go`

**Interfaces:**
- Produces: `drivers.Runner interface { Run(ctx context.Context, name string, args ...string) (string, error) }`, `drivers.ExecRunner{}`, `drivers.Power` consts (`PowerRunning/PowerStopped/PowerPaused`), `drivers.QM{R Runner}` with `Status(ctx, vmid) (Power, error)`, `Start(ctx, vmid) error`, `SuspendToDisk(ctx, vmid) error`, `Shutdown(ctx, vmid, timeout) error` (qm shutdown → qm stop fallback), `AttachMdev(ctx, vmid int, pci, uuid string) error`.
- Consumes: nothing from earlier tasks.

- [ ] **Step 1: Write the failing test** — `internal/drivers/qm_test.go`

```go
package drivers

import (
	"context"
	"errors"
	"fmt"
	"testing"
	"time"
)

// fakeRunner scripts outputs/errors per command prefix and records calls.
type fakeRunner struct {
	calls   []string
	outputs map[string]string
	errs    map[string]error
}

func (f *fakeRunner) Run(_ context.Context, name string, args ...string) (string, error) {
	call := name
	for _, a := range args {
		call += " " + a
	}
	f.calls = append(f.calls, call)
	return f.outputs[call], f.errs[call]
}

func TestStatusParsesRunning(t *testing.T) {
	f := &fakeRunner{outputs: map[string]string{"qm status 201": "status: running\n"}}
	p, err := (&QM{R: f}).Status(context.Background(), 201)
	if err != nil || p != PowerRunning {
		t.Fatalf("got %v %v", p, err)
	}
}

func TestShutdownFallsBackToStop(t *testing.T) {
	f := &fakeRunner{
		outputs: map[string]string{},
		errs:    map[string]error{"qm shutdown 201 --timeout 30": errors.New("timeout")},
	}
	if err := (&QM{R: f}).Shutdown(context.Background(), 201, 30*time.Second); err != nil {
		t.Fatal(err)
	}
	want := []string{"qm shutdown 201 --timeout 30", "qm stop 201"}
	if fmt.Sprint(f.calls) != fmt.Sprint(want) {
		t.Fatalf("calls: %v", f.calls)
	}
}

func TestAttachMdevIssuesQmSet(t *testing.T) {
	f := &fakeRunner{outputs: map[string]string{}}
	if err := (&QM{R: f}).AttachMdev(context.Background(), 201, "0000:41:00.0", "u-1"); err != nil {
		t.Fatal(err)
	}
	want := "qm set 201 --hostpci0 0000:41:00.0,mdev=u-1,pcie=1"
	if f.calls[0] != want {
		t.Fatalf("got %q want %q", f.calls[0], want)
	}
}
```

- [ ] **Step 2: Run test to verify it fails** — `go test ./internal/drivers/ -v` — Expected: FAIL (compile error).

- [ ] **Step 3: Implement** — `internal/drivers/runner.go`:

```go
// Package drivers wraps external effects (qm, mdev sysfs) behind interfaces.
package drivers

import (
	"context"
	"fmt"
	"os/exec"
)

type Runner interface {
	Run(ctx context.Context, name string, args ...string) (string, error)
}

type ExecRunner struct{}

func (ExecRunner) Run(ctx context.Context, name string, args ...string) (string, error) {
	out, err := exec.CommandContext(ctx, name, args...).CombinedOutput()
	if err != nil {
		return string(out), fmt.Errorf("%s %v: %w: %s", name, args, err, out)
	}
	return string(out), nil
}
```

`internal/drivers/qm.go`:

```go
package drivers

import (
	"context"
	"fmt"
	"strconv"
	"strings"
	"time"
)

type Power string

const (
	PowerRunning Power = "running"
	PowerStopped Power = "stopped" // includes suspended-to-disk (qm start resumes)
	PowerPaused  Power = "paused"
)

type QM struct{ R Runner }

func (q *QM) Status(ctx context.Context, vmid int) (Power, error) {
	out, err := q.R.Run(ctx, "qm", "status", strconv.Itoa(vmid))
	if err != nil {
		return "", err
	}
	s := strings.TrimSpace(strings.TrimPrefix(strings.TrimSpace(out), "status:"))
	switch Power(s) {
	case PowerRunning, PowerStopped, PowerPaused:
		return Power(s), nil
	}
	return "", fmt.Errorf("qm status %d: unrecognized %q", vmid, out)
}

func (q *QM) Start(ctx context.Context, vmid int) error {
	_, err := q.R.Run(ctx, "qm", "start", strconv.Itoa(vmid))
	return err
}

func (q *QM) SuspendToDisk(ctx context.Context, vmid int) error {
	_, err := q.R.Run(ctx, "qm", "suspend", strconv.Itoa(vmid), "--todisk", "1")
	return err
}

// Shutdown tries a guest shutdown, then hard-stops — mirrors gpu-preempt.sh.
func (q *QM) Shutdown(ctx context.Context, vmid int, timeout time.Duration) error {
	_, err := q.R.Run(ctx, "qm", "shutdown", strconv.Itoa(vmid), "--timeout", strconv.Itoa(int(timeout.Seconds())))
	if err == nil {
		return nil
	}
	_, err = q.R.Run(ctx, "qm", "stop", strconv.Itoa(vmid))
	return err
}

func (q *QM) AttachMdev(ctx context.Context, vmid int, pci, uuid string) error {
	_, err := q.R.Run(ctx, "qm", "set", strconv.Itoa(vmid),
		"--hostpci0", fmt.Sprintf("%s,mdev=%s,pcie=1", pci, uuid))
	return err
}
```

Note: `SuspendToDisk` test coverage comes free via the fake in Task 8's executor tests; the three tests here pin parsing, fallback, and the attach invocation — the risky parts.

- [ ] **Step 4: Run test to verify it passes** — `go test ./internal/drivers/ -v` — Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -m "feat(drivers): Proxmox VM control behind a testable runner

Wraps status, start, suspend-to-disk, graceful-then-hard shutdown and
vGPU attach so the reconciler never shells out directly and tests never
touch a hypervisor.

Co-authored-by: Claude"
```

---

### Task 4: mdev sysfs driver

**Files:**
- Create: `internal/drivers/mdev.go`
- Test: `internal/drivers/mdev_test.go`

**Interfaces:**
- Produces: `drivers.Mdev{SysRoot, PCI string; Sleep func(time.Duration)}` with `List() ([]string, error)`, `Create(mdevType, uuid string) error`, `TypeOf(uuid string) (string, error)`, `DestroyAll() error`, `VerifyEmpty(timeout time.Duration) error`.
- Real paths: create via `{SysRoot}/class/mdev_bus/{PCI}/mdev_supported_types/{type}/create`; devices at `{SysRoot}/bus/mdev/devices/{uuid}` (dir with `remove` file and `mdev_type` symlink). `SysRoot` is `/sys` in production, a temp dir in tests.

- [ ] **Step 1: Write the failing test** — `internal/drivers/mdev_test.go`

```go
package drivers

import (
	"os"
	"path/filepath"
	"testing"
	"time"
)

// fakeSysfs lays out the sysfs shape mdev uses. Writing to .../create is
// simulated by the test checking the file content afterwards; device dirs
// are created by the test to simulate the kernel's response.
func fakeSysfs(t *testing.T) *Mdev {
	t.Helper()
	root := t.TempDir()
	for _, p := range []string{
		filepath.Join(root, "class/mdev_bus/0000:41:00.0/mdev_supported_types/nvidia-259"),
		filepath.Join(root, "bus/mdev/devices"),
	} {
		if err := os.MkdirAll(p, 0o755); err != nil {
			t.Fatal(err)
		}
	}
	return &Mdev{SysRoot: root, PCI: "0000:41:00.0", Sleep: func(time.Duration) {}}
}

func addDevice(t *testing.T, m *Mdev, uuid, mdevType string) {
	t.Helper()
	d := filepath.Join(m.SysRoot, "bus/mdev/devices", uuid)
	if err := os.MkdirAll(d, 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(d, "remove"), nil, 0o644); err != nil {
		t.Fatal(err)
	}
	typeDir := filepath.Join(m.SysRoot, "class/mdev_bus", m.PCI, "mdev_supported_types", mdevType)
	_ = os.MkdirAll(typeDir, 0o755)
	if err := os.Symlink(typeDir, filepath.Join(d, "mdev_type")); err != nil {
		t.Fatal(err)
	}
}

func TestCreateWritesUUIDToTypeNode(t *testing.T) {
	m := fakeSysfs(t)
	if err := m.Create("nvidia-259", "u-1"); err != nil {
		t.Fatal(err)
	}
	b, err := os.ReadFile(filepath.Join(m.SysRoot, "class/mdev_bus/0000:41:00.0/mdev_supported_types/nvidia-259/create"))
	if err != nil || string(b) != "u-1" {
		t.Fatalf("create node: %q %v", b, err)
	}
}

func TestListAndTypeOf(t *testing.T) {
	m := fakeSysfs(t)
	addDevice(t, m, "u-1", "nvidia-259")
	got, err := m.List()
	if err != nil || len(got) != 1 || got[0] != "u-1" {
		t.Fatalf("list: %v %v", got, err)
	}
	typ, err := m.TypeOf("u-1")
	if err != nil || typ != "nvidia-259" {
		t.Fatalf("typeof: %q %v", typ, err)
	}
}

func TestDestroyAllWritesRemove(t *testing.T) {
	m := fakeSysfs(t)
	addDevice(t, m, "u-1", "nvidia-259")
	if err := m.DestroyAll(); err != nil {
		t.Fatal(err)
	}
	b, _ := os.ReadFile(filepath.Join(m.SysRoot, "bus/mdev/devices/u-1/remove"))
	if string(b) != "1" {
		t.Fatalf("remove node: %q", b)
	}
}

func TestVerifyEmptyTimesOut(t *testing.T) {
	m := fakeSysfs(t)
	addDevice(t, m, "u-1", "nvidia-259")
	if err := m.VerifyEmpty(30 * time.Millisecond); err == nil {
		t.Fatal("expected timeout while device present")
	}
}
```

- [ ] **Step 2: Run test to verify it fails** — `go test ./internal/drivers/ -run Mdev -v` (plus the new tests) — Expected: FAIL (compile error).

- [ ] **Step 3: Implement** — `internal/drivers/mdev.go`

```go
package drivers

import (
	"fmt"
	"os"
	"path/filepath"
	"sort"
	"time"
)

// Mdev manipulates vGPU mediated devices via sysfs. SysRoot is "/sys" in
// production and a temp dir in tests.
type Mdev struct {
	SysRoot string
	PCI     string
	Sleep   func(time.Duration)
}

func (m *Mdev) devicesDir() string { return filepath.Join(m.SysRoot, "bus/mdev/devices") }

func (m *Mdev) List() ([]string, error) {
	entries, err := os.ReadDir(m.devicesDir())
	if err != nil {
		if os.IsNotExist(err) {
			return nil, nil
		}
		return nil, err
	}
	var out []string
	for _, e := range entries {
		out = append(out, e.Name())
	}
	sort.Strings(out)
	return out, nil
}

func (m *Mdev) Create(mdevType, uuid string) error {
	node := filepath.Join(m.SysRoot, "class/mdev_bus", m.PCI, "mdev_supported_types", mdevType, "create")
	return os.WriteFile(node, []byte(uuid), 0o200)
}

func (m *Mdev) TypeOf(uuid string) (string, error) {
	target, err := os.Readlink(filepath.Join(m.devicesDir(), uuid, "mdev_type"))
	if err != nil {
		return "", err
	}
	return filepath.Base(target), nil
}

func (m *Mdev) DestroyAll() error {
	uuids, err := m.List()
	if err != nil {
		return err
	}
	for _, u := range uuids {
		if err := os.WriteFile(filepath.Join(m.devicesDir(), u, "remove"), []byte("1"), 0o200); err != nil {
			return fmt.Errorf("mdev remove %s: %w", u, err)
		}
	}
	return nil
}

// VerifyEmpty is the safety gate: new mdevs must never be created while old
// ones linger, or the card ends up in a mixed/hung state.
func (m *Mdev) VerifyEmpty(timeout time.Duration) error {
	deadline := time.Now().Add(timeout)
	for {
		uuids, err := m.List()
		if err != nil {
			return err
		}
		if len(uuids) == 0 {
			return nil
		}
		if time.Now().After(deadline) {
			return fmt.Errorf("mdev devices still present after %v: %v", timeout, uuids)
		}
		m.Sleep(50 * time.Millisecond)
	}
}
```

Note: in the fake, `remove` is a plain file so `DestroyAll` doesn't delete the dir; `TestVerifyEmptyTimesOut` covers the gate's failure mode, and the success path is covered in Task 8 with a fake `MdevDriver`.

- [ ] **Step 4: Run test to verify it passes** — `go test ./internal/drivers/ -v` — Expected: PASS (all driver tests).

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -m "feat(drivers): mdev sysfs driver with empty-gate verification

Creates, inspects and destroys vGPU mediated devices with an injectable
sysfs root, preserving the reconfigure safety gate from the bash era.

Co-authored-by: Claude"
```

---

### Task 5: Activity source (Sunshine session files)

**Files:**
- Create: `internal/activity/activity.go`
- Test: `internal/activity/activity_test.go`

**Interfaces:**
- Produces: `activity.New(dir string, now func() time.Time, vms []string) *Activity` with `Scan()`, `Active(vm string) bool`, `IdleFor(vm string) time.Duration`. Convention: a session file named exactly `<vm>` in the session dir means that VM has an active Sunshine session (same NFS dir session-watcher.sh used). `IdleFor` counts from last time the file was seen (VMs never seen count from daemon start). The reconcile loop calls `Scan()` each pass — polling, no inotify dependency.

- [ ] **Step 1: Write the failing test** — `internal/activity/activity_test.go`

```go
package activity

import (
	"os"
	"path/filepath"
	"testing"
	"time"
)

func TestActivityLifecycle(t *testing.T) {
	dir := t.TempDir()
	now := time.Unix(1000, 0)
	clock := func() time.Time { return now }
	a := New(dir, clock, []string{"gaming-1"})

	a.Scan()
	if a.Active("gaming-1") {
		t.Fatal("no session file yet")
	}

	// Session appears.
	if err := os.WriteFile(filepath.Join(dir, "gaming-1"), nil, 0o644); err != nil {
		t.Fatal(err)
	}
	a.Scan()
	if !a.Active("gaming-1") || a.IdleFor("gaming-1") != 0 {
		t.Fatal("expected active with zero idle")
	}

	// Session ends; idle accrues from last sighting.
	if err := os.Remove(filepath.Join(dir, "gaming-1")); err != nil {
		t.Fatal(err)
	}
	now = now.Add(7 * time.Minute)
	a.Scan()
	if a.Active("gaming-1") {
		t.Fatal("expected inactive")
	}
	if got := a.IdleFor("gaming-1"); got != 7*time.Minute {
		t.Fatalf("idle: %v", got)
	}
}
```

- [ ] **Step 2: Run test to verify it fails** — `go test ./internal/activity/ -v` — Expected: FAIL (compile error).

- [ ] **Step 3: Implement** — `internal/activity/activity.go`

```go
// Package activity tracks Sunshine session presence per VM from the shared
// session-file directory (the same NFS convention session-watcher.sh used).
package activity

import (
	"os"
	"path/filepath"
	"sync"
	"time"
)

type Activity struct {
	dir string
	now func() time.Time

	mu       sync.Mutex
	active   map[string]bool
	lastSeen map[string]time.Time
	vms      []string
}

func New(dir string, now func() time.Time, vms []string) *Activity {
	a := &Activity{dir: dir, now: now, vms: vms,
		active: map[string]bool{}, lastSeen: map[string]time.Time{}}
	start := now()
	for _, vm := range vms {
		a.lastSeen[vm] = start
	}
	return a
}

func (a *Activity) Scan() {
	a.mu.Lock()
	defer a.mu.Unlock()
	for _, vm := range a.vms {
		_, err := os.Stat(filepath.Join(a.dir, vm))
		present := err == nil
		a.active[vm] = present
		if present {
			a.lastSeen[vm] = a.now()
		}
	}
}

func (a *Activity) Active(vm string) bool {
	a.mu.Lock()
	defer a.mu.Unlock()
	return a.active[vm]
}

func (a *Activity) IdleFor(vm string) time.Duration {
	a.mu.Lock()
	defer a.mu.Unlock()
	if a.active[vm] {
		return 0
	}
	return a.now().Sub(a.lastSeen[vm])
}
```

- [ ] **Step 4: Run test to verify it passes** — `go test ./internal/activity/ -v` — Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -m "feat(activity): session presence and idle tracking per VM

Replaces the standalone session-watcher: activity is now an input the
arbitration policy reads, sampled by the reconcile loop itself.

Co-authored-by: Claude"
```

---

### Task 6: Solver (priorities + homogeneous layout)

**Files:**
- Create: `internal/reconcile/solver.go`
- Test: `internal/reconcile/solver_test.go`

**Interfaces:**
- Consumes: `state.Claim`, `config.Profile`.
- Produces: `reconcile.Solve(in SolveInput) Solution`; `SolveInput{Claims []state.Claim; Active func(string) bool; Profiles map[string]config.Profile; Current string}`; `Solution{Layout string; Assigned []string; Pending map[string]Pend}`; `Pend{Reason string; BlockedByActive []string}`; `effPriority(c state.Claim, active bool) int`.
- Semantics: a claim is satisfied only by a layout of exactly its profile. Highest-effective-priority claim dictates the layout (deterministic tie-break: VM name ascending). Claims for that profile fill `MaxInstances` slots in priority order. Everything else is pending; if an outranking claim owed its rank to an active game session, the pending claim lists it in `BlockedByActive` (that is the signal home-player turns into the preempt-confirmation dialog). No claims → keep `Current` layout, nothing assigned.

- [ ] **Step 1: Write the failing test** — `internal/reconcile/solver_test.go`

```go
package reconcile

import (
	"reflect"
	"testing"

	"edholm.dev/gpu-manager/internal/config"
	"edholm.dev/gpu-manager/internal/state"
)

var profiles = map[string]config.Profile{
	"Q-8C":  {VRAMMB: 8192, MaxInstances: 3, MdevType: "nvidia-259"},
	"Q-12C": {VRAMMB: 12288, MaxInstances: 2, MdevType: "nvidia-260"},
	"Q-24C": {VRAMMB: 24576, MaxInstances: 1, MdevType: "nvidia-261"},
}

func active(vms ...string) func(string) bool {
	set := map[string]bool{}
	for _, v := range vms {
		set[v] = true
	}
	return func(vm string) bool { return set[vm] }
}

func claim(vm, profile string, tier state.Tier) state.Claim {
	return state.Claim{VM: vm, Profile: profile, Tier: tier}
}

func TestNoClaimsKeepsCurrentLayout(t *testing.T) {
	s := Solve(SolveInput{Profiles: profiles, Current: "Q-8C", Active: active()})
	if s.Layout != "Q-8C" || len(s.Assigned) != 0 {
		t.Fatalf("%+v", s)
	}
}

func TestAIOutranksIdleGame(t *testing.T) {
	s := Solve(SolveInput{
		Claims:   []state.Claim{claim("gaming-1", "Q-8C", state.TierGame), claim("ai-vm", "Q-24C", state.TierAI)},
		Active:   active(), // nobody playing
		Profiles: profiles, Current: "Q-8C",
	})
	if s.Layout != "Q-24C" || !reflect.DeepEqual(s.Assigned, []string{"ai-vm"}) {
		t.Fatalf("%+v", s)
	}
	if _, ok := s.Pending["gaming-1"]; !ok {
		t.Fatal("gaming-1 should be pending")
	}
}

func TestActiveGameBlocksAIWithBlockedBy(t *testing.T) {
	s := Solve(SolveInput{
		Claims:   []state.Claim{claim("gaming-1", "Q-8C", state.TierGame), claim("ai-vm", "Q-24C", state.TierAI)},
		Active:   active("gaming-1"),
		Profiles: profiles, Current: "Q-8C",
	})
	if s.Layout != "Q-8C" || !reflect.DeepEqual(s.Assigned, []string{"gaming-1"}) {
		t.Fatalf("%+v", s)
	}
	if !reflect.DeepEqual(s.Pending["ai-vm"].BlockedByActive, []string{"gaming-1"}) {
		t.Fatalf("blocked_by: %+v", s.Pending["ai-vm"])
	}
}

func TestPreemptActiveOverridesActiveSession(t *testing.T) {
	c := claim("ai-vm", "Q-24C", state.TierAI)
	c.PreemptActive = true
	s := Solve(SolveInput{
		Claims:   []state.Claim{claim("gaming-1", "Q-8C", state.TierGame), c},
		Active:   active("gaming-1"),
		Profiles: profiles, Current: "Q-8C",
	})
	if s.Layout != "Q-24C" || !reflect.DeepEqual(s.Assigned, []string{"ai-vm"}) {
		t.Fatalf("%+v", s)
	}
}

func TestCapacityFillsInPriorityOrder(t *testing.T) {
	s := Solve(SolveInput{
		Claims: []state.Claim{
			claim("gaming-1", "Q-8C", state.TierGame),
			claim("gaming-2", "Q-8C", state.TierGame),
			claim("gaming-3", "Q-8C", state.TierGame),
			claim("gaming-4", "Q-8C", state.TierGame),
		},
		Active:   active("gaming-2"),
		Profiles: profiles, Current: "Q-8C",
	})
	// active first, then idle by name; capacity 3 leaves gaming-4 pending.
	if !reflect.DeepEqual(s.Assigned, []string{"gaming-2", "gaming-1", "gaming-3"}) {
		t.Fatalf("assigned: %v", s.Assigned)
	}
	if _, ok := s.Pending["gaming-4"]; !ok {
		t.Fatal("gaming-4 should be pending")
	}
}
```

- [ ] **Step 2: Run test to verify it fails** — `go test ./internal/reconcile/ -v` — Expected: FAIL (compile error).

- [ ] **Step 3: Implement** — `internal/reconcile/solver.go`

```go
// Package reconcile turns claims + observed reality into an executed layout.
package reconcile

import (
	"fmt"
	"sort"

	"edholm.dev/gpu-manager/internal/config"
	"edholm.dev/gpu-manager/internal/state"
)

type SolveInput struct {
	Claims   []state.Claim
	Active   func(vm string) bool
	Profiles map[string]config.Profile
	Current  string
}

type Pend struct {
	Reason          string
	BlockedByActive []string
}

type Solution struct {
	Layout   string
	Assigned []string // VM names, in slice-assignment order
	Pending  map[string]Pend
}

// effPriority implements the activity-aware tiers from the spec:
// preempt_active > active game > ai > idle game > background.
func effPriority(c state.Claim, active bool) int {
	switch {
	case c.PreemptActive:
		return 4
	case c.Tier == state.TierGame && active:
		return 3
	case c.Tier == state.TierAI:
		return 2
	case c.Tier == state.TierGame:
		return 1
	default:
		return 0
	}
}

func Solve(in SolveInput) Solution {
	sol := Solution{Layout: in.Current, Pending: map[string]Pend{}}
	if len(in.Claims) == 0 {
		return sol
	}

	ordered := append([]state.Claim(nil), in.Claims...)
	sort.SliceStable(ordered, func(i, j int) bool {
		pi, pj := effPriority(ordered[i], in.Active(ordered[i].VM)), effPriority(ordered[j], in.Active(ordered[j].VM))
		if pi != pj {
			return pi > pj
		}
		return ordered[i].VM < ordered[j].VM
	})

	top := ordered[0]
	sol.Layout = top.Profile
	capacity := in.Profiles[top.Profile].MaxInstances

	for _, c := range ordered {
		if c.Profile == sol.Layout && len(sol.Assigned) < capacity {
			sol.Assigned = append(sol.Assigned, c.VM)
			continue
		}
		p := Pend{Reason: fmt.Sprintf("layout is %s (held by %s)", sol.Layout, top.VM)}
		if c.Profile == sol.Layout {
			p.Reason = fmt.Sprintf("all %d %s slices taken", capacity, sol.Layout)
		}
		myPri := effPriority(c, in.Active(c.VM))
		for _, w := range ordered {
			if w.VM == c.VM {
				continue
			}
			winnerActive := in.Active(w.VM)
			if w.Tier == state.TierGame && winnerActive && effPriority(w, winnerActive) > myPri {
				p.BlockedByActive = append(p.BlockedByActive, w.VM)
			}
		}
		sol.Pending[c.VM] = p
	}
	return sol
}
```

- [ ] **Step 4: Run test to verify it passes** — `go test ./internal/reconcile/ -v` — Expected: PASS (5 tests).

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -m "feat(solver): activity-aware claim arbitration and layout choice

Pure decision core: active sessions outrank AI, AI outranks idle
gaming, explicit preemption outranks everything, and pending claims
name the live sessions blocking them so the UI can offer a choice.

Co-authored-by: Claude"
```

---

### Task 7: Planner (solution → step list)

**Files:**
- Create: `internal/reconcile/planner.go`
- Test: `internal/reconcile/planner_test.go`

**Interfaces:**
- Consumes: `Solution` (Task 6), `state.Slice`, `drivers.Power`, `config.Config`.
- Produces: `reconcile.PlanSteps(sol Solution, obs Observed, cfg *config.Config) []Step`; `Observed{Layout string; Slices []state.Slice; Power map[string]drivers.Power; IdleFor map[string]time.Duration; Activating map[string]bool}`; `Step{Kind StepKind; VM string; SliceIndex int}` with kinds `StepSuspend, StepShutdown, StepDestroyMdevs, StepCreateMdevs, StepAttach, StepEnsureRunning, StepWaitSunshine`.
- Semantics: layout change ⇒ every running slice-holder is displaced first (game → suspend-to-disk; ai/background → shutdown), then `StepDestroyMdevs` + `StepCreateMdevs` (executor creates `MaxInstances` slices and the safety gate lives between the two, inside the executor). `StepAttach{VM, SliceIndex}` for each assigned VM — skipped when layout is unchanged and the VM is already running (a running VM already has its slice; `qm set` on a live VM would fail). `StepEnsureRunning` + (game tier with configured host) `StepWaitSunshine` for VMs in `Activating`. Finally idle-suspend: running game VMs, idle ≥ grace, not activating, regardless of claims.

- [ ] **Step 1: Write the failing test** — `internal/reconcile/planner_test.go`

```go
package reconcile

import (
	"reflect"
	"testing"
	"time"

	"edholm.dev/gpu-manager/internal/config"
	"edholm.dev/gpu-manager/internal/drivers"
	"edholm.dev/gpu-manager/internal/state"
)

func cfg() *config.Config {
	return &config.Config{
		PCIAddress: "0000:41:00.0",
		Profiles:   profiles, // from solver_test.go
		VMs: map[string]config.VM{
			"gaming-1": {VMID: 201, Tier: "game", Host: "gaming-1.lan"},
			"gaming-2": {VMID: 202, Tier: "game", Host: "gaming-2.lan"},
			"ai-vm":    {VMID: 300, Tier: "ai"},
		},
		GracePeriodS: 300,
	}
}

func kinds(steps []Step) []StepKind {
	var out []StepKind
	for _, s := range steps {
		out = append(out, s.Kind)
	}
	return out
}

func TestLayoutChangeDisplacesThenRebuilds(t *testing.T) {
	sol := Solution{Layout: "Q-24C", Assigned: []string{"ai-vm"}, Pending: map[string]Pend{}}
	obs := Observed{
		Layout: "Q-8C",
		Slices: []state.Slice{{UUID: "u1", VM: "gaming-1"}},
		Power:  map[string]drivers.Power{"gaming-1": drivers.PowerRunning, "ai-vm": drivers.PowerStopped},
		IdleFor: map[string]time.Duration{},
		Activating: map[string]bool{"ai-vm": true},
	}
	steps := PlanSteps(sol, obs, cfg())
	want := []StepKind{StepSuspend, StepDestroyMdevs, StepCreateMdevs, StepAttach, StepEnsureRunning}
	if !reflect.DeepEqual(kinds(steps), want) {
		t.Fatalf("steps: %v", kinds(steps))
	}
	if steps[0].VM != "gaming-1" || steps[3].VM != "ai-vm" || steps[3].SliceIndex != 0 {
		t.Fatalf("details: %+v", steps)
	}
}

func TestNoChangeNoSteps(t *testing.T) {
	sol := Solution{Layout: "Q-8C", Assigned: []string{"gaming-1"}, Pending: map[string]Pend{}}
	obs := Observed{
		Layout: "Q-8C",
		Slices: []state.Slice{{UUID: "u1", VM: "gaming-1"}},
		Power:  map[string]drivers.Power{"gaming-1": drivers.PowerRunning},
		IdleFor: map[string]time.Duration{"gaming-1": 0},
		Activating: map[string]bool{},
	}
	if steps := PlanSteps(sol, obs, cfg()); len(steps) != 0 {
		t.Fatalf("expected no steps, got %v", kinds(steps))
	}
}

func TestActivationStartsAndProbesSunshine(t *testing.T) {
	sol := Solution{Layout: "Q-8C", Assigned: []string{"gaming-1"}, Pending: map[string]Pend{}}
	obs := Observed{
		Layout: "Q-8C",
		Slices: []state.Slice{{UUID: "u1", VM: "gaming-1"}},
		Power:  map[string]drivers.Power{"gaming-1": drivers.PowerStopped},
		IdleFor: map[string]time.Duration{},
		Activating: map[string]bool{"gaming-1": true},
	}
	want := []StepKind{StepEnsureRunning, StepWaitSunshine}
	if got := kinds(PlanSteps(sol, obs, cfg())); !reflect.DeepEqual(got, want) {
		t.Fatalf("steps: %v", got)
	}
}

func TestIdleGameVMGetsSuspended(t *testing.T) {
	sol := Solution{Layout: "Q-8C", Assigned: []string{"gaming-1"}, Pending: map[string]Pend{}}
	obs := Observed{
		Layout: "Q-8C",
		Slices: []state.Slice{{UUID: "u1", VM: "gaming-1"}},
		Power:  map[string]drivers.Power{"gaming-1": drivers.PowerRunning},
		IdleFor: map[string]time.Duration{"gaming-1": 10 * time.Minute},
		Activating: map[string]bool{},
	}
	steps := PlanSteps(sol, obs, cfg())
	if len(steps) != 1 || steps[0].Kind != StepSuspend || steps[0].VM != "gaming-1" {
		t.Fatalf("steps: %+v", steps)
	}
}
```

- [ ] **Step 2: Run test to verify it fails** — `go test ./internal/reconcile/ -v` — Expected: FAIL (compile error).

- [ ] **Step 3: Implement** — `internal/reconcile/planner.go`

```go
package reconcile

import (
	"time"

	"edholm.dev/gpu-manager/internal/config"
	"edholm.dev/gpu-manager/internal/drivers"
	"edholm.dev/gpu-manager/internal/state"
)

type StepKind string

const (
	StepSuspend       StepKind = "suspend_vm"
	StepShutdown      StepKind = "shutdown_vm"
	StepDestroyMdevs  StepKind = "destroy_mdevs"
	StepCreateMdevs   StepKind = "create_mdevs"
	StepAttach        StepKind = "attach_slice"
	StepEnsureRunning StepKind = "ensure_running"
	StepWaitSunshine  StepKind = "wait_sunshine"
)

type Step struct {
	Kind       StepKind
	VM         string
	SliceIndex int
}

type Observed struct {
	Layout     string
	Slices     []state.Slice
	Power      map[string]drivers.Power
	IdleFor    map[string]time.Duration
	Activating map[string]bool
}

func PlanSteps(sol Solution, obs Observed, cfg *config.Config) []Step {
	var steps []Step
	layoutChange := sol.Layout != obs.Layout && len(sol.Assigned) > 0
	assigned := map[string]bool{}
	for _, vm := range sol.Assigned {
		assigned[vm] = true
	}

	// 1. Displace: on layout change every slice holder goes down; otherwise
	//    only running holders that lost their slice.
	for _, sl := range obs.Slices {
		vm := sl.VM
		if vm == "" || (!layoutChange && assigned[vm]) {
			continue
		}
		if obs.Power[vm] != drivers.PowerRunning {
			continue
		}
		if cfg.VMs[vm].Tier == "game" {
			steps = append(steps, Step{Kind: StepSuspend, VM: vm})
		} else {
			steps = append(steps, Step{Kind: StepShutdown, VM: vm})
		}
	}

	// 2. Rebuild mdevs on layout change (safety gate runs inside executor).
	if layoutChange {
		steps = append(steps, Step{Kind: StepDestroyMdevs}, Step{Kind: StepCreateMdevs})
	}

	// 3. Attach assigned VMs. Skip running VMs on an unchanged layout: they
	//    already hold their slice and qm set would fail on a live VM.
	for i, vm := range sol.Assigned {
		if !layoutChange && obs.Power[vm] == drivers.PowerRunning {
			continue
		}
		if !layoutChange && currentSlice(obs.Slices, vm) != "" {
			continue
		}
		steps = append(steps, Step{Kind: StepAttach, VM: vm, SliceIndex: i})
	}

	// 4. Activate: claims being brought up get started and (games) probed.
	for _, vm := range sol.Assigned {
		if !obs.Activating[vm] {
			continue
		}
		if obs.Power[vm] != drivers.PowerRunning || layoutChange {
			steps = append(steps, Step{Kind: StepEnsureRunning, VM: vm})
		}
		if cfg.VMs[vm].Tier == "game" && cfg.VMs[vm].Host != "" {
			steps = append(steps, Step{Kind: StepWaitSunshine, VM: vm})
		}
	}

	// 5. Idle-suspend running game VMs past grace (not mid-activation).
	for vm, p := range obs.Power {
		if p == drivers.PowerRunning && cfg.VMs[vm].Tier == "game" &&
			!obs.Activating[vm] && obs.IdleFor[vm] >= cfg.GracePeriod() {
			steps = append(steps, Step{Kind: StepSuspend, VM: vm})
		}
	}
	return steps
}

func currentSlice(slices []state.Slice, vm string) string {
	for _, s := range slices {
		if s.VM == vm {
			return s.UUID
		}
	}
	return ""
}
```

- [ ] **Step 4: Run test to verify it passes** — `go test ./internal/reconcile/ -v` — Expected: PASS (solver + planner tests).

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -m "feat(planner): deterministic step plans from layout decisions

Diffs desired layout against observed reality into an ordered step
list: displace, rebuild slices, attach, activate, idle-suspend — the
executable half of the reconcile contract.

Co-authored-by: Claude"
```

---

### Task 8: Store, executor and reconcile loop

**Files:**
- Create: `internal/reconcile/store.go`, `internal/reconcile/loop.go`
- Test: `internal/reconcile/loop_test.go`

**Interfaces:**
- Consumes: everything above.
- Produces:
  - `reconcile.NewStore(cfg *config.Config) *Store` with `UpsertClaim(vm string, c state.Claim)` (sets status `reconciling`, marks VM activating), `DeleteClaim(vm string)`, `Snapshot() state.Doc`, `Subscribe() (<-chan state.Doc, func())` (buffered chan, latest doc wins; cancel func unsubscribes).
  - Driver seams: `VMDriver interface { Status(ctx, vmid) (drivers.Power, error); Start(ctx, vmid) error; SuspendToDisk(ctx, vmid) error; Shutdown(ctx, vmid, timeout) error; AttachMdev(ctx, vmid, pci, uuid string) error }`, `MdevDriver interface { List() ([]string, error); Create(t, u string) error; TypeOf(u string) (string, error); DestroyAll() error; VerifyEmpty(d time.Duration) error }` (satisfied by Task 3/4 types).
  - `reconcile.Loop{Cfg, VM VMDriver, Mdev MdevDriver, Act *activity.Activity, Store *Store, NewUUID func() string, DialSunshine func(host string, port int) bool, Trigger chan struct{}}` with `Run(ctx context.Context)` (5s ticker + Trigger) and `ReconcileOnce(ctx) error` (exported for tests).
- Semantics: `ReconcileOnce` = observe (qm status per VM, mdev list + `TypeOf` first device → layout profile, `Act.Scan()`) → solve → mark statuses (assigned & no steps → `satisfied`; pending → `pending`+reason/blocked_by) → plan → execute steps in order via drivers, publishing an updated doc after each step (`Reconcile.Phase` = coarse phase, `Step` = human text). `StepCreateMdevs` creates `MaxInstances` mdevs with `NewUUID()` *after* `Mdev.VerifyEmpty(30s)` passes. Slice→VM assignments are recorded in the doc as attach steps complete. `StepWaitSunshine` polls `DialSunshine` up to 90s (10× with `Loop.Sleep`, injectable). On any step error: all `reconciling` claims → `failed` with `reason = "<step>: <error>"`, backoff doubles from 5s (cap 5min, stored as `nextAttempt time.Time`; ReconcileOnce no-ops until then). Successful pass resets backoff, clears `Activating` for VMs that reached running (+ sunshine when probed).

- [ ] **Step 1: Write the failing test** — `internal/reconcile/loop_test.go`

```go
package reconcile

import (
	"context"
	"errors"
	"testing"
	"time"

	"edholm.dev/gpu-manager/internal/activity"
	"edholm.dev/gpu-manager/internal/drivers"
	"edholm.dev/gpu-manager/internal/state"
)

// ---- fakes ----------------------------------------------------------------

type fakeVM struct {
	power    map[int]drivers.Power
	calls    []string
	startErr error
}

func (f *fakeVM) Status(_ context.Context, vmid int) (drivers.Power, error) {
	return f.power[vmid], nil
}
func (f *fakeVM) Start(_ context.Context, vmid int) error {
	f.calls = append(f.calls, "start")
	if f.startErr != nil {
		return f.startErr
	}
	f.power[vmid] = drivers.PowerRunning
	return nil
}
func (f *fakeVM) SuspendToDisk(_ context.Context, vmid int) error {
	f.calls = append(f.calls, "suspend")
	f.power[vmid] = drivers.PowerStopped
	return nil
}
func (f *fakeVM) Shutdown(_ context.Context, vmid int, _ time.Duration) error {
	f.calls = append(f.calls, "shutdown")
	f.power[vmid] = drivers.PowerStopped
	return nil
}
func (f *fakeVM) AttachMdev(_ context.Context, vmid int, _, _ string) error {
	f.calls = append(f.calls, "attach")
	return nil
}

type fakeMdev struct {
	devices []string
	types   map[string]string
	calls   []string
}

func (f *fakeMdev) List() ([]string, error) { return append([]string(nil), f.devices...), nil }
func (f *fakeMdev) Create(t, u string) error {
	f.calls = append(f.calls, "create")
	f.devices = append(f.devices, u)
	f.types[u] = t
	return nil
}
func (f *fakeMdev) TypeOf(u string) (string, error) { return f.types[u], nil }
func (f *fakeMdev) DestroyAll() error {
	f.calls = append(f.calls, "destroy")
	f.devices = nil
	return nil
}
func (f *fakeMdev) VerifyEmpty(time.Duration) error {
	f.calls = append(f.calls, "verify")
	if len(f.devices) > 0 {
		return errors.New("not empty")
	}
	return nil
}

func newLoop(t *testing.T, vm *fakeVM, md *fakeMdev) *Loop {
	t.Helper()
	c := cfg() // from planner_test.go
	c.SessionDir = t.TempDir()
	n := 0
	return &Loop{
		Cfg: c, VM: vm, Mdev: md,
		Act:          activity.New(c.SessionDir, time.Now, []string{"gaming-1", "gaming-2", "ai-vm"}),
		Store:        NewStore(c),
		NewUUID:      func() string { n++; return string(rune('a' + n - 1)) },
		DialSunshine: func(string, int) bool { return true },
		Sleep:        func(time.Duration) {},
	}
}

// ---- tests -----------------------------------------------------------------

func TestClaimDrivesFullReconfigure(t *testing.T) {
	vm := &fakeVM{power: map[int]drivers.Power{201: drivers.PowerRunning, 300: drivers.PowerStopped}}
	md := &fakeMdev{devices: []string{"u1"}, types: map[string]string{"u1": "nvidia-259"}}
	l := newLoop(t, vm, md)
	l.Store.UpsertClaim("ai-vm", state.Claim{VM: "ai-vm", Profile: "Q-24C", Tier: state.TierAI})

	if err := l.ReconcileOnce(context.Background()); err != nil {
		t.Fatal(err)
	}
	doc := l.Store.Snapshot()
	if doc.GPU.LayoutProfile != "Q-24C" || len(doc.GPU.Slices) != 1 {
		t.Fatalf("gpu: %+v", doc.GPU)
	}
	if doc.GPU.Slices[0].VM != "ai-vm" {
		t.Fatalf("assignment: %+v", doc.GPU.Slices)
	}
	if doc.Claims[0].Status != state.ClaimSatisfied {
		t.Fatalf("claim: %+v", doc.Claims[0])
	}
	// displaced game VM was suspended, mdevs rebuilt behind the gate
	if fmtCalls(vm.calls) != "suspend,attach,start" || fmtCalls(md.calls) != "destroy,verify,create" {
		t.Fatalf("vm=%v mdev=%v", vm.calls, md.calls)
	}
}

func TestStepFailureMarksClaimFailedAndBacksOff(t *testing.T) {
	vm := &fakeVM{power: map[int]drivers.Power{300: drivers.PowerStopped}, startErr: errors.New("no license")}
	md := &fakeMdev{types: map[string]string{}}
	l := newLoop(t, vm, md)
	l.Store.UpsertClaim("ai-vm", state.Claim{VM: "ai-vm", Profile: "Q-24C", Tier: state.TierAI})

	_ = l.ReconcileOnce(context.Background())
	doc := l.Store.Snapshot()
	if doc.Claims[0].Status != state.ClaimFailed || doc.Claims[0].Reason == "" {
		t.Fatalf("claim: %+v", doc.Claims[0])
	}
	starts := len(vm.calls)
	_ = l.ReconcileOnce(context.Background()) // inside backoff window: no-op
	if len(vm.calls) != starts {
		t.Fatal("expected backoff to suppress immediate retry")
	}
}

func TestSubscribeSeesSeqAdvance(t *testing.T) {
	vm := &fakeVM{power: map[int]drivers.Power{300: drivers.PowerStopped}}
	md := &fakeMdev{types: map[string]string{}}
	l := newLoop(t, vm, md)
	ch, cancel := l.Store.Subscribe()
	defer cancel()
	l.Store.UpsertClaim("ai-vm", state.Claim{VM: "ai-vm", Profile: "Q-24C", Tier: state.TierAI})
	doc := <-ch
	if doc.Seq == 0 || doc.Claims[0].Status != state.ClaimReconciling {
		t.Fatalf("doc: %+v", doc)
	}
}

func fmtCalls(calls []string) string {
	out := ""
	for i, c := range calls {
		if i > 0 {
			out += ","
		}
		out += c
	}
	return out
}
```

- [ ] **Step 2: Run test to verify it fails** — `go test ./internal/reconcile/ -v` — Expected: FAIL (compile error).

- [ ] **Step 3: Implement** — `internal/reconcile/store.go`

```go
package reconcile

import (
	"sync"

	"edholm.dev/gpu-manager/internal/config"
	"edholm.dev/gpu-manager/internal/state"
)

type Store struct {
	mu         sync.Mutex
	cfg        *config.Config
	claims     map[string]state.Claim
	activating map[string]bool
	doc        state.Doc
	subs       map[int]chan state.Doc
	nextSub    int
}

func NewStore(cfg *config.Config) *Store {
	return &Store{cfg: cfg, claims: map[string]state.Claim{},
		activating: map[string]bool{}, subs: map[int]chan state.Doc{}}
}

func (s *Store) UpsertClaim(vm string, c state.Claim) {
	s.mu.Lock()
	c.Status = state.ClaimReconciling
	c.Reason, c.BlockedByActive = "", nil
	s.claims[vm] = c
	s.activating[vm] = true
	s.rebuildLocked()
	s.mu.Unlock()
}

func (s *Store) DeleteClaim(vm string) {
	s.mu.Lock()
	delete(s.claims, vm)
	delete(s.activating, vm)
	s.rebuildLocked()
	s.mu.Unlock()
}

func (s *Store) Snapshot() state.Doc {
	s.mu.Lock()
	defer s.mu.Unlock()
	return s.doc
}

func (s *Store) Subscribe() (<-chan state.Doc, func()) {
	s.mu.Lock()
	defer s.mu.Unlock()
	id := s.nextSub
	s.nextSub++
	ch := make(chan state.Doc, 16)
	s.subs[id] = ch
	return ch, func() {
		s.mu.Lock()
		defer s.mu.Unlock()
		delete(s.subs, id)
	}
}

// update applies fn to the doc under the lock, bumps seq and broadcasts.
func (s *Store) update(fn func(d *state.Doc)) {
	s.mu.Lock()
	fn(&s.doc)
	s.rebuildLocked()
	s.mu.Unlock()
}

func (s *Store) rebuildLocked() {
	s.doc.Claims = s.doc.Claims[:0]
	for _, vm := range sortedKeys(s.claims) {
		s.doc.Claims = append(s.doc.Claims, s.claims[vm])
	}
	s.doc.Seq++
	for _, ch := range s.subs {
		select {
		case ch <- s.doc:
		default: // slow subscriber: drop; it resyncs from the next event
		}
	}
}

func sortedKeys(m map[string]state.Claim) []string {
	keys := make([]string, 0, len(m))
	for k := range m {
		keys = append(keys, k)
	}
	for i := range keys { // insertion sort; n is tiny
		for j := i; j > 0 && keys[j] < keys[j-1]; j-- {
			keys[j], keys[j-1] = keys[j-1], keys[j]
		}
	}
	return keys
}
```

`internal/reconcile/loop.go`:

```go
package reconcile

import (
	"context"
	"fmt"
	"time"

	"edholm.dev/gpu-manager/internal/activity"
	"edholm.dev/gpu-manager/internal/config"
	"edholm.dev/gpu-manager/internal/drivers"
	"edholm.dev/gpu-manager/internal/state"
)

type VMDriver interface {
	Status(ctx context.Context, vmid int) (drivers.Power, error)
	Start(ctx context.Context, vmid int) error
	SuspendToDisk(ctx context.Context, vmid int) error
	Shutdown(ctx context.Context, vmid int, timeout time.Duration) error
	AttachMdev(ctx context.Context, vmid int, pci, uuid string) error
}

type MdevDriver interface {
	List() ([]string, error)
	Create(mdevType, uuid string) error
	TypeOf(uuid string) (string, error)
	DestroyAll() error
	VerifyEmpty(timeout time.Duration) error
}

type Loop struct {
	Cfg          *config.Config
	VM           VMDriver
	Mdev         MdevDriver
	Act          *activity.Activity
	Store        *Store
	NewUUID      func() string
	DialSunshine func(host string, port int) bool
	Sleep        func(time.Duration)
	Trigger      chan struct{}

	backoff     time.Duration
	nextAttempt time.Time
}

func (l *Loop) Run(ctx context.Context) {
	tick := time.NewTicker(5 * time.Second)
	defer tick.Stop()
	for {
		select {
		case <-ctx.Done():
			return
		case <-tick.C:
		case <-l.Trigger:
		}
		_ = l.ReconcileOnce(ctx)
	}
}

func (l *Loop) ReconcileOnce(ctx context.Context) error {
	if time.Now().Before(l.nextAttempt) {
		return nil
	}

	obs, err := l.observe(ctx)
	if err != nil {
		return l.fail("observe", err)
	}

	l.Store.mu.Lock()
	claims := make([]state.Claim, 0, len(l.Store.claims))
	for _, c := range l.Store.claims {
		claims = append(claims, c)
	}
	activating := map[string]bool{}
	for vm, v := range l.Store.activating {
		activating[vm] = v
	}
	l.Store.mu.Unlock()
	obs.Activating = activating

	sol := Solve(SolveInput{Claims: claims, Active: l.Act.Active,
		Profiles: l.Cfg.Profiles, Current: obs.Layout})
	l.publishStatuses(sol)

	steps := PlanSteps(sol, obs, l.Cfg)
	if err := l.execute(ctx, steps, sol); err != nil {
		return err
	}

	// Success: claims assigned and fully executed are satisfied.
	l.Store.mu.Lock()
	for _, vm := range sol.Assigned {
		if c, ok := l.Store.claims[vm]; ok {
			c.Status = state.ClaimSatisfied
			c.Reason, c.BlockedByActive = "", nil
			l.Store.claims[vm] = c
		}
		delete(l.Store.activating, vm)
	}
	l.Store.doc.Reconcile = nil
	l.Store.rebuildLocked()
	l.Store.mu.Unlock()
	l.backoff = 0
	return nil
}

func (l *Loop) observe(ctx context.Context) (Observed, error) {
	l.Act.Scan()
	obs := Observed{Power: map[string]drivers.Power{}, IdleFor: map[string]time.Duration{}}

	uuids, err := l.Mdev.List()
	if err != nil {
		return obs, err
	}
	if len(uuids) > 0 {
		if typ, err := l.Mdev.TypeOf(uuids[0]); err == nil {
			for name, p := range l.Cfg.Profiles {
				if p.MdevType == typ {
					obs.Layout = name
				}
			}
		}
	}

	// Keep prior VM assignments for known slices; new/unknown slices are free.
	prior := map[string]string{}
	for _, s := range l.Store.Snapshot().GPU.Slices {
		prior[s.UUID] = s.VM
	}
	for _, u := range uuids {
		obs.Slices = append(obs.Slices, state.Slice{UUID: u, VM: prior[u]})
	}

	var vms []state.VMState
	for _, name := range sortedVMNames(l.Cfg) {
		vm := l.Cfg.VMs[name]
		p, err := l.VM.Status(ctx, vm.VMID)
		if err != nil {
			return obs, fmt.Errorf("status %s: %w", name, err)
		}
		obs.Power[name] = p
		obs.IdleFor[name] = l.Act.IdleFor(name)
		sess := "idle"
		if l.Act.Active(name) {
			sess = "active"
		}
		vms = append(vms, state.VMState{Name: name, VMID: vm.VMID, Power: string(p),
			Session: sess, Slice: currentSlice(obs.Slices, name),
			SunshineReachable: p == drivers.PowerRunning && vm.Host != "" && l.DialSunshine(vm.Host, l.Cfg.SunshinePort)})
	}

	l.Store.update(func(d *state.Doc) {
		d.GPU = state.GPU{LayoutProfile: obs.Layout, Slices: obs.Slices}
		d.VMs = vms
	})
	return obs, nil
}

func (l *Loop) publishStatuses(sol Solution) {
	l.Store.mu.Lock()
	for vm, pend := range sol.Pending {
		if c, ok := l.Store.claims[vm]; ok {
			c.Status = state.ClaimPending
			c.Reason = pend.Reason
			c.BlockedByActive = pend.BlockedByActive
			l.Store.claims[vm] = c
		}
	}
	l.Store.rebuildLocked()
	l.Store.mu.Unlock()
}

func (l *Loop) execute(ctx context.Context, steps []Step, sol Solution) error {
	for _, st := range steps {
		l.Store.update(func(d *state.Doc) {
			d.Reconcile = &state.Reconcile{Phase: phaseOf(st.Kind),
				Step: fmt.Sprintf("%s %s", st.Kind, st.VM), StartedAt: time.Now()}
		})
		if err := l.runStep(ctx, st, sol); err != nil {
			return l.fail(string(st.Kind), err)
		}
	}
	return nil
}

func (l *Loop) runStep(ctx context.Context, st Step, sol Solution) error {
	vmid := l.Cfg.VMs[st.VM].VMID
	switch st.Kind {
	case StepSuspend:
		return l.VM.SuspendToDisk(ctx, vmid)
	case StepShutdown:
		return l.VM.Shutdown(ctx, vmid, 30*time.Second)
	case StepDestroyMdevs:
		if err := l.Mdev.DestroyAll(); err != nil {
			return err
		}
		return l.Mdev.VerifyEmpty(30 * time.Second)
	case StepCreateMdevs:
		p := l.Cfg.Profiles[sol.Layout]
		var slices []state.Slice
		for i := 0; i < p.MaxInstances; i++ {
			u := l.NewUUID()
			if err := l.Mdev.Create(p.MdevType, u); err != nil {
				return err
			}
			slices = append(slices, state.Slice{UUID: u})
		}
		l.Store.update(func(d *state.Doc) {
			d.GPU = state.GPU{LayoutProfile: sol.Layout, Slices: slices}
		})
		return nil
	case StepAttach:
		doc := l.Store.Snapshot()
		if st.SliceIndex >= len(doc.GPU.Slices) {
			return fmt.Errorf("attach %s: no slice %d", st.VM, st.SliceIndex)
		}
		u := doc.GPU.Slices[st.SliceIndex].UUID
		if err := l.VM.AttachMdev(ctx, vmid, l.Cfg.PCIAddress, u); err != nil {
			return err
		}
		l.Store.update(func(d *state.Doc) { d.GPU.Slices[st.SliceIndex].VM = st.VM })
		return nil
	case StepEnsureRunning:
		return l.VM.Start(ctx, vmid)
	case StepWaitSunshine:
		host := l.Cfg.VMs[st.VM].Host
		for i := 0; i < 10; i++ {
			if l.DialSunshine(host, l.Cfg.SunshinePort) {
				return nil
			}
			l.Sleep(9 * time.Second)
		}
		return fmt.Errorf("sunshine on %s not reachable", st.VM)
	}
	return fmt.Errorf("unknown step %q", st.Kind)
}

func (l *Loop) fail(step string, err error) error {
	if l.backoff == 0 {
		l.backoff = 5 * time.Second
	} else if l.backoff < 5*time.Minute {
		l.backoff *= 2
	}
	l.nextAttempt = time.Now().Add(l.backoff)

	l.Store.mu.Lock()
	for vm, c := range l.Store.claims {
		if c.Status == state.ClaimReconciling {
			c.Status = state.ClaimFailed
			c.Reason = fmt.Sprintf("%s: %v", step, err)
			l.Store.claims[vm] = c
		}
	}
	l.Store.doc.Reconcile = nil
	l.Store.rebuildLocked()
	l.Store.mu.Unlock()
	return err
}

func phaseOf(k StepKind) string {
	switch k {
	case StepSuspend, StepShutdown:
		return "displacing"
	case StepDestroyMdevs, StepCreateMdevs, StepAttach:
		return "reconfiguring_gpu"
	case StepEnsureRunning:
		return "waking_vm"
	case StepWaitSunshine:
		return "starting_stream"
	}
	return "reconciling"
}

func sortedVMNames(cfg *config.Config) []string {
	names := make([]string, 0, len(cfg.VMs))
	for n := range cfg.VMs {
		names = append(names, n)
	}
	for i := range names {
		for j := i; j > 0 && names[j] < names[j-1]; j-- {
			names[j], names[j-1] = names[j-1], names[j]
		}
	}
	return names
}
```

- [ ] **Step 4: Run test to verify it passes** — `go test ./internal/... -v` — Expected: PASS (all packages).

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -m "feat(loop): serialized reconcile executor with backoff and live state

The daemon's core: observes hypervisor reality, arbitrates claims,
executes step plans through the drivers and broadcasts a versioned
state document after every step. Failures mark claims and back off
instead of hammering destructive operations.

Co-authored-by: Claude"
```

---

### Task 9: HTTP API + SSE

**Files:**
- Create: `internal/server/server.go`
- Test: `internal/server/server_test.go`

**Interfaces:**
- Consumes: `reconcile.Store`, `config.Config`.
- Produces: `server.New(store *reconcile.Store, cfg *config.Config, trigger chan<- struct{}) http.Handler` serving:
  - `GET /v1/state` → 200, JSON `state.Doc`.
  - `PUT /v1/claims/{vm}` body `{"profile": "...", "tier": "...", "preempt_active": false}` → 200 + updated doc. `tier` optional (defaults to the VM's configured tier). 400 on unknown VM/profile/tier. Sends on `trigger` (non-blocking).
  - `DELETE /v1/claims/{vm}` → 204. Sends on `trigger`.
  - `GET /v1/events` → SSE: on connect and on every store update, `id: <seq>\ndata: <doc json>\n\n`; flushes each event; ends when client disconnects.

- [ ] **Step 1: Write the failing test** — `internal/server/server_test.go`

```go
package server

import (
	"bufio"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"

	"edholm.dev/gpu-manager/internal/config"
	"edholm.dev/gpu-manager/internal/reconcile"
	"edholm.dev/gpu-manager/internal/state"
)

func testServer(t *testing.T) (*httptest.Server, *reconcile.Store, chan struct{}) {
	t.Helper()
	cfg := &config.Config{
		Profiles: map[string]config.Profile{"Q-24C": {VRAMMB: 24576, MaxInstances: 1, MdevType: "nvidia-261"}},
		VMs:      map[string]config.VM{"ai-vm": {VMID: 300, Tier: "ai"}},
	}
	store := reconcile.NewStore(cfg)
	trigger := make(chan struct{}, 8)
	ts := httptest.NewServer(New(store, cfg, trigger))
	t.Cleanup(ts.Close)
	return ts, store, trigger
}

func TestPutClaimValidatesAndTriggers(t *testing.T) {
	ts, store, trigger := testServer(t)

	req, _ := http.NewRequest(http.MethodPut, ts.URL+"/v1/claims/ai-vm",
		strings.NewReader(`{"profile":"Q-24C"}`))
	resp, err := http.DefaultClient.Do(req)
	if err != nil || resp.StatusCode != 200 {
		t.Fatalf("resp: %v %v", resp.StatusCode, err)
	}
	var doc state.Doc
	if err := json.NewDecoder(resp.Body).Decode(&doc); err != nil {
		t.Fatal(err)
	}
	if len(doc.Claims) != 1 || doc.Claims[0].Tier != state.TierAI {
		t.Fatalf("claims: %+v", doc.Claims) // tier defaulted from config
	}
	select {
	case <-trigger:
	default:
		t.Fatal("expected reconcile trigger")
	}
	if len(store.Snapshot().Claims) != 1 {
		t.Fatal("claim not stored")
	}

	// unknown profile → 400
	req, _ = http.NewRequest(http.MethodPut, ts.URL+"/v1/claims/ai-vm",
		strings.NewReader(`{"profile":"Q-99C"}`))
	resp, _ = http.DefaultClient.Do(req)
	if resp.StatusCode != 400 {
		t.Fatalf("want 400, got %d", resp.StatusCode)
	}
}

func TestDeleteClaim(t *testing.T) {
	ts, store, _ := testServer(t)
	store.UpsertClaim("ai-vm", state.Claim{VM: "ai-vm", Profile: "Q-24C", Tier: state.TierAI})
	req, _ := http.NewRequest(http.MethodDelete, ts.URL+"/v1/claims/ai-vm", nil)
	resp, _ := http.DefaultClient.Do(req)
	if resp.StatusCode != 204 || len(store.Snapshot().Claims) != 0 {
		t.Fatalf("status %d, claims %v", resp.StatusCode, store.Snapshot().Claims)
	}
}

func TestEventsStreamsDocs(t *testing.T) {
	ts, store, _ := testServer(t)
	resp, err := http.Get(ts.URL + "/v1/events")
	if err != nil {
		t.Fatal(err)
	}
	defer resp.Body.Close()
	r := bufio.NewReader(resp.Body)

	readEvent := func() string {
		var data string
		for {
			line, err := r.ReadString('\n')
			if err != nil {
				t.Fatal(err)
			}
			if strings.HasPrefix(line, "data: ") {
				data = strings.TrimSpace(strings.TrimPrefix(line, "data: "))
			}
			if line == "\n" {
				return data
			}
		}
	}

	first := readEvent() // initial snapshot on connect
	if !strings.Contains(first, `"seq"`) {
		t.Fatalf("initial event: %s", first)
	}
	store.UpsertClaim("ai-vm", state.Claim{VM: "ai-vm", Profile: "Q-24C", Tier: state.TierAI})
	if !strings.Contains(readEvent(), `"ai-vm"`) {
		t.Fatal("update event missing claim")
	}
}
```

- [ ] **Step 2: Run test to verify it fails** — `go test ./internal/server/ -v` — Expected: FAIL (compile error).

- [ ] **Step 3: Implement** — `internal/server/server.go`

```go
// Package server is the thin HTTP/SSE veneer over the store — designed to be
// replaced wholesale by a pubsub transport later.
package server

import (
	"encoding/json"
	"fmt"
	"net/http"

	"edholm.dev/gpu-manager/internal/config"
	"edholm.dev/gpu-manager/internal/reconcile"
	"edholm.dev/gpu-manager/internal/state"
)

type claimBody struct {
	Profile       string `json:"profile"`
	Tier          string `json:"tier"`
	PreemptActive bool   `json:"preempt_active"`
}

func New(store *reconcile.Store, cfg *config.Config, trigger chan<- struct{}) http.Handler {
	mux := http.NewServeMux()

	kick := func() {
		select {
		case trigger <- struct{}{}:
		default:
		}
	}

	mux.HandleFunc("GET /v1/state", func(w http.ResponseWriter, r *http.Request) {
		writeJSON(w, store.Snapshot())
	})

	mux.HandleFunc("PUT /v1/claims/{vm}", func(w http.ResponseWriter, r *http.Request) {
		vm := r.PathValue("vm")
		vmCfg, ok := cfg.VMs[vm]
		if !ok {
			http.Error(w, fmt.Sprintf("unknown vm %q", vm), http.StatusBadRequest)
			return
		}
		var body claimBody
		if err := json.NewDecoder(r.Body).Decode(&body); err != nil {
			http.Error(w, err.Error(), http.StatusBadRequest)
			return
		}
		if _, ok := cfg.Profiles[body.Profile]; !ok {
			http.Error(w, fmt.Sprintf("unknown profile %q", body.Profile), http.StatusBadRequest)
			return
		}
		tier := body.Tier
		if tier == "" {
			tier = vmCfg.Tier
		}
		switch state.Tier(tier) {
		case state.TierGame, state.TierAI, state.TierBackground:
		default:
			http.Error(w, fmt.Sprintf("invalid tier %q", tier), http.StatusBadRequest)
			return
		}
		store.UpsertClaim(vm, state.Claim{VM: vm, Profile: body.Profile,
			Tier: state.Tier(tier), PreemptActive: body.PreemptActive})
		kick()
		writeJSON(w, store.Snapshot())
	})

	mux.HandleFunc("DELETE /v1/claims/{vm}", func(w http.ResponseWriter, r *http.Request) {
		store.DeleteClaim(r.PathValue("vm"))
		kick()
		w.WriteHeader(http.StatusNoContent)
	})

	mux.HandleFunc("GET /v1/events", func(w http.ResponseWriter, r *http.Request) {
		fl, ok := w.(http.Flusher)
		if !ok {
			http.Error(w, "streaming unsupported", http.StatusInternalServerError)
			return
		}
		w.Header().Set("Content-Type", "text/event-stream")
		w.Header().Set("Cache-Control", "no-cache")

		ch, cancel := store.Subscribe()
		defer cancel()

		send := func(doc state.Doc) bool {
			b, err := json.Marshal(doc)
			if err != nil {
				return false
			}
			_, err = fmt.Fprintf(w, "id: %d\ndata: %s\n\n", doc.Seq, b)
			fl.Flush()
			return err == nil
		}
		if !send(store.Snapshot()) {
			return
		}
		for {
			select {
			case <-r.Context().Done():
				return
			case doc := <-ch:
				if !send(doc) {
					return
				}
			}
		}
	})

	return mux
}

func writeJSON(w http.ResponseWriter, v any) {
	w.Header().Set("Content-Type", "application/json")
	_ = json.NewEncoder(w).Encode(v)
}
```

- [ ] **Step 4: Run test to verify it passes** — `go test ./internal/server/ -v` — Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -m "feat(server): claims and state over HTTP with SSE event stream

The declarative contract home-player consumes: read state, publish
desires, watch events. Kept deliberately thin so a pubsub transport
can replace it without touching the reconciler.

Co-authored-by: Claude"
```

---

### Task 10: ctl CLI

**Files:**
- Create: `internal/ctl/ctl.go`
- Test: `internal/ctl/ctl_test.go`

**Interfaces:**
- Consumes: the HTTP API (Task 9).
- Produces: `ctl.Run(args []string, out io.Writer) error` implementing:
  - `status` → GET /v1/state, pretty-print layout, VMs, claims.
  - `watch` → stream /v1/events, print one summary line per event.
  - `claim <vm> --profile <P> [--tier <T>] [--preempt-active]` → PUT.
  - `release <vm>` → DELETE.
  - Global `--server http://127.0.0.1:8080` (default).
- This is the manual AI-mode lever: `gpu-manager ctl claim ai-vm --profile Q-24C --tier ai`.

- [ ] **Step 1: Write the failing test** — `internal/ctl/ctl_test.go`

```go
package ctl

import (
	"bytes"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
)

func TestClaimPutsAndStatusPrints(t *testing.T) {
	var gotPath, gotBody string
	ts := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.Method == http.MethodPut {
			gotPath = r.URL.Path
			var b bytes.Buffer
			_, _ = b.ReadFrom(r.Body)
			gotBody = b.String()
			w.Write([]byte(`{"seq":1,"gpu":{"layout_profile":"Q-24C","slices":[]},"vms":[],"claims":[]}`))
			return
		}
		w.Write([]byte(`{"seq":2,"gpu":{"layout_profile":"Q-24C","slices":[]},"vms":[{"name":"ai-vm","vmid":300,"power":"running","session":"idle","sunshine_reachable":false}],"claims":[{"vm":"ai-vm","profile":"Q-24C","tier":"ai","status":"satisfied"}]}`))
	}))
	defer ts.Close()

	var out bytes.Buffer
	err := Run([]string{"--server", ts.URL, "claim", "ai-vm", "--profile", "Q-24C", "--tier", "ai"}, &out)
	if err != nil {
		t.Fatal(err)
	}
	if gotPath != "/v1/claims/ai-vm" {
		t.Fatalf("path: %s", gotPath)
	}
	var body map[string]any
	if err := json.Unmarshal([]byte(gotBody), &body); err != nil || body["profile"] != "Q-24C" || body["tier"] != "ai" {
		t.Fatalf("body: %s", gotBody)
	}

	out.Reset()
	if err := Run([]string{"--server", ts.URL, "status"}, &out); err != nil {
		t.Fatal(err)
	}
	s := out.String()
	if !strings.Contains(s, "Q-24C") || !strings.Contains(s, "ai-vm") || !strings.Contains(s, "satisfied") {
		t.Fatalf("status output: %s", s)
	}
}

func TestReleaseDeletes(t *testing.T) {
	var gotMethod, gotPath string
	ts := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		gotMethod, gotPath = r.Method, r.URL.Path
		w.WriteHeader(204)
	}))
	defer ts.Close()
	var out bytes.Buffer
	if err := Run([]string{"--server", ts.URL, "release", "ai-vm"}, &out); err != nil {
		t.Fatal(err)
	}
	if gotMethod != "DELETE" || gotPath != "/v1/claims/ai-vm" {
		t.Fatalf("%s %s", gotMethod, gotPath)
	}
}
```

- [ ] **Step 2: Run test to verify it fails** — `go test ./internal/ctl/ -v` — Expected: FAIL (compile error).

- [ ] **Step 3: Implement** — `internal/ctl/ctl.go`

```go
// Package ctl implements the operator CLI — the manual lever for the AI
// scenario until an AI stack publishes claims itself.
package ctl

import (
	"bufio"
	"bytes"
	"encoding/json"
	"flag"
	"fmt"
	"io"
	"net/http"
	"strings"

	"edholm.dev/gpu-manager/internal/state"
)

func Run(args []string, out io.Writer) error {
	fs := flag.NewFlagSet("ctl", flag.ContinueOnError)
	server := fs.String("server", "http://127.0.0.1:8080", "daemon base URL")
	if err := fs.Parse(args); err != nil {
		return err
	}
	rest := fs.Args()
	if len(rest) == 0 {
		return fmt.Errorf("usage: ctl [--server URL] status|watch|claim|release ...")
	}
	switch rest[0] {
	case "status":
		return status(*server, out)
	case "watch":
		return watch(*server, out)
	case "claim":
		return claim(*server, rest[1:], out)
	case "release":
		if len(rest) < 2 {
			return fmt.Errorf("usage: ctl release <vm>")
		}
		return release(*server, rest[1], out)
	}
	return fmt.Errorf("unknown subcommand %q", rest[0])
}

func getDoc(server string) (state.Doc, error) {
	var doc state.Doc
	resp, err := http.Get(server + "/v1/state")
	if err != nil {
		return doc, err
	}
	defer resp.Body.Close()
	return doc, json.NewDecoder(resp.Body).Decode(&doc)
}

func printDoc(out io.Writer, doc state.Doc) {
	fmt.Fprintf(out, "layout: %s  (seq %d)\n", doc.GPU.LayoutProfile, doc.Seq)
	for _, s := range doc.GPU.Slices {
		vm := s.VM
		if vm == "" {
			vm = "-"
		}
		fmt.Fprintf(out, "  slice %s -> %s\n", s.UUID, vm)
	}
	for _, v := range doc.VMs {
		fmt.Fprintf(out, "vm %-12s %-8s session=%-6s sunshine=%v\n", v.Name, v.Power, v.Session, v.SunshineReachable)
	}
	for _, c := range doc.Claims {
		line := fmt.Sprintf("claim %-12s %-6s tier=%-10s %s", c.VM, c.Profile, c.Tier, c.Status)
		if c.Reason != "" {
			line += " (" + c.Reason + ")"
		}
		fmt.Fprintln(out, line)
	}
}

func status(server string, out io.Writer) error {
	doc, err := getDoc(server)
	if err != nil {
		return err
	}
	printDoc(out, doc)
	return nil
}

func watch(server string, out io.Writer) error {
	resp, err := http.Get(server + "/v1/events")
	if err != nil {
		return err
	}
	defer resp.Body.Close()
	sc := bufio.NewScanner(resp.Body)
	sc.Buffer(make([]byte, 1<<20), 1<<20)
	for sc.Scan() {
		line := sc.Text()
		if !strings.HasPrefix(line, "data: ") {
			continue
		}
		var doc state.Doc
		if err := json.Unmarshal([]byte(strings.TrimPrefix(line, "data: ")), &doc); err != nil {
			continue
		}
		phase := "idle"
		if doc.Reconcile != nil {
			phase = doc.Reconcile.Phase + ": " + doc.Reconcile.Step
		}
		fmt.Fprintf(out, "[%d] layout=%s %s\n", doc.Seq, doc.GPU.LayoutProfile, phase)
	}
	return sc.Err()
}

func claim(server string, args []string, out io.Writer) error {
	fs := flag.NewFlagSet("claim", flag.ContinueOnError)
	profile := fs.String("profile", "", "GPU profile, e.g. Q-24C")
	tier := fs.String("tier", "", "game|ai|background (default: VM's configured tier)")
	preempt := fs.Bool("preempt-active", false, "outrank active sessions (explicit preemption)")
	if len(args) < 1 {
		return fmt.Errorf("usage: ctl claim <vm> --profile <P> [--tier T] [--preempt-active]")
	}
	vm := args[0]
	if err := fs.Parse(args[1:]); err != nil {
		return err
	}
	if *profile == "" {
		return fmt.Errorf("--profile is required")
	}
	body, _ := json.Marshal(map[string]any{
		"profile": *profile, "tier": *tier, "preempt_active": *preempt,
	})
	req, err := http.NewRequest(http.MethodPut, server+"/v1/claims/"+vm, bytes.NewReader(body))
	if err != nil {
		return err
	}
	req.Header.Set("Content-Type", "application/json")
	resp, err := http.DefaultClient.Do(req)
	if err != nil {
		return err
	}
	defer resp.Body.Close()
	if resp.StatusCode != 200 {
		msg, _ := io.ReadAll(resp.Body)
		return fmt.Errorf("claim rejected: %s", strings.TrimSpace(string(msg)))
	}
	var doc state.Doc
	if err := json.NewDecoder(resp.Body).Decode(&doc); err != nil {
		return err
	}
	printDoc(out, doc)
	return nil
}

func release(server, vm string, out io.Writer) error {
	req, err := http.NewRequest(http.MethodDelete, server+"/v1/claims/"+vm, nil)
	if err != nil {
		return err
	}
	resp, err := http.DefaultClient.Do(req)
	if err != nil {
		return err
	}
	resp.Body.Close()
	fmt.Fprintf(out, "released %s\n", vm)
	return nil
}
```

Note: the empty-`tier` case relies on the server defaulting to the VM's configured tier; the server treats `"tier": ""` as absent (Task 9 already does — `tier == ""` → config default).

- [ ] **Step 4: Run test to verify it passes** — `go test ./internal/ctl/ -v` — Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -m "feat(ctl): operator CLI for status, watch, claim and release

Makes the AI-exclusive scenario exercisable today: one command claims
the full card, suspends idle gaming VMs and hands the GPU to a VM,
before any AI serving stack exists.

Co-authored-by: Claude"
```

---

### Task 11: Main wiring, systemd unit, packaging

**Files:**
- Create: `cmd/gpu-manager/main.go`
- Create: `packaging/gpu-manager.service`, `justfile`, `README.md`

**Interfaces:**
- Consumes: everything.
- Produces: `gpu-manager serve --config <path>` and `gpu-manager ctl ...` binary.

- [ ] **Step 1: Implement main** — `cmd/gpu-manager/main.go`

```go
package main

import (
	"context"
	"crypto/rand"
	"flag"
	"fmt"
	"log"
	"net"
	"net/http"
	"os"
	"os/signal"
	"syscall"
	"time"

	"edholm.dev/gpu-manager/internal/activity"
	"edholm.dev/gpu-manager/internal/config"
	"edholm.dev/gpu-manager/internal/ctl"
	"edholm.dev/gpu-manager/internal/drivers"
	"edholm.dev/gpu-manager/internal/reconcile"
	"edholm.dev/gpu-manager/internal/server"
)

func main() {
	if len(os.Args) < 2 {
		fmt.Fprintln(os.Stderr, "usage: gpu-manager serve|ctl ...")
		os.Exit(2)
	}
	switch os.Args[1] {
	case "serve":
		if err := serve(os.Args[2:]); err != nil {
			log.Fatal(err)
		}
	case "ctl":
		if err := ctl.Run(os.Args[2:], os.Stdout); err != nil {
			fmt.Fprintln(os.Stderr, err)
			os.Exit(1)
		}
	default:
		fmt.Fprintf(os.Stderr, "unknown command %q\n", os.Args[1])
		os.Exit(2)
	}
}

func serve(args []string) error {
	fs := flag.NewFlagSet("serve", flag.ExitOnError)
	cfgPath := fs.String("config", "/etc/gpu-manager/config.yaml", "config file")
	_ = fs.Parse(args)

	cfg, err := config.Load(*cfgPath)
	if err != nil {
		return err
	}

	var vmNames []string
	for n := range cfg.VMs {
		vmNames = append(vmNames, n)
	}

	store := reconcile.NewStore(cfg)
	trigger := make(chan struct{}, 8)
	loop := &reconcile.Loop{
		Cfg:   cfg,
		VM:    &drivers.QM{R: drivers.ExecRunner{}},
		Mdev:  &drivers.Mdev{SysRoot: "/sys", PCI: cfg.PCIAddress, Sleep: time.Sleep},
		Act:   activity.New(cfg.SessionDir, time.Now, vmNames),
		Store: store,
		NewUUID: func() string {
			b := make([]byte, 16)
			_, _ = rand.Read(b)
			b[6] = (b[6] & 0x0f) | 0x40
			b[8] = (b[8] & 0x3f) | 0x80
			return fmt.Sprintf("%x-%x-%x-%x-%x", b[0:4], b[4:6], b[6:8], b[8:10], b[10:16])
		},
		DialSunshine: func(host string, port int) bool {
			c, err := net.DialTimeout("tcp", fmt.Sprintf("%s:%d", host, port), 2*time.Second)
			if err != nil {
				return false
			}
			c.Close()
			return true
		},
		Sleep:   time.Sleep,
		Trigger: trigger,
	}

	ctx, stop := signal.NotifyContext(context.Background(), syscall.SIGINT, syscall.SIGTERM)
	defer stop()
	go loop.Run(ctx)

	srv := &http.Server{Addr: cfg.Listen, Handler: server.New(store, cfg, trigger)}
	go func() {
		<-ctx.Done()
		shutdownCtx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
		defer cancel()
		_ = srv.Shutdown(shutdownCtx)
	}()
	log.Printf("gpu-manager listening on %s", cfg.Listen)
	if err := srv.ListenAndServe(); err != http.ErrServerClosed {
		return err
	}
	return nil
}
```

- [ ] **Step 2: Packaging** — `packaging/gpu-manager.service`:

```ini
[Unit]
Description=GPU slice and VM claim reconciler
After=network-online.target pve-cluster.service
Wants=network-online.target

[Service]
ExecStart=/usr/local/bin/gpu-manager serve --config /etc/gpu-manager/config.yaml
Restart=on-failure
RestartSec=5

[Install]
WantedBy=multi-user.target
```

`justfile`:

```make
test:
    go test ./...

build:
    CGO_ENABLED=0 go build -o gpu-manager ./cmd/gpu-manager

vet:
    go vet ./...

check: vet test build
```

`README.md`: one page — what it is (claims → reconciled vGPU layout), the four HTTP endpoints with a curl example each, the ctl commands, config reference (point at `config.example.yaml`), and the AI-exclusive one-liner.

- [ ] **Step 3: Verify build and full suite**

Run: `just check` (or `go vet ./... && go test ./... && CGO_ENABLED=0 go build -o gpu-manager ./cmd/gpu-manager`)
Expected: vet clean, all tests PASS, binary produced.

- [ ] **Step 4: Smoke test locally (no hypervisor needed)**

```bash
cat > /tmp/claude-1000/-home-daniele-Repos-home-player/ed59bff8-5b05-438e-8ec2-d2ef7f77b50a/scratchpad/gm-config.yaml <<'EOF'
listen: "127.0.0.1:18080"
pci_address: "0000:41:00.0"
session_dir: /tmp
profiles:
  Q-24C: {vram_mb: 24576, max_instances: 1, mdev_type: nvidia-261}
vms: {}
EOF
./gpu-manager serve --config /tmp/claude-1000/-home-daniele-Repos-home-player/ed59bff8-5b05-438e-8ec2-d2ef7f77b50a/scratchpad/gm-config.yaml &
sleep 1
./gpu-manager ctl --server http://127.0.0.1:18080 status
kill %1
```

Expected: `layout:   (seq N)` printed, no VMs/claims. (qm/sysfs calls only happen when VMs are configured, and status errors surface as failed observe + backoff, not a crash.)

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -m "feat(daemon): wire serve command, systemd unit and packaging

Single static binary the installer drops on the Proxmox host: reconcile
loop, HTTP/SSE server and operator CLI behind one entry point.

Co-authored-by: Claude"
```

---

### Task 12: Manual verification on the workstation (gate, not code)

**Files:** none (operator checklist; do not automate).

- [ ] Copy binary + real config (all six profiles, real VMIDs from terranse's vm-map, real session dir) to the Proxmox host; run `gpu-manager serve` in a tmux — **do not** disable the old units yet, but stop `session-watcher.service` first (two mutators must never run together): `systemctl stop session-watcher.service`.
- [ ] `gpu-manager ctl status` shows real layout, VM powers, session states.
- [ ] With all gaming VMs idle: `gpu-manager ctl claim <ai-or-spare-vm> --profile Q-24C --tier ai` → watch displacement (idle VMs suspend), mdev rebuild, claim `satisfied`. Verify `nvidia-smi vgpu` shows one Q-24C device.
- [ ] Start a Moonlight session against a gaming VM, then repeat the AI claim → claim goes `pending` with `blocked_by_active`; re-claim with `--preempt-active` → session VM suspends, AI claim satisfied.
- [ ] `ctl release` + a game claim → layout returns, VM resumes, Sunshine reachable.
- [ ] Kill the daemon mid-idle and restart → state doc rebuilds from observation; no spurious reconfigure (layout recovery via mdev type).
- [ ] Record results in the repo README under a "Verified on hardware" note; only then plan the terranse role swap (separate repo, out of scope here).

---

## Verification checklist (plan self-review — done)

- Spec §4.1 deployment → Tasks 1, 11, 12. §4.2 state model → Tasks 2, 6. §4.3 reconcile loop (incl. idle-suspend, safety gate, backoff) → Tasks 5, 7, 8. §4.4 API → Task 9. §4.5 CLI → Task 10. Risks §10 (suspend-todisk reliability) → Task 12 gates on real hardware.
- Type/symbol consistency verified across tasks (Solution/Observed/Step names, driver interfaces match Task 3/4 concrete types).
- Known simplifications carried from spec: slice→VM assignment recovery after daemon restart is observational (running VMs keep slices; attach skipped for running VMs on unchanged layout).
