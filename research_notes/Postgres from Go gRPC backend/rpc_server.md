# Go connect-go server over PostgreSQL on Cloud Run

Checked 2027-01-01. "Local test" means a test I ran; its exact scope is under "What was tested". Doc URLs were fetched that day. Package name `app.v1`, module `example.com/backend` and the tables are neutral placeholders.

## Versions, layout and code generation

### Takeaway
Use **connect-go v2** (`connectrpc.com/connect/v2` v2.2.0). It was released in October 2026, and most tutorials still show the incompatible v1 API. Plain-message ("simple") handlers are the only style in v2.

### Cited Findings

| Component | Version | Date | Source |
|---|---|---|---|
| Go | 1.27.5 | | [go.dev/dl](https://go.dev/dl/?mode=json) |
| connectrpc.com/connect/v2 | v2.2.0 | 2026-12-09 | [proxy](https://proxy.golang.org/connectrpc.com/connect/v2/@latest) |
| connectrpc.com/connect (v1) | v1.21.1 | 2026-10-14 | [proxy](https://proxy.golang.org/connectrpc.com/connect/@latest) |
| connectrpc.com/validate | v0.9.0 | 2026-10-08 | [proxy](https://proxy.golang.org/connectrpc.com/validate/@latest) |
| connectrpc.com/grpchealth/v2 | v2.1.0 | 2026-11-12 | [proxy](https://proxy.golang.org/connectrpc.com/grpchealth/v2/@latest) |
| connectrpc.com/grpcreflect/v2 | v2.0.0 | 2026-10-07 | [proxy](https://proxy.golang.org/connectrpc.com/grpcreflect/v2/@latest) |
| connectrpc.com/cors | v0.1.0 | 2024-01-12 | [proxy](https://proxy.golang.org/connectrpc.com/cors/@latest) |
| buf CLI | v1.76.0 | 2026-12-03 | [proxy](https://proxy.golang.org/github.com/bufbuild/buf/@latest) |
| protoc-gen-go (google.golang.org/protobuf) | v1.36.12 | 2026-08-10 | [proxy](https://proxy.golang.org/google.golang.org/protobuf/@latest) |
| protoc-gen-connect-go | ships in connect/v2 v2.2.0 | | [v2 guide](https://github.com/connectrpc/connect-go/blob/v2.2.0/docs/v2-guide.md) |
| buf.build/go/protovalidate | v1.4.1 | 2026-11-13 | [proxy](https://proxy.golang.org/buf.build/go/protovalidate/@latest) |
| google.golang.org/api (idtoken) | v0.319.0 | 2026-12-14 | [proxy](https://proxy.golang.org/google.golang.org/api/@latest) |
| cloud.google.com/go/storage | v1.72.0 | 2026-12-17 | [proxy](https://proxy.golang.org/cloud.google.com/go/storage/@latest) |
| github.com/jackc/pgx/v5 | v5.14.1 | 2026-12-26 | [proxy](https://proxy.golang.org/github.com/jackc/pgx/v5/@latest) |
| github.com/rs/cors | **v1.11.1** (used and tested) | 2024-08-29 | [proxy](https://proxy.golang.org/github.com/rs/cors/@v/v1.11.1.info) |

- rs/cors v1.12.0 was tagged on 2027-01-01, the day of this research — [proxy](https://proxy.golang.org/github.com/rs/cors/@latest). It was not tested. `go get ...@latest` would select it, so pin v1.11.1.
- v2 changes the Go API, not the wire protocol. `connect.Request[T]`/`Response[T]` are gone, and "the `simple` option is now the only shape" — [v2.0.0 release](https://github.com/connectrpc/connect-go/releases/tag/v2.0.0). The v2 generator rejects the old `simple` flag — [v2 guide](https://github.com/connectrpc/connect-go/blob/v2.2.0/docs/v2-guide.md).
- v1 still gets bug fixes and security patches indefinitely — [v2 guide](https://github.com/connectrpc/connect-go/blob/v2.2.0/docs/v2-guide.md).
- v1 to v2 names: `NewXServiceHandler` → `RegisterXServiceHandler(server, impl)` plus `connecthttp.Mount(mux, server)`; `connect.NewError(code, err)` → `connect.NewError(code, "message").WithCause(err)` — [v2 guide](https://github.com/connectrpc/connect-go/blob/v2.2.0/docs/v2-guide.md).
- **Source conflict:** the v2 guide lists `connectrpc.com/validate/v2`, but the module proxy returns 404 for it — [proxy](https://proxy.golang.org/connectrpc.com/validate/v2/@latest). The current docs import `connectrpc.com/validate` and call `validate.NewServerInterceptor()` — [Getting started](https://connectrpc.com/docs/go/getting-started/). The second form compiles (local test). Likewise `connectrpc.com/authn/v2` is not on the proxy — [proxy](https://proxy.golang.org/connectrpc.com/authn/v2/@latest). It is not needed here.
- Official docs install the plugins as Go tools and call them with `local: [go, tool, ...]` — [Getting started](https://connectrpc.com/docs/go/getting-started/). This pins plugin versions in `go.mod`.

**Layout** (fits an existing `protos/`, `internal/`, `db_models/`, `migrations/` plan):

```
backend/
  buf.yaml  buf.gen.yaml  buf.lock  go.mod  Dockerfile
  protos/app/v1/project.proto      # source of truth
  gen/                             # generated; never edit
  cmd/server/main.go               # wiring only
  internal/auth/                   # ID token interceptor
  internal/rpcerr/                 # database error -> RPC code
  internal/obs/                    # logs, recovery, deadline, slow queries
  internal/store/                  # all SQL or ORM code
  internal/service/                # RPC handlers, proto <-> store conversion
  internal/httpserver/             # mux, CORS, health, http.Server
  internal/gcs/                    # signed URLs
```

**Commands** (run in this order; all run locally):

```sh
go mod init example.com/backend
go get -tool google.golang.org/protobuf/cmd/protoc-gen-go@v1.36.12
go get -tool connectrpc.com/connect/v2/cmd/protoc-gen-connect-go@v2.2.0
go install github.com/bufbuild/buf/cmd/buf@v1.76.0     # took about 85 s here
go get connectrpc.com/connect/v2@v2.2.0 connectrpc.com/validate@v0.9.0 \
  connectrpc.com/grpchealth/v2@v2.1.0 connectrpc.com/grpcreflect/v2@v2.0.0 \
  connectrpc.com/cors@v0.1.0 github.com/rs/cors@v1.11.1 \
  google.golang.org/api@v0.319.0 cloud.google.com/go/storage@v1.72.0 \
  github.com/jackc/pgx/v5@v5.14.1 buf.build/go/protovalidate@v1.4.1
buf dep update     # writes buf.lock; needed for buf/validate/validate.proto
buf format -w && buf lint && buf generate
go mod tidy
```

`buf.yaml`:
```yaml
version: v2
modules:
  - path: protos
deps:
  - buf.build/bufbuild/protovalidate
lint:
  use:
    - STANDARD
breaking:
  use:
    - FILE
```
`buf.gen.yaml`:
```yaml
version: v2
clean: true
managed:
  enabled: true
  override:
    - file_option: go_package_prefix
      value: example.com/backend/gen
  disable:
    - file_option: go_package
      module: buf.build/bufbuild/protovalidate
plugins:
  - local: [go, tool, protoc-gen-go]
    out: gen
    opt: paths=source_relative
  - local: [go, tool, protoc-gen-connect-go]
    out: gen
    opt: paths=source_relative
```
- `clean: true` deletes `gen/` before generating, so removed messages do not linger. Never put hand-written files in `gen/`.
- The `disable` block stops managed mode from rewriting protovalidate's own Go package. It is part of the official example — [Getting started](https://connectrpc.com/docs/go/getting-started/).

`protos/app/v1/project.proto`:
```proto
syntax = "proto3";
package app.v1;

import "buf/validate/validate.proto";
import "google/protobuf/field_mask.proto";
import "google/protobuf/timestamp.proto";

service ProjectService {
  rpc CreateProject(CreateProjectRequest) returns (CreateProjectResponse) {
    option idempotency_level = IDEMPOTENT;
  }
  rpc GetProject(GetProjectRequest) returns (GetProjectResponse) {
    option idempotency_level = NO_SIDE_EFFECTS;
  }
  rpc ListProjects(ListProjectsRequest) returns (ListProjectsResponse) {
    option idempotency_level = NO_SIDE_EFFECTS;
  }
  rpc UpdateProject(UpdateProjectRequest) returns (UpdateProjectResponse) {
    option idempotency_level = IDEMPOTENT;
  }
}

enum ProjectStatus {
  PROJECT_STATUS_UNSPECIFIED = 0;
  PROJECT_STATUS_PLANNING = 1;
  PROJECT_STATUS_DONE = 2;
}

message Project {
  string id = 1;
  string name = 2;
  ProjectStatus status = 3;
  optional string recipient = 4;
  google.protobuf.Timestamp created_at = 5;
}

message CreateProjectRequest {
  // Client-generated UUID. Reusing it makes a retry safe.
  string id = 1 [(buf.validate.field).string.uuid = true];
  string name = 2 [(buf.validate.field).string = {
    min_len: 1
    max_len: 200
  }];
  ProjectStatus status = 3 [(buf.validate.field).enum = {
    defined_only: true
    not_in: [0]
  }];
}
message CreateProjectResponse {
  Project project = 1;
}

message GetProjectRequest {
  string id = 1 [(buf.validate.field).string.uuid = true];
}
message GetProjectResponse {
  Project project = 1;
}

message ListProjectsRequest {
  int32 page_size = 1 [(buf.validate.field).int32.gte = 0];
  string page_token = 2 [(buf.validate.field).string.max_len = 512];
}
message ListProjectsResponse {
  repeated Project projects = 1;
  string next_page_token = 2;
}

message UpdateProjectRequest {
  Project project = 1 [(buf.validate.field).required = true];
  google.protobuf.FieldMask update_mask = 2 [(buf.validate.field).required = true];
}
message UpdateProjectResponse {
  Project project = 1;
}
```
- Protovalidate failures return `invalid_argument` with a structured violation detail — [validate v0.9.0 source](https://pkg.go.dev/connectrpc.com/validate@v0.9.0). Example message (local test): `id: must be a valid UUID`.
- `NO_SIDE_EFFECTS` lets Connect clients use HTTP GET — [GET docs](https://connectrpc.com/docs/go/get-requests-and-caching/).

### Inferences
- Start on v2. v1 still works, but a new project would only have to migrate later.
- Commit `gen/` so the Docker build needs no buf and no network access to the Buf registry. CI can run `buf generate` and fail on a diff.
- Handlers must check masked fields themselves. Rules on `Project` would reject partial updates that leave other fields empty.

### Gaps
- The Buf registry's free-tier limits were not checked. Local plugins avoid remote generation.

## HTTP/2, protocols, timeouts, shutdown and CORS

### Takeaway
One `http.Server` with HTTP/1 and unencrypted HTTP/2 both enabled serves native gRPC, gRPC-Web and Connect on one port. Deploy with `--use-http2`. Never remove HTTP/1 from the server.

### Cited Findings
- "Cloud Run downgrades incoming requests from HTTP/2 to HTTP/1, except for native gRPC traffic." End-to-end HTTP/2 needs h2c, because Google terminates TLS — [Cloud Run HTTP/2](https://docs.cloud.google.com/run/docs/configuring/http2).
- Google recommends the setting for gRPC: "some simple gRPC features work without using HTTP/2, many gRPC features, such as streaming and metadata, require HTTP/2" — [Cloud Run gRPC](https://docs.cloud.google.com/run/docs/triggering/grpc).
- Go 1.24 added `Server.Protocols`. With `UnencryptedHTTP2`, "the server can accept both HTTP/1 and unencrypted HTTP/2 on the same port". Only prior knowledge works; `Upgrade: h2c` does not — [Go 1.24 notes](https://go.dev/doc/go1.24).
- `golang.org/x/net/http2/h2c` is marked "Deprecated: This package is deprecated. It is not maintained and should not be used." — [x/net v0.65.0](https://pkg.go.dev/golang.org/x/net@v0.65.0/http2/h2c).
- Connect's docs use the same `http.Protocols` setup and name Cloud Run as the reason — [Connect deployment](https://connectrpc.com/docs/go/deployment/).
- HTTP probes need "an HTTP/1 endpoint (the Cloud Run default, not HTTP/2)" — [health checks](https://docs.cloud.google.com/run/docs/configuring/healthchecks). This is a second reason to keep HTTP/1 on.
- The 32 MiB request and response limits apply to HTTP/1 container ports only — [quotas](https://docs.cloud.google.com/run/quotas).
- WebSockets on Cloud Run need end-to-end HTTP/2 **disabled** — [WebSockets](https://docs.cloud.google.com/run/docs/triggering/websockets). connect-go v2.2.0 offers browser client-streaming and bidi over WebSocket, on HTTP/1.1 only — [v2.2.0 release](https://github.com/connectrpc/connect-go/releases/tag/v2.2.0). So `--use-http2` and Connect WebSockets conflict. Unary and server-streaming RPCs are unaffected.
- Connect supports binary gRPC-Web without a proxy, but not text mode. Generators must use `mode=grpcweb` — [gRPC compatibility](https://connectrpc.com/docs/go/grpc-compatibility/).
- Request timeout defaults to 300 s, with a maximum of 3600 s. On timeout Cloud Run returns 504, but the container keeps running the request — [request timeout](https://docs.cloud.google.com/run/docs/configuring/request-timeout). The server therefore needs its own shorter deadline.
- `ReadTimeout` and `WriteTimeout` cover the whole operation, streams included. Connect has no message size limit unless `WithReadMaxBytes` is set — [Connect deployment](https://connectrpc.com/docs/go/deployment/).
- Cloud Run sends SIGTERM, then SIGKILL 10 seconds later. The container must listen on `0.0.0.0` — [container contract](https://docs.cloud.google.com/run/docs/container-contract).
- CORS needs the Connect and gRPC-Web headers, and `Authorization` must be added explicitly. gRPC-Web needs three exposed headers. Chrome caps preflight caching at 7200 s — [Connect CORS](https://connectrpc.com/docs/cors/).

**Protocol results** (local test, same server and port):

| Client | HTTP/1.1 | h2c |
|---|---|---|
| Connect, binary | works | works |
| Connect, JSON | works | not run |
| Connect, GET | works | not run |
| gRPC-Web | works | works |
| gRPC (connect-go client) | works for unary | works |
| gRPC (grpc-go v1.86 client) | not possible | works |

`internal/httpserver/httpserver.go`:
```go
// Package httpserver builds the HTTP handler and server shared by main and the tests.
package httpserver

import (
	"context"
	"log/slog"
	"net/http"
	"time"

	"connectrpc.com/connect/v2"
	"connectrpc.com/connect/v2/connecthttp"
	connectcors "connectrpc.com/cors"
	"connectrpc.com/grpchealth/v2"
	"connectrpc.com/grpcreflect/v2"
	"connectrpc.com/validate"
	"github.com/rs/cors"

	"example.com/backend/gen/app/v1/appv1connect"
	"example.com/backend/internal/auth"
	"example.com/backend/internal/obs"
	"example.com/backend/internal/rpcerr"
)

type Deps struct {
	Log            *slog.Logger
	Validator      auth.Validator
	Users          auth.Users
	Auth           auth.Config
	Projects       appv1connect.ProjectServiceHandler
	Ping           func(context.Context) error
	AllowedOrigins []string
	RPCTimeout     time.Duration
	Reflection     bool // local development only
}

func Handler(d Deps) http.Handler {
	// The first interceptor is the outermost.
	api := connect.NewServer(
		obs.Logging(d.Log),
		rpcerr.Interceptor,
		obs.Recover(d.Log),
		obs.Deadline(d.RPCTimeout),
		auth.NewInterceptor(d.Validator, d.Users, d.Auth),
		validate.NewServerInterceptor(),
	)
	appv1connect.RegisterProjectServiceHandler(api, d.Projects)

	// A second server, because health checks carry no Google token.
	infra := connect.NewServer()
	grpchealth.Register(infra, grpchealth.NewStaticChecker(appv1connect.ProjectServiceName))

	mux := http.NewServeMux()
	connecthttp.Mount(mux, api, connecthttp.WithReadMaxBytes(1<<20))
	if d.Reflection {
		grpcreflect.Register(infra, grpcreflect.WithNamer(grpcreflect.NamerFunc(func() []string {
			return []string{appv1connect.ProjectServiceName, grpchealth.HealthV1ServiceName}
		})))
	}
	connecthttp.Mount(mux, infra, connecthttp.WithReadMaxBytes(64<<10))

	mux.HandleFunc("GET /health/live", func(w http.ResponseWriter, _ *http.Request) {
		w.WriteHeader(http.StatusOK)
	})
	mux.HandleFunc("GET /health/startup", func(w http.ResponseWriter, r *http.Request) {
		ctx, cancel := context.WithTimeout(r.Context(), 2*time.Second)
		defer cancel()
		if err := d.Ping(ctx); err != nil {
			d.Log.WarnContext(ctx, "database not reachable yet", "error", err.Error())
			http.Error(w, "not ready", http.StatusServiceUnavailable)
			return
		}
		w.WriteHeader(http.StatusOK)
	})

	return cors.New(cors.Options{
		AllowedOrigins: d.AllowedOrigins,
		AllowedMethods: connectcors.AllowedMethods(),
		AllowedHeaders: append(connectcors.AllowedHeaders(), "Authorization"),
		ExposedHeaders: connectcors.ExposedHeaders(),
		MaxAge:         7200,
	}).Handler(mux)
}

func New(addr string, h http.Handler) *http.Server {
	p := new(http.Protocols)
	p.SetHTTP1(true)            // browsers through the proxy, curl, health probes
	p.SetUnencryptedHTTP2(true) // h2c: native gRPC and --use-http2
	return &http.Server{
		Addr:              addr,
		Handler:           h,
		Protocols:         p,
		ReadHeaderTimeout: 10 * time.Second,
		ReadTimeout:       30 * time.Second,
		WriteTimeout:      30 * time.Second,
		IdleTimeout:       120 * time.Second,
	}
}
```
- Interceptor order matters, because the first is outermost — [interceptors](https://connectrpc.com/docs/go/interceptors/). Logging sees the final code. Error mapping covers the auth database lookup. Auth runs before any message is decoded.
- Health uses a second `connect.Server`, because health callers have no Google token.

`cmd/server/main.go`:
```go
package main

import (
	"context"
	"errors"
	"fmt"
	"log/slog"
	"net/http"
	"os"
	"os/signal"
	"strings"
	"syscall"
	"time"

	"github.com/jackc/pgx/v5/pgxpool"
	"google.golang.org/api/idtoken"

	"example.com/backend/internal/auth"
	"example.com/backend/internal/httpserver"
	"example.com/backend/internal/obs"
	"example.com/backend/internal/service"
	"example.com/backend/internal/store"
)

func main() {
	log := obs.NewLogger(os.Stdout)
	slog.SetDefault(log)
	if err := run(log); err != nil {
		log.Error("server stopped", "error", err.Error())
		os.Exit(1)
	}
}

func list(name string) []string {
	var out []string
	for v := range strings.SplitSeq(os.Getenv(name), ",") {
		if v = strings.TrimSpace(v); v != "" {
			out = append(out, v)
		}
	}
	return out
}

func run(log *slog.Logger) error {
	ctx, stop := signal.NotifyContext(context.Background(), syscall.SIGTERM, syscall.SIGINT)
	defer stop()

	cfg := auth.Config{Audiences: list("GOOGLE_CLIENT_IDS"), AllowedSubs: list("ALLOWED_SUBS")}
	if len(cfg.Audiences) == 0 {
		return errors.New("GOOGLE_CLIENT_IDS is empty")
	}
	poolCfg, err := pgxpool.ParseConfig(os.Getenv("DATABASE_URL"))
	if err != nil {
		return errors.New("DATABASE_URL is not valid") // never log the parse error or the URL
	}
	poolCfg.MaxConns = 4
	poolCfg.ConnConfig.ConnectTimeout = 5 * time.Second
	poolCfg.ConnConfig.Tracer = obs.SlowQueries{Log: log, Threshold: 200 * time.Millisecond}
	pool, err := pgxpool.NewWithConfig(ctx, poolCfg) // connects lazily
	if err != nil {
		return fmt.Errorf("create pool: %w", err)
	}
	defer pool.Close() // runs after Shutdown below has returned

	validator, err := idtoken.NewValidator(ctx)
	if err != nil {
		return fmt.Errorf("create token validator: %w", err)
	}
	st := &store.Store{Pool: pool}
	port := os.Getenv("PORT")
	if port == "" {
		port = "8080"
	}
	srv := httpserver.New(":"+port, httpserver.Handler(httpserver.Deps{
		Log: log, Validator: validator, Users: st, Auth: cfg,
		Projects: &service.Projects{Store: st}, Ping: pool.Ping,
		AllowedOrigins: list("ALLOWED_ORIGINS"), RPCTimeout: 10 * time.Second,
		Reflection: os.Getenv("ENABLE_REFLECTION") == "true",
	}))

	errc := make(chan error, 1)
	go func() { errc <- srv.ListenAndServe() }()
	log.Info("listening", "port", port)
	select {
	case err := <-errc:
		return err
	case <-ctx.Done():
	}
	// Cloud Run sends SIGKILL 10 seconds after SIGTERM.
	sctx, cancel := context.WithTimeout(context.Background(), 8*time.Second)
	defer cancel()
	if err := srv.Shutdown(sctx); err != nil {
		return fmt.Errorf("shutdown: %w", err)
	}
	if err := <-errc; !errors.Is(err, http.ErrServerClosed) {
		return err
	}
	log.Info("stopped cleanly")
	return nil
}
```
- `Shutdown` must finish **before** the pool closes, or in-flight requests lose their connection. `defer pool.Close()` gives that order. Use 8 s, inside the 10 s limit.
- Local test: `Shutdown` waited for a 700 ms in-flight RPC on both HTTP/1 and h2c gRPC, and the client got its response. The real binary exited 0 on SIGTERM.

### Inferences
- With `--use-http2`, browsers and HTTP/1.1 clients should still work: Google's front end ends the client connection and speaks h2c to the container. The docs describe the two hops but never state this outright.
- Recommended clients: Connect or gRPC-Web from Rust/WASM, and Connect from the iPad. Connect-Swift needs the extra SwiftNIO dependency only for native gRPC — [Connect-Swift](https://connectrpc.com/docs/swift/getting-started/).
- An equally valid setup without native gRPC clients is to leave `--use-http2` off. Everything then arrives as HTTP/1.1, and the same server code works.
- `WriteTimeout` of 30 s suits unary calls. Raise it before adding long streams.

### Gaps
- Not tested on real Cloud Run. After deploying, check both paths: `curl --http1.1` against a Connect JSON RPC, and `buf curl --protocol grpc`.
- The official Connect for Rust library is pre-1.0 — [Connect intro](https://connectrpc.com/docs/introduction/). Its support for browser WASM was not confirmed. `tonic-web-wasm-client` 0.9.2 (2026-09-14) is a gRPC-Web option — [crates.io](https://crates.io/crates/tonic-web-wasm-client); it was not tested.

## Handlers, error codes, idempotency, pagination and field masks

### Takeaway
Handlers convert between protobuf and store types, and return raw store errors. One interceptor maps those errors to codes with fixed public messages. Client-generated UUIDs make create retries safe.

### Cited Findings
- In v2, only a `*connect.Error` you create sends its message. Other errors reach the client as a bare code. `WithCause` keeps the original on the server and is never serialized — [errors](https://connectrpc.com/docs/go/errors/).
- Code choice: UNAVAILABLE if the client can retry just the call; ABORTED if it should retry at a higher level; FAILED_PRECONDITION if it should not retry until the state is fixed. DEADLINE_EXCEEDED can be returned even when the write succeeded. UNAVAILABLE is "not always safe to retry" for non-idempotent operations — [gRPC status codes](https://grpc.io/docs/guides/status-codes/).
- Repeatable Read and Serializable transactions must be prepared to retry the **whole** transaction on serialization failure — [PostgreSQL isolation](https://www.postgresql.org/docs/18/transaction-iso.html).

| Situation | SQLSTATE or error | Code | Locally tested |
|---|---|---|---|
| Not found | `pgx.ErrNoRows`, `sql.ErrNoRows` | `not_found` | yes (pgx) |
| Unique violation | 23505 | `already_exists` | yes |
| Foreign key violation | 23503 | `failed_precondition` | yes, insert and delete |
| Check, not null, bad text | 23514, 23502, 22P02 | `invalid_argument` | yes |
| Too long, out of range | 22001, 22003 | `invalid_argument` | no |
| Serialization failure | 40001 | `aborted` | yes |
| Deadlock, lock not available | 40P01, 55P03 | `aborted` | no |
| Statement timeout | 57014 | `deadline_exceeded` | yes |
| Context deadline | `context.DeadlineExceeded` | `deadline_exceeded` | yes |
| Connection refused | `*pgconn.ConnectError` | `unavailable` | yes |
| Server shutting down | 57P01 | `unavailable` | yes |
| Connection cut mid-query | `io.ErrUnexpectedEOF` | `unavailable` | yes |
| Too many connections, class 08 | 53300, 08xxx | `unavailable` | no |
| Anything else | | `internal` | yes (syntax error) |

SQLSTATE names: [PostgreSQL error codes](https://www.postgresql.org/docs/18/errcodes-appendix.html).

`internal/rpcerr/rpcerr.go`:
```go
// Package rpcerr turns database errors into Connect errors without leaking internals.
package rpcerr

import (
	"context"
	"database/sql"
	"errors"
	"io"
	"net"
	"strings"

	"connectrpc.com/connect/v2"
	"github.com/jackc/pgx/v5"
	"github.com/jackc/pgx/v5/pgconn"
)

// Interceptor maps every error that is not already a *connect.Error.
func Interceptor(next connect.ServerFunc) connect.ServerFunc {
	return func(ctx context.Context, spec connect.Spec, stream connect.ServerStream) error {
		return Map(next(ctx, spec, stream))
	}
}

// Map keeps the original error as a server-side cause. Causes are never sent.
func Map(err error) error {
	if err == nil {
		return nil
	}
	var ce *connect.Error
	if errors.As(err, &ce) {
		return err
	}
	code, msg := classify(err)
	return connect.NewError(code, msg).WithCause(err)
}

func classify(err error) (connect.Code, string) {
	// SQLSTATE first: a server-side cancel can also wrap a context error.
	var pg *pgconn.PgError
	if errors.As(err, &pg) {
		switch pg.Code {
		case "23505": // unique_violation
			return connect.CodeAlreadyExists, "already exists"
		case "23503": // foreign_key_violation
			return connect.CodeFailedPrecondition, "a related record is missing or still in use"
		case "23514", "23502", "22001", "22003", "22P02": // check, not null, too long, out of range, bad text
			return connect.CodeInvalidArgument, "a value is not allowed"
		case "40001", "40P01", "55P03": // serialization, deadlock, lock not available
			return connect.CodeAborted, "conflicting update, try again"
		case "57014": // query_canceled, usually statement_timeout
			if errors.Is(err, context.Canceled) {
				return connect.CodeCanceled, "canceled"
			}
			return connect.CodeDeadlineExceeded, "took too long"
		case "53300", "57P01", "57P02", "57P03": // too many connections, shutdown, starting up
			return connect.CodeUnavailable, "temporarily unavailable"
		}
		if strings.HasPrefix(pg.Code, "08") { // connection exceptions
			return connect.CodeUnavailable, "temporarily unavailable"
		}
		return connect.CodeInternal, "internal error"
	}
	var connErr *pgconn.ConnectError
	var netErr net.Error
	switch {
	case errors.Is(err, pgx.ErrNoRows), errors.Is(err, sql.ErrNoRows):
		return connect.CodeNotFound, "not found"
	case errors.Is(err, context.DeadlineExceeded):
		return connect.CodeDeadlineExceeded, "took too long"
	case errors.Is(err, context.Canceled):
		return connect.CodeCanceled, "canceled"
	case errors.As(err, &connErr), errors.As(err, &netErr), pgconn.SafeToRetry(err),
		errors.Is(err, io.EOF), errors.Is(err, io.ErrUnexpectedEOF): // dropped mid-query: a write may have committed
		return connect.CodeUnavailable, "temporarily unavailable"
	}
	return connect.CodeInternal, "internal error"
}
```
- It uses `errors.As`, so it also works through an ORM that wraps the driver error. An ORM's own not-found type must be added: with ent, check `ent.IsNotFound(err)` (not tested here).
- Local test: a violated constraint named `secret_rule` with value `topsecret` returned only `{"code":"invalid_argument","message":"a value is not allowed"}`.

**API conventions**
- Request IDs: a duplicate request should return the earlier successful response — [AIP-155](https://google.aip.dev/155).
- Pagination: `page_size` is optional, too-large values are reduced, negative values are an error, tokens are opaque and URL-safe, and an empty `next_page_token` means the end — [AIP-158](https://google.aip.dev/158).
- Partial update: use a `google.protobuf.FieldMask` named `update_mask` — [AIP-134](https://google.aip.dev/134). **Deviation:** the AIP treats an omitted mask as "all populated fields". The code below rejects it, so a client bug cannot overwrite data silently.

`internal/store/store.go` (plain pgx for testing; swap in the ORM behind the same interface):
```go
// Package store is the only package that knows the database schema.
package store

import (
	"context"
	"errors"
	"time"

	"github.com/jackc/pgx/v5"
	"github.com/jackc/pgx/v5/pgxpool"

	"example.com/backend/internal/auth"
)

type Project struct {
	ID, Name, Status string
	Recipient        *string
	CreatedAt        time.Time
}

type Cursor struct {
	CreatedAt time.Time `json:"t"`
	ID        string    `json:"i"`
}

type Store struct{ Pool *pgxpool.Pool }

const cols = `id::text, name, status, recipient, created_at`

func scan(row pgx.Row) (Project, error) {
	var p Project
	err := row.Scan(&p.ID, &p.Name, &p.Status, &p.Recipient, &p.CreatedAt)
	return p, err
}

func (s *Store) UserIDBySub(ctx context.Context, sub string) (id string, err error) {
	err = s.Pool.QueryRow(ctx, `SELECT id::text FROM users WHERE google_sub = $1`, sub).Scan(&id)
	if errors.Is(err, pgx.ErrNoRows) {
		return "", auth.ErrNoUser
	}
	return id, err
}

// CreateProject is idempotent on the client-generated id.
func (s *Store) CreateProject(ctx context.Context, userID string, p Project) (Project, error) {
	got, err := scan(s.Pool.QueryRow(ctx,
		`INSERT INTO projects (id, user_id, name, status) VALUES ($1, $2, $3, $4)
		 ON CONFLICT (id) DO NOTHING RETURNING `+cols, p.ID, userID, p.Name, p.Status))
	if errors.Is(err, pgx.ErrNoRows) { // the id exists: a retry, or another user's row
		return s.GetProject(ctx, userID, p.ID)
	}
	return got, err
}

func (s *Store) GetProject(ctx context.Context, userID, id string) (Project, error) {
	return scan(s.Pool.QueryRow(ctx,
		`SELECT `+cols+` FROM projects WHERE id = $1 AND user_id = $2`, id, userID))
}

func (s *Store) ListProjects(ctx context.Context, userID string, after *Cursor, limit int) ([]Project, error) {
	q := `SELECT ` + cols + ` FROM projects WHERE user_id = $1`
	args := []any{userID, limit}
	if after != nil {
		q += ` AND (created_at, id) < ($3, $4::uuid)`
		args = append(args, after.CreatedAt, after.ID)
	}
	rows, err := s.Pool.Query(ctx, q+` ORDER BY created_at DESC, id DESC LIMIT $2`, args...)
	if err != nil {
		return nil, err
	}
	return pgx.CollectRows(rows, func(r pgx.CollectableRow) (Project, error) { return scan(r) })
}

// ProjectPatch has one set flag per column, so "set to NULL" and "leave alone" differ.
type ProjectPatch struct {
	SetName, SetStatus, SetRecipient bool
	Name, Status                     string
	Recipient                        *string
}

func (s *Store) UpdateProject(ctx context.Context, userID, id string, p ProjectPatch) (Project, error) {
	return scan(s.Pool.QueryRow(ctx, `UPDATE projects SET
		name      = CASE WHEN $3 THEN $4 ELSE name END,
		status    = CASE WHEN $5 THEN $6 ELSE status END,
		recipient = CASE WHEN $7 THEN $8 ELSE recipient END
		WHERE id = $1 AND user_id = $2 RETURNING `+cols,
		id, userID, p.SetName, p.Name, p.SetStatus, p.Status, p.SetRecipient, p.Recipient))
}
```
`internal/service/project.go`:
```go
// Package service implements the RPCs. It converts between protobuf and store types.
package service

import (
	"context"
	"encoding/base64"
	"encoding/json"

	"connectrpc.com/connect/v2"
	"google.golang.org/protobuf/types/known/timestamppb"

	appv1 "example.com/backend/gen/app/v1"
	"example.com/backend/gen/app/v1/appv1connect"
	"example.com/backend/internal/auth"
	"example.com/backend/internal/store"
)

const (
	defaultPageSize = 50
	maxPageSize     = 200
)

// ProjectStore is what this service needs; *store.Store satisfies it.
type ProjectStore interface {
	CreateProject(ctx context.Context, userID string, p store.Project) (store.Project, error)
	GetProject(ctx context.Context, userID, id string) (store.Project, error)
	ListProjects(ctx context.Context, userID string, after *store.Cursor, limit int) ([]store.Project, error)
	UpdateProject(ctx context.Context, userID, id string, p store.ProjectPatch) (store.Project, error)
}

type Projects struct{ Store ProjectStore }

var _ appv1connect.ProjectServiceHandler = (*Projects)(nil)

func (s *Projects) CreateProject(ctx context.Context, req *appv1.CreateProjectRequest) (*appv1.CreateProjectResponse, error) {
	me, err := auth.FromContext(ctx)
	if err != nil {
		return nil, err
	}
	p, err := s.Store.CreateProject(ctx, me.UserID, store.Project{
		ID: req.GetId(), Name: req.GetName(), Status: statusToDB[req.GetStatus()],
	})
	if err != nil {
		return nil, err
	}
	return &appv1.CreateProjectResponse{Project: toProto(p)}, nil
}

func (s *Projects) GetProject(ctx context.Context, req *appv1.GetProjectRequest) (*appv1.GetProjectResponse, error) {
	me, err := auth.FromContext(ctx)
	if err != nil {
		return nil, err
	}
	p, err := s.Store.GetProject(ctx, me.UserID, req.GetId())
	if err != nil {
		return nil, err
	}
	return &appv1.GetProjectResponse{Project: toProto(p)}, nil
}

func (s *Projects) ListProjects(ctx context.Context, req *appv1.ListProjectsRequest) (*appv1.ListProjectsResponse, error) {
	me, err := auth.FromContext(ctx)
	if err != nil {
		return nil, err
	}
	size := int(req.GetPageSize())
	if size == 0 {
		size = defaultPageSize
	}
	size = min(size, maxPageSize)
	var after *store.Cursor
	if tok := req.GetPageToken(); tok != "" {
		after = new(store.Cursor)
		raw, err := base64.RawURLEncoding.DecodeString(tok)
		if err != nil || json.Unmarshal(raw, after) != nil {
			return nil, connect.NewError(connect.CodeInvalidArgument, "invalid page_token")
		}
	}
	// One extra row tells us whether another page exists.
	rows, err := s.Store.ListProjects(ctx, me.UserID, after, size+1)
	if err != nil {
		return nil, err
	}
	res := &appv1.ListProjectsResponse{}
	if len(rows) > size {
		rows = rows[:size]
		last := rows[size-1]
		raw, err := json.Marshal(store.Cursor{CreatedAt: last.CreatedAt, ID: last.ID})
		if err != nil {
			return nil, err
		}
		res.NextPageToken = base64.RawURLEncoding.EncodeToString(raw)
	}
	for _, p := range rows {
		res.Projects = append(res.Projects, toProto(p))
	}
	return res, nil
}

func (s *Projects) UpdateProject(ctx context.Context, req *appv1.UpdateProjectRequest) (*appv1.UpdateProjectResponse, error) {
	me, err := auth.FromContext(ctx)
	if err != nil {
		return nil, err
	}
	in, patch := req.GetProject(), store.ProjectPatch{}
	if len(req.GetUpdateMask().GetPaths()) == 0 {
		return nil, connect.NewError(connect.CodeInvalidArgument, "update_mask is empty")
	}
	for _, path := range req.GetUpdateMask().GetPaths() {
		switch path {
		case "name":
			if n := len(in.GetName()); n == 0 || n > 200 {
				return nil, connect.NewError(connect.CodeInvalidArgument, "name must have 1 to 200 bytes")
			}
			patch.SetName, patch.Name = true, in.GetName()
		case "status":
			st, ok := statusToDB[in.GetStatus()]
			if !ok {
				return nil, connect.NewError(connect.CodeInvalidArgument, "status is not valid")
			}
			patch.SetStatus, patch.Status = true, st
		case "recipient": // in the mask but unset clears the column
			patch.SetRecipient, patch.Recipient = true, in.Recipient
		default: // id, created_at and unknown paths
			return nil, connect.Errorf(connect.CodeInvalidArgument, "field %q cannot be updated", path)
		}
	}
	p, err := s.Store.UpdateProject(ctx, me.UserID, in.GetId(), patch)
	if err != nil {
		return nil, err
	}
	return &appv1.UpdateProjectResponse{Project: toProto(p)}, nil
}

var statusToDB = map[appv1.ProjectStatus]string{
	appv1.ProjectStatus_PROJECT_STATUS_PLANNING: "planning",
	appv1.ProjectStatus_PROJECT_STATUS_DONE:     "done",
}

var statusFromDB = func() map[string]appv1.ProjectStatus {
	m := make(map[string]appv1.ProjectStatus, len(statusToDB))
	for k, v := range statusToDB {
		m[v] = k
	}
	return m
}()

func toProto(p store.Project) *appv1.Project {
	return &appv1.Project{
		Id: p.ID, Name: p.Name, Status: statusFromDB[p.Status],
		Recipient: p.Recipient, CreatedAt: timestamppb.New(p.CreatedAt),
	}
}
```
Local tests covered: repeated create returns an identical response; another user gets `not_found` for reads and for reuse of the same ID; `recipient` can be set, then cleared; `created_at` and an empty mask are rejected; 5 rows with identical timestamps page as 2+2+1 without loss.

### Inferences
- Return `not_found`, not `permission_denied`, for another user's row, so IDs cannot be probed.
- Keyset pagination with `id` as tie-breaker needs an index on `(user_id, created_at DESC, id DESC)`.
- Setting fields to given values is naturally idempotent. Changes such as "add 1" are not: use absolute values, or store a request ID.
- A create retry that carries different data silently returns the first row. Compare fields and return `already_exists` if that matters.
- Two devices editing one row means the last write wins. Add a version or `updated_at` check, returning `aborted`, if that is a problem.
- Single-statement writes at the default Read Committed level should not need a retry loop.

### Gaps
- No retry loop for 40001 was written or tested.

## Authentication and user scoping

### Takeaway
Verify the Google ID token in the first data-touching interceptor, allow-list the stable `sub`, and pass a local user ID to every query. The service must be public at the Cloud Run level, so this interceptor is the real security boundary.

### Cited Findings
- Required checks: signature, `aud` equal to one of your client IDs, `iss` equal to `accounts.google.com` or `https://accounts.google.com`, and `exp` — [Google: verify ID token](https://developers.google.com/identity/gsi/web/guides/verify-google-id-token).
- "Only use Google ID token `sub` field as identifier"; it is unique and never reused, while an email address can change — [same page](https://developers.google.com/identity/gsi/web/guides/verify-google-id-token).
- **`idtoken.Validate` does not check the issuer.** It checks the signature, the expiry and one audience. An empty audience string skips the audience check — [source](https://github.com/googleapis/google-api-go-client/blob/v0.319.0/idtoken/validate.go). Local test: it accepted a correctly signed token with issuer `https://evil.example`.
- It takes only one audience, so several client IDs need an empty audience plus your own check. Google's Python sample does the same for multiple clients — [Google: verify ID token](https://developers.google.com/identity/gsi/web/guides/verify-google-id-token).
- Create one `Validator` at startup: it caches Google's keys for their `Cache-Control` lifetime — [source](https://github.com/googleapis/google-api-go-client/blob/v0.319.0/idtoken/cache.go).
- `email_verified` is shown as boolean `true` in [the web reference](https://developers.google.com/identity/gsi/web/reference/js-reference) but as the string `"true"` in [the OpenID page](https://developers.google.com/identity/openid-connect/openid-connect). The code accepts both.
- Google is authoritative for an email only if it ends in `@gmail.com`, or `email_verified` is true and `hd` is set — [Google: verify ID token](https://developers.google.com/identity/gsi/web/guides/verify-google-id-token).
- The sample web token is valid for 3600 s (`exp` minus `iat`) — [web reference](https://developers.google.com/identity/gsi/web/reference/js-reference). On iOS, call `refreshTokensIfNeeded` before sending the token — [iOS backend auth](https://developers.google.com/identity/sign-in/ios/backend-auth).
- Alternative: `github.com/coreos/go-oidc/v3` v3.22.0 checks the issuer and handles both Google spellings. It also takes one client ID, or `SkipClientIDCheck` — [source](https://github.com/coreos/go-oidc/blob/v3.22.0/oidc/verify.go).

**Public access**
- Google's pattern for end users is to verify ID tokens in code and "Deploy your Cloud Run service publicly" — [end users](https://docs.cloud.google.com/run/docs/authenticating/end-users).
- The recommended way is `--no-invoker-iam-check`, rather than granting `allUsers` the invoker role — [public access](https://docs.cloud.google.com/run/docs/authenticating/public).
- For CORS requests to a private service, Google points to Identity-Aware Proxy instead of IAM, since browser preflights are unauthenticated — [end users](https://docs.cloud.google.com/run/docs/authenticating/end-users).

`internal/auth/auth.go`:
```go
// Package auth verifies Google ID tokens and puts the local user in the context.
package auth

import (
	"context"
	"errors"
	"slices"
	"strings"

	"connectrpc.com/connect/v2"
	"google.golang.org/api/idtoken"
)

// Validator is satisfied by *idtoken.Validator.
type Validator interface {
	Validate(ctx context.Context, token, audience string) (*idtoken.Payload, error)
}

// ErrNoUser means the Google account has no row in the users table.
var ErrNoUser = errors.New("no local user")

// Users maps a Google subject to a local user ID, or returns ErrNoUser.
type Users interface {
	UserIDBySub(ctx context.Context, sub string) (string, error)
}

type Config struct {
	Audiences   []string // every OAuth client ID: web and iPad
	AllowedSubs []string // stable Google account IDs
}

type Identity struct{ UserID, Sub string }

type ctxKey struct{}

func FromContext(ctx context.Context) (Identity, error) {
	id, ok := ctx.Value(ctxKey{}).(Identity)
	if !ok {
		return Identity{}, connect.NewError(connect.CodeUnauthenticated, "not signed in")
	}
	return id, nil
}

func NewInterceptor(v Validator, users Users, cfg Config) connect.ServerInterceptor {
	return func(next connect.ServerFunc) connect.ServerFunc {
		return func(ctx context.Context, spec connect.Spec, stream connect.ServerStream) error {
			info, ok := connect.CallInfoForServerContext(ctx)
			if !ok {
				return connect.NewError(connect.CodeInternal, "internal error")
			}
			sub, err := verify(ctx, v, cfg, info.RequestHeader().Get("Authorization"))
			if err != nil {
				return err
			}
			userID, err := users.UserIDBySub(ctx, sub)
			if errors.Is(err, ErrNoUser) {
				return connect.NewError(connect.CodePermissionDenied, "this account has no access").WithCause(err)
			}
			if err != nil {
				return err // mapped by the rpcerr interceptor outside this one
			}
			return next(context.WithValue(ctx, ctxKey{}, Identity{UserID: userID, Sub: sub}), spec, stream)
		}
	}
}

func verify(ctx context.Context, v Validator, cfg Config, header string) (string, error) {
	deny := func(cause error) error {
		return connect.NewError(connect.CodeUnauthenticated, "invalid credentials").WithCause(cause)
	}
	scheme, token, ok := strings.Cut(header, " ")
	if !ok || !strings.EqualFold(scheme, "Bearer") || token == "" {
		return "", connect.NewError(connect.CodeUnauthenticated, "missing credentials")
	}
	// An empty audience turns the library's check off, so the check below is mandatory.
	p, err := v.Validate(ctx, token, "")
	if err != nil {
		return "", deny(err)
	}
	if !slices.Contains(cfg.Audiences, p.Audience) {
		return "", deny(errors.New("audience not allowed"))
	}
	// idtoken does not check the issuer.
	if p.Issuer != "accounts.google.com" && p.Issuer != "https://accounts.google.com" {
		return "", deny(errors.New("issuer not allowed"))
	}
	// Google's docs show this claim both as true and as "true".
	if v := p.Claims["email_verified"]; v != true && v != "true" {
		return "", deny(errors.New("email not verified"))
	}
	if p.Subject == "" || !slices.Contains(cfg.AllowedSubs, p.Subject) {
		return "", connect.NewError(connect.CodePermissionDenied, "this account has no access").
			WithCause(errors.New("sub not on the allow-list: " + p.Subject))
	}
	return p.Subject, nil
}
```
Local tests rejected: no token, garbage, wrong signing key, wrong audience, wrong issuer, expired, unverified email (all `unauthenticated`); unknown `sub`, and an allowed `sub` with no user row (`permission_denied`). Signatures were checked by the real library against a fake key endpoint.

**Finding your own `sub`:** deploy with an empty `ALLOWED_SUBS`, sign in once, and read it from the log line `sub not on the allow-list: ...`. Then set the variable and insert the user row with a unique `google_sub` column.

### Inferences
- Consequences of public access: anyone can reach the URL and start an instance, so strangers can use up free quota. `--max=1` caps the cost. Auth runs before decoding and before any database query, so rejected calls are cheap.
- CORS is not access control. It restricts only browsers.
- Every store method takes `userID` as a required parameter, so forgetting to scope a query shows up as a compile error at the call site. The SQL must still use it.
- The one-hour token means the web app needs silent re-sign-in or a server-issued session. Start with ID tokens only and add sessions if re-prompting annoys.

### Gaps
- No real Google-issued token was tested.

## Health checks and startup

### Takeaway
Use a startup probe that pings the database. Keep liveness free of the database, or skip it. Create the pool lazily, and never exit because the database is down.

### Cited Findings
- Direct VPC egress can delay connections by "a minute or more on instance startup". Google recommends an HTTP startup probe that tests a connection to an egress destination, with retries or a generous threshold — [Direct VPC](https://docs.cloud.google.com/run/docs/configuring/vpc-direct-vpc).
- Startup probes: `failureThreshold × periodSeconds` may not exceed 600 s; after that the container is shut down. Liveness failure kills the container with SIGKILL. Readiness failure only stops new traffic — [health checks](https://docs.cloud.google.com/run/docs/configuring/healthchecks).
- Liveness is for "unrecoverable instance failures", such as a deadlock — [same page](https://docs.cloud.google.com/run/docs/configuring/healthchecks).
- "All probes are billed for CPU and memory usage consumption" — [same page](https://docs.cloud.google.com/run/docs/configuring/healthchecks).
- HTTP probe endpoints are reachable from the internet — [same page](https://docs.cloud.google.com/run/docs/configuring/healthchecks). Return no detail in the body.
- Do not use `/healthz`. Some paths ending in `z` are reserved, and Google recommends avoiding all of them — [known issues](https://docs.cloud.google.com/run/docs/known-issues).
- Requests wait for up to 3.5 times the average startup time or 10 s, whichever is greater — [container contract](https://docs.cloud.google.com/run/docs/container-contract).
- `grpchealth.NewStaticChecker` plus `grpchealth.Register(server, checker)` serves the gRPC health API — [grpchealth v2](https://pkg.go.dev/connectrpc.com/grpchealth/v2). `grpcreflect.Register` serves both reflection versions — [gRPC compatibility](https://connectrpc.com/docs/go/grpc-compatibility/).

### Inferences
- A liveness probe that touches the database would restart a healthy server during every database outage, and fix nothing.
- With one instance, a readiness probe on the database adds little: clients lose the clear `unavailable` error and get a platform error, probably without CORS headers.
- Trade-off of the startup probe: if the database is down during a cold start, the instance never becomes ready. A new deploy also fails then, which is a useful safety net. The default TCP probe avoids this, but the first requests may fail while the network comes up.
- Keep reflection off in production. It reveals the schema to anyone.
- Local test: started with the database stopped, the binary answered live 200 and startup 503; once the database started, startup returned 200 without a restart.

### Gaps
- Actual Direct VPC startup delay for this workload is unknown.

## Deployment, cost and signed Cloud Storage URLs

### Takeaway
Run one instance with 1 vCPU and request-based billing, on Direct VPC egress with a dedicated service account. Sign URLs through the IAM `signBlob` API; no key file is needed.

### Cited Findings

**Free tier and sizing**
- Request-based billing, free per month: 2 million requests, 180,000 vCPU-seconds, 360,000 GiB-seconds — [Cloud Run pricing](https://cloud.google.com/run/pricing). At 1 vCPU and 512 MiB that is 50 hours of vCPU time and 200 hours of memory (calculated).
- Idle instances are not charged unless they are configured minimum instances — [pricing](https://cloud.google.com/run/pricing). Keep `--min=0`.
- Below 1 vCPU, concurrency must be 1 and gen1 is required — [CPU limits](https://docs.cloud.google.com/run/docs/configuring/services/cpu). **With `--max=1`, that would let one slow request block all others. Use `--cpu=1`.**
- With request-based billing, CPU is allocated only during requests — [billing settings](https://docs.cloud.google.com/run/docs/configuring/billing-settings). Do not rely on background goroutines.
- The default maximum is 100 instances per revision. Limiting it also limits database connections, but it can be briefly exceeded — [max instances](https://docs.cloud.google.com/run/docs/configuring/max-instances).
- Free elsewhere: Secret Manager 6 active versions and 10,000 accesses — [pricing](https://cloud.google.com/secret-manager/pricing); Artifact Registry 0.5 GiB — [pricing](https://cloud.google.com/artifact-registry/pricing); Cloud Build 2,500 minutes — [pricing](https://cloud.google.com/build/pricing); Cloud Storage 5 GB-months in us-east1, us-west1 or us-central1 — [free tier](https://docs.cloud.google.com/free/docs/free-cloud-features).

**Network and identity**
- The subnet must be /26 or larger, and IPs are reserved in blocks of 16. `private-ranges-only` sends only internal addresses through the VPC — [Direct VPC](https://docs.cloud.google.com/run/docs/configuring/vpc-direct-vpc).
- Network tags and service identity do **not** work in ingress firewall rules for Direct VPC egress. The rule on the database VM must allow the **whole subnet range** — [Direct VPC](https://docs.cloud.google.com/run/docs/configuring/vpc-direct-vpc). A small dedicated subnet keeps that rule narrow.
- Networking maintenance can break connections, so clients must handle resets — [Direct VPC](https://docs.cloud.google.com/run/docs/configuring/vpc-direct-vpc).
- Without a dedicated account, Cloud Run uses the Compute Engine default account, which may hold the Editor role — [service identity](https://docs.cloud.google.com/run/docs/securing/service-identity).
- Secrets in environment variables are resolved at instance start, so pin a version, not `latest`. The service account needs `roles/secretmanager.secretAccessor` — [secrets](https://docs.cloud.google.com/run/docs/configuring/services/secrets).
- List flags containing commas need a custom delimiter such as `^;^` — [gcloud escaping](https://docs.cloud.google.com/sdk/gcloud/reference/topic/escaping).

**Dockerfile** (not built; the Docker daemon was off. The same `go build` line produced a 27 MB static linux/amd64 binary locally):
```dockerfile
FROM golang:1.27.5-trixie AS build
WORKDIR /src
COPY go.mod go.sum ./
RUN go mod download
COPY . .
RUN CGO_ENABLED=0 GOOS=linux GOARCH=amd64 go build -trimpath -ldflags="-s -w" -o /server ./cmd/server

FROM gcr.io/distroless/static-debian13:nonroot
COPY --from=build /server /server
ENTRYPOINT ["/server"]
```
- Cloud Run needs a linux/amd64 image — [container contract](https://docs.cloud.google.com/run/docs/container-contract). Pass `--platform=linux/amd64` when building on an ARM computer.
- `static-debian13:nonroot` exists — [distroless](https://github.com/GoogleContainerTools/distroless). The image tag [golang:1.27.5-trixie](https://hub.docker.com/v2/repositories/library/golang/tags/1.27.5-trixie) exists.
- The exec form of `ENTRYPOINT` makes the server process 1, so it receives SIGTERM directly.
- Add `.dockerignore` with `.git`, `.env*` and local database files, because `COPY . .` copies everything.

**Deploy commands** (never executed against Google Cloud):
```sh
PROJECT=my-project; REGION=us-east1; SA=backend-run@$PROJECT.iam.gserviceaccount.com

gcloud services enable run.googleapis.com secretmanager.googleapis.com \
  artifactregistry.googleapis.com iamcredentials.googleapis.com

gcloud iam service-accounts create backend-run
gcloud secrets add-iam-policy-binding database-url \
  --member="serviceAccount:$SA" --role=roles/secretmanager.secretAccessor
gcloud storage buckets add-iam-policy-binding gs://MY_BUCKET \
  --member="serviceAccount:$SA" --role=roles/storage.objectUser
# Lets the account sign as itself, and as nobody else.
gcloud iam service-accounts add-iam-policy-binding "$SA" \
  --member="serviceAccount:$SA" --role=roles/iam.serviceAccountTokenCreator

gcloud run deploy backend \
  --project="$PROJECT" --region="$REGION" --image="$IMAGE" \
  --service-account="$SA" \
  --use-http2 --no-invoker-iam-check \
  --network=default --subnet=run-subnet --vpc-egress=private-ranges-only \
  --cpu=1 --memory=512Mi --concurrency=40 --min=0 --max=1 \
  --timeout=60 --cpu-throttling --cpu-boost \
  --startup-probe=httpGet.path=/health/startup,httpGet.port=8080,periodSeconds=3,timeoutSeconds=3,failureThreshold=60 \
  --set-secrets=DATABASE_URL=database-url:1 \
  --set-env-vars="^;^GOOGLE_CLIENT_IDS=WEB_ID,IPAD_ID;ALLOWED_SUBS=SUB;ALLOWED_ORIGINS=https://app.example.com"
```
Flag reference: [gcloud run deploy](https://docs.cloud.google.com/sdk/gcloud/reference/run/deploy). The argument parser of gcloud 596.0.2 accepted these `gcloud run deploy` flags with placeholder values and stopped only at the missing login; a misspelled flag was rejected earlier. The other commands were not parsed or run.

**Signed URLs**
- The account needs `iam.serviceAccounts.signBlob` (in Service Account Token Creator), permission for the object action itself, and the Service Account Credentials API enabled — [signing with helpers](https://docs.cloud.google.com/storage/docs/access-control/signing-urls-with-helpers).
- That page grants Token Creator on the **project**. The commands above grant it on the account itself, which is narrower.
- In Go, call `client.Bucket(b).SignedURL(...)`, not the package function. The method finds the account email from the metadata server and calls `signBlob` — [source](https://github.com/googleapis/google-cloud-go/blob/storage/v1.72.0/storage/bucket.go). Confirmed with fake servers in a local test.
- Every signature is therefore one network call, and the library uses `context.Background()` for it, so the RPC deadline does not apply — [same source](https://github.com/googleapis/google-cloud-go/blob/storage/v1.72.0/storage/bucket.go).
- Anyone holding the URL can use it until it expires; the maximum is 7 days — [signed URLs](https://docs.cloud.google.com/storage/docs/access-control/signed-urls).
- `x-goog-content-length-range` makes Cloud Storage reject PUTs outside a size range — [XML API headers](https://docs.cloud.google.com/storage/docs/xml-api/reference-headers).
- Browser uploads need CORS on the **bucket**. Preflights are checked against the configured methods and headers — [Storage CORS](https://docs.cloud.google.com/storage/docs/cross-origin). Apply with `gcloud storage buckets update gs://BUCKET --cors-file=FILE` — [using CORS](https://docs.cloud.google.com/storage/docs/using-cors).

`internal/gcs/gcs.go`:
```go
// Package gcs creates short-lived upload and download URLs.
package gcs

import (
	"fmt"
	"time"

	"cloud.google.com/go/storage"
)

type Signer struct {
	Bucket *storage.BucketHandle
	TTL    time.Duration
}

// UploadURL returns a PUT URL plus the exact headers the client must send.
func (s Signer) UploadURL(object, contentType string, maxBytes int64) (string, map[string]string, error) {
	h := map[string]string{
		"Content-Type":                contentType,
		"x-goog-content-length-range": fmt.Sprintf("0,%d", maxBytes),
		"x-goog-if-generation-match":  "0", // never overwrite an existing object
	}
	url, err := s.Bucket.SignedURL(object, &storage.SignedURLOptions{
		Scheme:      storage.SigningSchemeV4,
		Method:      "PUT",
		Expires:     time.Now().Add(s.TTL),
		ContentType: contentType,
		Headers: []string{
			"x-goog-content-length-range:" + h["x-goog-content-length-range"],
			"x-goog-if-generation-match:0",
		},
	})
	return url, h, err
}

func (s Signer) DownloadURL(object string) (string, error) {
	return s.Bucket.SignedURL(object, &storage.SignedURLOptions{
		Scheme: storage.SigningSchemeV4, Method: "GET", Expires: time.Now().Add(s.TTL),
	})
}
```
Bucket CORS file (not tested):
```json
[{"origin": ["https://app.example.com"], "method": ["GET", "PUT"],
  "responseHeader": ["Content-Type", "x-goog-content-length-range", "x-goog-if-generation-match"],
  "maxAgeSeconds": 3600}]
```
The client must send exactly the headers that `UploadURL` returns, because they are part of the signature.

**Keeping rows and objects consistent**
- Object writes, deletes and listings are strongly consistent — [consistency](https://docs.cloud.google.com/storage/docs/consistency). There is no shared transaction with PostgreSQL.

### Inferences
- Upload order: (1) insert the row as `pending`, with a server-chosen object name such as `users/<user_id>/<document_id>/<random>`; (2) return the signed PUT URL; (3) the client uploads; (4) the client calls a confirm RPC; (5) the server checks the object's existence and size, then marks the row `ready`. Hide `pending` rows from lists.
- To replace a file, upload under a new name, switch the row, then delete the old object. Never overwrite.
- To delete, remove the row first and the object second. A crash in between leaves an invisible orphan, not a broken link.
- A periodic cleanup removes `pending` rows older than a day, and objects without a row. Run it from a manual command or RPC, since background work has no CPU between requests.
- Never let clients choose object names, or they could reach another user's files.
- A retried upload that had already succeeded gets a precondition failure (412). The client should treat that as "already uploaded" and call confirm.

### Gaps
- Not run on real Google Cloud: signing with real IAM, Direct VPC egress, startup probes and the billing outcome.
- Traffic charges between Cloud Run and a VM in another zone were not checked.
- Artifact Registry's 0.5 GiB fills as images accumulate. Cleanup policies can keep only recent versions — [cleanup policies](https://docs.cloud.google.com/artifact-registry/docs/repositories/cleanup-policy); no policy file was tested.

## Observability and testing

### Takeaway
Write JSON logs to stdout with `severity` and `message` keys. Log SQL text but never arguments, headers or message bodies. Test through a real client, in-process or over HTTP.

### Cited Findings
- A single line of JSON on stdout becomes `jsonPayload` in Cloud Logging — [Cloud Run logging](https://docs.cloud.google.com/run/docs/logging). `severity` and `message` are special fields — [structured logging](https://docs.cloud.google.com/logging/docs/structured-logging). `slog` uses `level` and `msg` by default, so they must be renamed.
- Connect recommends calling the service through a client and transport, not calling methods directly, because direct calls skip interceptors and `CallInfo`. `connectinprocess` needs no network; use `httptest` for wire behavior — [testing](https://connectrpc.com/docs/go/testing/).
- `connectrpc.com/otelconnect` v0.12.1 adds OpenTelemetry metrics and traces — [observability](https://connectrpc.com/docs/go/observability/).

`internal/obs/obs.go`:
```go
// Package obs has logging, panic recovery, deadlines and slow-query tracing.
package obs

import (
	"context"
	"errors"
	"fmt"
	"io"
	"log/slog"
	"runtime/debug"
	"time"

	"connectrpc.com/connect/v2"
	"github.com/jackc/pgx/v5"
	"github.com/jackc/pgx/v5/pgconn"
)

// NewLogger writes one JSON object per line with the field names Cloud Logging reads.
func NewLogger(w io.Writer) *slog.Logger {
	return slog.New(slog.NewJSONHandler(w, &slog.HandlerOptions{
		ReplaceAttr: func(groups []string, a slog.Attr) slog.Attr {
			if len(groups) > 0 {
				return a
			}
			switch a.Key {
			case slog.MessageKey:
				a.Key = "message"
			case slog.LevelKey:
				a.Key = "severity"
				if a.Value.Any() == slog.LevelWarn {
					a.Value = slog.StringValue("WARNING")
				}
			}
			return a
		},
	}))
}

// Logging records the procedure, code and duration. It never records headers or messages.
func Logging(log *slog.Logger) connect.ServerInterceptor {
	return func(next connect.ServerFunc) connect.ServerFunc {
		return func(ctx context.Context, spec connect.Spec, stream connect.ServerStream) error {
			start := time.Now()
			err := next(ctx, spec, stream)
			attrs := []slog.Attr{
				slog.String("procedure", spec.Procedure),
				slog.Int64("duration_ms", time.Since(start).Milliseconds()),
				slog.String("code", "ok"),
			}
			level := slog.LevelInfo
			if err != nil {
				code := connect.CodeOf(err)
				attrs[2] = slog.String("code", code.String())
				if cause := errors.Unwrap(err); cause != nil {
					attrs = append(attrs, slog.String("cause", describe(cause)))
				}
				switch code {
				case connect.CodeInternal, connect.CodeUnknown, connect.CodeUnavailable, connect.CodeDeadlineExceeded:
					level = slog.LevelError
				}
			}
			log.LogAttrs(ctx, level, "rpc", attrs...)
			return err
		}
	}
}

// describe omits PgError.Detail, which quotes row values.
func describe(err error) string {
	var pg *pgconn.PgError
	if errors.As(err, &pg) {
		return fmt.Sprintf("postgres %s constraint=%q table=%q", pg.Code, pg.ConstraintName, pg.TableName)
	}
	return err.Error()
}

// Recover turns a panic into CodeInternal and logs the stack.
func Recover(log *slog.Logger) connect.ServerInterceptor {
	return func(next connect.ServerFunc) connect.ServerFunc {
		return func(ctx context.Context, spec connect.Spec, stream connect.ServerStream) (err error) {
			defer func() {
				if r := recover(); r != nil {
					log.ErrorContext(ctx, "panic", "procedure", spec.Procedure, "panic", fmt.Sprint(r), "stack", string(debug.Stack()))
					err = connect.NewError(connect.CodeInternal, "internal error")
				}
			}()
			return next(ctx, spec, stream)
		}
	}
}

// Deadline caps every RPC. A shorter client deadline still wins.
func Deadline(d time.Duration) connect.ServerInterceptor {
	return func(next connect.ServerFunc) connect.ServerFunc {
		return func(ctx context.Context, spec connect.Spec, stream connect.ServerStream) error {
			ctx, cancel := context.WithTimeout(ctx, d)
			defer cancel()
			return next(ctx, spec, stream)
		}
	}
}

// SlowQueries is a pgx.QueryTracer that logs SQL text, never arguments.
type SlowQueries struct {
	Log       *slog.Logger
	Threshold time.Duration
}

type traceKey struct{}
type traceVal struct {
	sql   string
	start time.Time
}

func (t SlowQueries) TraceQueryStart(ctx context.Context, _ *pgx.Conn, d pgx.TraceQueryStartData) context.Context {
	return context.WithValue(ctx, traceKey{}, traceVal{d.SQL, time.Now()})
}

func (t SlowQueries) TraceQueryEnd(ctx context.Context, _ *pgx.Conn, d pgx.TraceQueryEndData) {
	v, ok := ctx.Value(traceKey{}).(traceVal)
	if !ok {
		return
	}
	if took := time.Since(v.start); took >= t.Threshold {
		t.Log.WarnContext(ctx, "slow query", "sql", v.sql, "duration_ms", took.Milliseconds(), "failed", d.Err != nil)
	}
}
```
Sample output (local test):
```json
{"time":"...","severity":"INFO","message":"rpc","procedure":"/app.v1.ProjectService/CreateProject","duration_ms":2,"code":"invalid_argument","cause":"postgres 23514 constraint=\"secret_rule\" table=\"projects\""}
{"time":"...","severity":"WARNING","message":"slow query","sql":"SELECT pg_sleep(0.3), $1::text","duration_ms":302,"failed":false}
```
Minimal in-process test (excerpt from the passing suite; `validator`, `token`, `bearer`, `id`, `fakeUsers` and `fakeStore` are test helpers):
```go
func TestInProcess(t *testing.T) {
	srv := connect.NewServer(auth.NewInterceptor(validator(t), fakeUsers{}, auth.Config{Audiences: []string{"web-client"}, AllowedSubs: []string{"sub-1"}}))
	appv1connect.RegisterProjectServiceHandler(srv, &service.Projects{Store: fakeStore{}})
	c := appv1connect.NewProjectServiceClient(connect.NewClient(connectinprocess.New(srv), bearer(token(t, key, nil))))
	r, err := c.GetProject(t.Context(), &appv1.GetProjectRequest{Id: id(1)})
	if err != nil || r.Project.Name != "fake" {
		t.Fatal(r, err)
	}
}
```
The helper that replaces Google's key endpoint while keeping the real signature check:
```go
func validator(t testing.TB) *idtoken.Validator {
	v, err := idtoken.NewValidator(context.Background(), option.WithHTTPClient(&http.Client{Transport: rt(func(r *http.Request) (*http.Response, error) {
		rec := httptest.NewRecorder()
		rec.Header().Set("Cache-Control", "public, max-age=3600")
		json.NewEncoder(rec).Encode(map[string]any{"keys": []map[string]string{{"kid": "k1", "kty": "RSA", "alg": "RS256",
			"n": b64(key.N.Bytes()), "e": b64(big.NewInt(int64(key.E)).Bytes())}}})
		return rec.Result(), nil
	})}))
	if err != nil {
		t.Fatal(err)
	}
	return v
}
```

### Inferences
- PostgreSQL's error `Detail` field quotes row values, so `describe` logs only the code, constraint and table.
- Never log a database URL or its parse error, since either may contain the password.
- OpenTelemetry is unnecessary for one user. Duration logs and slow-query logs cover the need.
- SQL text is safe to log only if queries always use parameters.

### What was tested
Go was **not** installed on this computer. I unpacked the official Go 1.27.5 (checksum verified against go.dev) into the scratch directory only. Platform: macOS x86-64. Database: a temporary local **PostgreSQL 14.5**, not 18.
- `buf lint`, `buf generate`, `go vet` and `go test -race` passed for all code printed above, which is copied from the tested files.
- Covered: the protocol table, the create/read/update/list behaviour, auth cases, the error table rows marked "yes", no leaking over the wire, CORS preflight for an allowed and a denied origin, shutdown, panic recovery, the server deadline, the 1 MiB message limit, slow-query logging, a cut connection, and a grpc-go client.
- Also run: the real binary with the database down and then up, reflection and gRPC health through `buf curl`, and a clean SIGTERM exit.
- **Not tested:** anything on Google Cloud, the Docker build, a real Google token, a real browser, an iPad client, WASM, server streaming, and the ORM.

### Gaps
- The complete test file (about 570 lines) is in a temporary scratch directory and may disappear: `/private/tmp/claude-501/s/026735560024/scratchpad/rpc_server/app/internal/httpserver/httpserver_test.go`.
- Cloud Logging's free allowance was not checked.
