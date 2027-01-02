# Go data-access layer: ent + pgx on Cloud Run to self-hosted PostgreSQL 18

Research date 2027-01-01. Scope: connection, pool, TLS, secrets, schema patterns, transactions, migrations boundary, tests. RPC server, auth and deployment are covered elsewhere.

**How to read the labels.** **[tested]** = run by the researcher, results below. Linked = from the cited page. Items under "Inferences" are reasoning. Quotations came through a page-summarising fetch tool, so re-check exact wording before quoting.

**What was actually run.** Go was not installed and Docker was not running. Official Go 1.27.5 (checksum verified), Atlas v1.4.0 (checksum matched) and a PostgreSQL 18.7 binary build (from the zonky embedded-postgres package on Maven Central) were downloaded into a scratch directory only; nothing was installed system-wide. Server: local 127.0.0.1, `max_connections=30`, `shared_buffers=32MB`, TLS on, macOS x86_64. The app role had only SELECT/INSERT/UPDATE/DELETE. All code below passed `go vet`, cross-compiled for linux/amd64 with CGO off, and the core tests also passed with `-race`.
**Not run:** anything on Cloud Run, Secret Manager, Direct VPC egress, a 1 GB VM, or testcontainers (compiled only, because no Docker daemon was available).
Scratch module: `/private/tmp/claude-501/s/026735560024/scratchpad/data_access/app`. It is temporary.

## 1. Versions, and how to open ent over pgx

### Takeaway
Use Go 1.27.5, ent v0.14.6, pgx v5.14.1. Open a `pgxpool.Pool`, wrap it with `stdlib.OpenDBFromPool`, then `entsql.OpenDB`. The deciding reason is `PingTimeout`, which recovers from connections that went silent while Cloud Run was idle. **ent code generation fails on Go 1.27 until `golang.org/x/tools` is upgraded.**

### Cited Findings
| Component | Version | Date | Source |
|---|---|---|---|
| Go | 1.27.5 | latest stable listed | [go.dev/dl](https://go.dev/dl/?mode=json) |
| entgo.io/ent | v0.14.6 | 2026-03-17 | [Go proxy](https://proxy.golang.org/entgo.io/ent/@latest) |
| jackc/pgx/v5 | v5.14.1 | 2026-12-26 | [Go proxy](https://proxy.golang.org/github.com/jackc/pgx/v5/@latest) |
| google/uuid | v1.6.0 | 2024-01-23 | [Go proxy](https://proxy.golang.org/github.com/google/uuid/@latest) |
| testcontainers-go and its postgres module | v0.45.0 | 2026-11-05 | [Go proxy](https://proxy.golang.org/github.com/testcontainers/testcontainers-go/@latest) |
| Atlas | v1.4.0 | 2026-11-17 | [release](https://github.com/ariga/atlas/releases/tag/v1.4.0) |

- **Use pgx v5.14.1 or later.** v5.14.0 fixed a high-severity flaw: `sslmode=verify-ca` without a root certificate accepted a publicly trusted certificate for any host. v5.14.0 and v5.14.1 also fixed SQL injection in the non-default simple protocol. — [pgx changelog](https://github.com/jackc/pgx/blob/v5.14.1/CHANGELOG.md)
- pgx 5.14 is tested against PostgreSQL 15 to 19. — [changelog](https://github.com/jackc/pgx/blob/v5.14.1/CHANGELOG.md)
- pgx's new `pgxpool.New2` / `stdlib.OpenDB2` are marked "recommended instead" in code comments, yet are "not yet covered by semantic version guarantees". — [connect2.go](https://github.com/jackc/pgx/blob/v5.14.1/pgxpool/connect2.go)
- ent's own example uses `sql.Open("pgx", url)` with a blank import of `pgx/v5/stdlib`, then `entsql.OpenDB(dialect.Postgres, db)`. It then calls `client.Schema.Create`; omit that line in production (section 6). — [ent SQL integration](https://entgo.io/docs/sql-integration)
- `OpenDBFromPool` sets `database/sql` max idle connections to zero, because pgxpool owns idle connections. Closing that `*sql.DB` does **not** close the pool; close both. — [stdlib/sql.go](https://github.com/jackc/pgx/blob/v5.14.1/stdlib/sql.go)

**Codegen on Go 1.27** **[tested]**
- A fresh module with `go get -tool entgo.io/ent/cmd/ent@v0.14.6` resolves `x/tools` v0.30.0 and generation fails: `internal error: package "context" without types was imported from "entgo.io/ent"`. With v0.48.0 it fails with `export data version 5 is greater than maximum supported version 4`.
- v0.50.0 to v0.54.0 work (v0.49.0 was not isolated). No public issue about this was found.

```bash
go mod init example.com/app
go get entgo.io/ent@v0.14.6 github.com/jackc/pgx/v5@v5.14.1 github.com/google/uuid@v1.6.0
go get -tool entgo.io/ent/cmd/ent@v0.14.6      # records ent as a tool, so tidy keeps it
go get golang.org/x/tools@v0.54.0              # needed on Go 1.27
go tool ent new User                           # creates ent/schema/user.go and ent/generate.go
go generate ./ent
go mod tidy
```

`ent/generate.go`, changed to use the recorded tool and the features used here:
```go
// ent/generate.go
package ent

//go:generate go tool ent generate --feature sql/upsert,sql/lock,sql/versioned-migration ./schema
```

**Open function** **[tested]** (`WaitReady`, password file, TLS and close all exercised):
```go
// internal/db/db.go
package db

import (
	"context"
	"errors"
	"fmt"
	"os"
	"strings"
	"time"

	"example.com/app/ent"

	"entgo.io/ent/dialect"
	entsql "entgo.io/ent/dialect/sql"
	"github.com/jackc/pgx/v5"
	"github.com/jackc/pgx/v5/pgxpool"
	"github.com/jackc/pgx/v5/stdlib"
)

type Config struct {
	DSN          string // no password in it
	Password     string // used when PasswordFile is empty
	PasswordFile string // mounted secret, re-read for every new connection
	MaxConns     int32
}

type DB struct {
	Ent  *ent.Client
	Pool *pgxpool.Pool
}

func Open(ctx context.Context, c Config) (*DB, error) {
	pc, err := pgxpool.ParseConfig(c.DSN)
	if err != nil {
		return nil, fmt.Errorf("parse database config: %w", err)
	}
	pc.ConnConfig.Password = c.Password
	if c.PasswordFile != "" {
		pc.BeforeConnect = func(_ context.Context, cc *pgx.ConnConfig) error {
			b, err := os.ReadFile(c.PasswordFile)
			if err != nil {
				return fmt.Errorf("read database password: %w", err)
			}
			cc.Password = strings.TrimSpace(string(b))
			return nil
		}
	}

	pc.MaxConns = c.MaxConns
	pc.MinConns = 0
	pc.MaxConnLifetime = 30 * time.Minute
	pc.MaxConnLifetimeJitter = 5 * time.Minute
	pc.MaxConnIdleTime = 5 * time.Minute
	pc.PingTimeout = 2 * time.Second
	pc.ConnConfig.ConnectTimeout = 5 * time.Second

	rp := pc.ConnConfig.RuntimeParams
	rp["application_name"] = "backend"
	rp["statement_timeout"] = "10000"                   // ms
	rp["lock_timeout"] = "3000"                         // ms
	rp["idle_in_transaction_session_timeout"] = "15000" // ms

	pool, err := pgxpool.NewWithConfig(ctx, pc)
	if err != nil {
		return nil, fmt.Errorf("create pool: %w", err)
	}
	// Sets database/sql's idle limit to 0: pgxpool owns idle connections.
	sqlDB := stdlib.OpenDBFromPool(pool)
	drv := entsql.OpenDB(dialect.Postgres, sqlDB)
	return &DB{Ent: ent.NewClient(ent.Driver(drv)), Pool: pool}, nil
}

// Close closes the sql.DB first; that does not close the pool, so close it too.
func (d *DB) Close() error {
	err := d.Ent.Close()
	d.Pool.Close()
	return err
}

// WaitReady retries the first connection. Use it in the startup probe or before serving.
func (d *DB) WaitReady(ctx context.Context) error {
	delay := 250 * time.Millisecond
	for {
		attempt, cancel := context.WithTimeout(ctx, 5*time.Second)
		err := d.Pool.Ping(attempt)
		cancel()
		if err == nil {
			return nil
		}
		select {
		case <-ctx.Done():
			return errors.Join(ctx.Err(), err)
		case <-time.After(delay):
			delay = min(delay*2, 5*time.Second)
		}
	}
}
```

| Option | Evidence | Verdict |
|---|---|---|
| `pgxpool` + `OpenDBFromPool` | Silent dead connection: recovered in 2 s, no error **[tested]** | **Recommend** |
| `stdlib.OpenDB` + `database/sql` pool | Same test: used the whole 8 s deadline, then failed **[tested]** | Fine on a stable network; fewer parts |
| `sql.Open("pgx", dsn)` | As above; no Go hooks such as `BeforeConnect` | Quick scripts |
| `New2` / `OpenDB2` | No semver promise | Wait |

### Inferences
- The silent-connection result follows from the code: both pools ping a connection idle for more than one second, but only pgxpool has a separate ping time limit. `stdlib` could get one through a custom reset hook, which is more code. — [pool.go](https://github.com/jackc/pgx/blob/v5.14.1/pgxpool/pool.go), [stdlib/sql.go](https://github.com/jackc/pgx/blob/v5.14.1/stdlib/sql.go)
- pgxpool also leaves a route to raw pgx (`DB.Pool`) for odd queries, sharing the same connection budget.
- Do not also call `SetMaxOpenConns`/`SetMaxIdleConns` on the wrapped `*sql.DB`: one limit, in one place.

### Gaps
- Whether ent will ship an `x/tools` bump is unknown.

## 2. Pool, Cloud Run behaviour, timeouts, retries

### Takeaway
The starting point holds: **4 connections per instance, at most 3 instances, no PgBouncer**. Keep `MinConns` at 0, set a ping timeout, give every request a deadline, and retry only what is known not to have committed.

### Cited Findings

**Connection budget**
- Google suggests starting at 3 maximum instances to protect the budget. — [Max instances](https://docs.cloud.google.com/run/docs/configuring/max-instances-limits)
- The limit applies per revision, so the total can double during a rollout; spikes can also exceed it briefly. — [same](https://docs.cloud.google.com/run/docs/configuring/max-instances-limits)
- pgxpool's default maximum is the greater of 4 or the CPU count, so set it explicitly. Other defaults: lifetime 1 h, idle 30 min, health check 1 min, no ping timeout. — [pool.go](https://github.com/jackc/pgx/blob/v5.14.1/pgxpool/pool.go)
- By contrast `database/sql` defaults to unlimited open connections and two idle. — [Go: managing connections](https://go.dev/doc/database/manage-connections)

| Case | App connections |
|---|---|
| 3 instances x 4 | 12 |
| During a deploy (two revisions) | 24 |
| Role limit from the companion setup notes | 25 |
| `max_connections` 30 minus 3 superuser slots | 27 |

**Idle instances and throttled CPU**
- With request-based billing, CPU is allocated only while processing requests, starting and shutting down. Idle instances last at most 15 minutes unless kept by minimum instances, and can stop at any time. — [Billing settings](https://docs.cloud.google.com/run/docs/configuring/billing-settings)
- Outbound connections to the VPC time out after 10 minutes idle. They can also be dropped when infrastructure is updated, so apps should re-establish them. — [Container contract](https://docs.cloud.google.com/run/docs/container-contract)
- Shutdown: SIGTERM, then 10 seconds before SIGKILL. The container must listen within 4 minutes. — [Container contract](https://docs.cloud.google.com/run/docs/container-contract)
- With Direct VPC egress, connections may take a minute or more to establish at instance startup. Google recommends an HTTP startup probe that tests egress, with retries, and clients that tolerate resets. — [Direct VPC egress](https://docs.cloud.google.com/run/docs/configuring/vpc-direct-vpc)

**How the pool deals with stale connections** — [pool.go](https://github.com/jackc/pgx/blob/v5.14.1/pgxpool/pool.go)
- On acquire it discards connections past their lifetime and, by default, pings any idle for at least 1 second. It tries up to `MaxConns + 1` times, so a pool full of dead connections still ends with a fresh one.
- Without `PingTimeout`, a stalled ping can use up the caller's whole deadline.

**Recommended settings**

| Setting | Value | Why |
|---|---|---|
| `MaxConns` | 4 | 24 during a deploy still fits |
| `MinConns` / `MinIdleConns` | 0 | no wasted memory on the 1 GB server; health checks cannot be relied on while throttled |
| `MaxConnIdleTime` | 5 min | below the 10-minute VPC idle timeout |
| `MaxConnLifetime` + jitter | 30 min + 5 min | picks up rotated credentials, avoids all reconnecting together |
| `PingTimeout` | 2 s | bounds a dead-connection check |
| `HealthCheckPeriod` | default 1 min | must be above 0, or v5.14.1 returns an error ([changelog](https://github.com/jackc/pgx/blob/v5.14.1/CHANGELOG.md)) |
| `ConnectTimeout` | 5 s | pgxpool otherwise applies 2 minutes ([pool.go](https://github.com/jackc/pgx/blob/v5.14.1/pgxpool/pool.go)) |
| `statement_timeout` | 10 s | server-side stop if the client vanishes |
| `lock_timeout` | 3 s | do not queue behind a migration |
| `idle_in_transaction_session_timeout` | 15 s | frees locks if an instance freezes mid-transaction |
| Request deadline | about 5 s reads, 10 s writes | covers waiting for the pool as well as the query |

**Failure behaviour observed** **[tested]**

| Situation | Result |
|---|---|
| Postgres restarted under 4 pooled connections, idle over 1 s | first ent query succeeded, no error |
| Backends terminated under 1 s after use (no ping) | 4 queries failed with SQLSTATE `57P01`, one per pooled connection; then normal. `pgconn.SafeToRetry` = false |
| Connection silently blackholed, new ones fine | pgxpool 2 s then success; `stdlib.OpenDB` failed at the 8 s deadline |
| Context deadline during a query | error wraps `context.DeadlineExceeded`; **connection is destroyed** (pool 1 to 0) |
| `statement_timeout` fires | SQLSTATE `57014`; connection is kept |
| Pool size 1, outer client used inside a transaction | self-deadlock until the context deadline |

**What may be retried**

| Error | Retry? | Basis |
|---|---|---|
| `40001` serialization failure | yes, the whole transaction | [Postgres docs](https://www.postgresql.org/docs/18/mvcc-serialization-failure-handling.html) |
| `40P01` deadlock | yes, the whole transaction ("may be advisable") | [same](https://www.postgresql.org/docs/18/mvcc-serialization-failure-handling.html) |
| `pgconn.SafeToRetry(err)` is true | yes: failed before any data was sent | [pgconn/errors.go](https://github.com/jackc/pgx/blob/v5.14.1/pgconn/errors.go) |
| `57P01`, reset or EOF mid-query | reads, or idempotent writes only | inference |
| Connection lost during COMMIT | **no**: outcome unknown | inference |
| Context deadline or cancel | no: the caller has given up | inference |
| `23505` unique violation | usually no; it may be a lasting conflict | [Postgres docs](https://www.postgresql.org/docs/18/mvcc-serialization-failure-handling.html) |
| `23503`, `23514`, `42501` | no: bug or bad input | inference |

- Postgres says to retry the complete transaction, including the logic that decides what to write, and offers no automatic retry. — [same](https://www.postgresql.org/docs/18/mvcc-serialization-failure-handling.html)
- `database/sql` itself retries `driver.ErrBadConn` twice, then opens a new connection. — [sql.go](https://cs.opensource.google/go/go/+/refs/tags/go1.27.5:src/database/sql/sql.go)

### Inferences
- PgBouncer would solve fan-in from many clients. Here the worst case is about 24 connections, so it would only add another process to a 1 GB VM.
- Pass the request `ctx` to every ent call. Never store it, and never use `context.Background()` in a handler: an abandoned request would hold one of 4 connections.
- Do not start goroutines that query after replying; the CPU may be taken away mid-query. Commit before responding.
- Startup: call `WaitReady` with a deadline of about 2 to 3 minutes, or have the startup probe do it. Keep the database out of any **liveness** probe, or a database restart will also restart the app.
- Shutdown on SIGTERM: stop accepting work, let requests finish (about 8 s), then `DB.Close()`.
- A single-user service could run with 1 maximum instance; 3 is simply safe.
- Instance billing (CPU always on) is unnecessary for the pool, and risks the $0 target.

### Gaps
- What the 10-minute VPC timeout looks like to the client (reset or silence) is not documented on the page; the silent case was simulated with a local proxy.
- Pool values are judgement, not load-tested.

## 3. Password from Secret Manager, and TLS

### Takeaway
Simplest good choice: an environment variable pinned to a secret **version**. For TLS go beyond `require`: ship the server's certificate and use `verify-ca`, or `verify-full` if the certificate lists the server's IP address as a SAN.

### Cited Findings

**Secrets**

| | Environment variable | Mounted file |
|---|---|---|
| Read when | instance startup | each time the file is read |
| If retrieval fails | instance does not start | the read fails later |
| Version | pin it, not `latest` | `latest` suits rotation |
| Flag | `--update-secrets=DB_PASSWORD=db-password:1` | `--update-secrets=/secrets/db/password=db-password:latest` |

— all from [Cloud Run secrets](https://docs.cloud.google.com/run/docs/configuring/services/secrets). Mount in a new directory; `/dev`, `/proc` and `/sys` are not allowed, and two secrets cannot share a path.

- **[tested]** Rotation through a file works with the `BeforeConnect` hook above: with a wrong password the pool failed with `28P01`; after the file changed, the same pool connected. Trailing newlines are trimmed.
- `BeforeConnect` receives a copy of the config, so it does not affect open connections. — [pool.go](https://github.com/jackc/pgx/blob/v5.14.1/pgxpool/pool.go)
- pgx tries to redact passwords in parse errors, but calls that best effort and warns against exposing such errors. — [pgconn/config.go](https://github.com/jackc/pgx/blob/v5.14.1/pgconn/config.go)

**TLS modes** — [libpq SSL](https://www.postgresql.org/docs/18/libpq-ssl.html)

| sslmode | Encrypted | Stops impersonation |
|---|---|---|
| `require` | yes | no |
| `verify-ca` | yes | depends on CA policy; "often" enough for a local CA or self-signed certificate |
| `verify-full` | yes | yes; also matches the host name or IP |

- libpq will match an IP against the Common Name if there is no suitable SAN. — [libpq SSL](https://www.postgresql.org/docs/18/libpq-ssl.html) **Go will not** (test below).
- In pgx, `require` plus `sslrootcert` behaves as `verify-ca`; `verify-ca` with no root certificate falls back to the system roots and also checks the host name. — [pgconn/config.go](https://github.com/jackc/pgx/blob/v5.14.1/pgconn/config.go)

**Self-signed certificate results, connecting to an IP address** **[tested]**

| Setting | Cert with IP SAN | CN is the IP, no SAN | CN is a DNS name, no SAN |
|---|---|---|---|
| `require` | ok | ok | ok |
| `verify-ca` + its `sslrootcert` | ok | ok | ok |
| `verify-full` + its `sslrootcert` | **ok** | fails: "relies on legacy Common Name field, use SANs" | fails: "doesn't contain any IP SANs" |
| `verify-ca`, wrong root file | fails | fails | not tested |
| `verify-ca`, no root file | fails | not reported | not reported |

So `verify-ca` does not need the certificate to match the IP; `verify-full` does, through an `IP:` SAN. Successful connections used TLS 1.3, seen in `pg_stat_ssl`.

Certificate with an IP SAN (this form was used in the test, with a different IP and lifetime):
```bash
openssl req -x509 -newkey rsa:2048 -nodes -days 3650 -subj "/CN=db.internal" \
  -addext "subjectAltName=DNS:db.internal,IP:10.10.0.10" \
  -keyout server.key -out server.crt
chmod 600 server.key     # private key stays on the VM, owned by postgres
```
DSN without a password:
```
postgres://app_rw@10.10.0.10:5432/appdb?sslmode=verify-full&sslrootcert=/etc/db/server.crt
```

### Inferences
- Recommended: a pinned env var. It fails visibly at startup, and rotation is add version, `ALTER ROLE`, deploy. Use a file only if you want rotation without a deploy. Either way, connections between the role change and the new value fail.
- Store only the password as a secret. Host, user, database and the public `server.crt` are not secret; copy the certificate into the image. This also avoids URL-escaping password characters in the DSN.
- With a self-signed certificate used as its own root, only the holder of its key can pass `verify-ca`, so it is close to `verify-full` here. Prefer `verify-full` because adding the SAN costs nothing.
- Debian's default "snakeoil" certificate may lack an IP SAN; create a dedicated one.
- Put the expiry date in a calendar: an expired certificate stops all verified connections. Replacing it requires shipping the new root first; `sslrootcert` can contain both certificates during the change (PEM bundle, not tested).

### Gaps
- Exact Secret Manager cost was not checked here.

## 4. ent schema and query patterns

### Takeaway
Validate in Go for friendly errors **and** in Postgres with CHECK constraints for truth. Generate UUIDv7 in Go with `uuidv7()` as the database default. Use a UUID key plus a unique `(user_id, code)` index, because ent does not allow composite keys on ordinary entities.

### Cited Findings

**Decisions**

| Need | Pattern | Why / evidence |
|---|---|---|
| UUID key | Go `uuid.NewV7` + `entsql.DefaultExpr("uuidv7()")` | ID is known before insert; hand-written SQL works too. Both gave version 7 **[tested]** |
| Enum | `field.Enum` (text column) + CHECK | ent stores enums as strings by default; native types use Atlas Composite Schema, "exclusively" Pro ([ent enums](https://entgo.io/docs/migration/enum-types)) |
| Optional FK | `Optional().Nillable()` | nullable column and `*uuid.UUID` in Go ([ent fields](https://entgo.io/docs/schema-fields)) |
| User id + code | `index.Fields("user_id","dmc_id").Unique()` | composite IDs via `field.ID` are "valid only for edge schemas" ([ent source](https://github.com/ent/ent/blob/v0.14.6/schema/field/annotation.go)) |
| Integer range | `Range(0,255)` + CHECK | Go rejects first (`IsValidationError`); raw SQL gets `23514` **[tested]** |
| Max length | `MaxLen(10)` **and** `SchemaType varchar(10)` | `MaxLen` alone produced an unbounded `character varying` **[tested]** |
| Date only | `field.Time` + `SchemaType date` | returned midnight UTC **[tested]** |
| Timestamps | Go default + `CURRENT_TIMESTAMP` default | column is `timestamptz` **[tested]**. `UpdateDefault` runs only through ent |
| On delete | `entsql.OnDelete` on the `edge.To` side | cascade and set-null both verified **[tested]**; [ent annotations](https://entgo.io/docs/schema-annotations) |
| FK indexes | declare explicitly | Postgres does not index referencing columns automatically ([docs](https://www.postgresql.org/docs/18/ddl-constraints.html)) |

- `uuidv7()` is time-ordered, with millisecond precision plus a sub-millisecond part and random bits. — [Postgres UUID functions](https://www.postgresql.org/docs/18/functions-uuid.html)
- A composite index on `(user_id, x)` also serves lookups by `user_id`, so no second index is needed (inference from leftmost-prefix use).

**Schema files** (representative; all generated, migrated and queried) **[tested]**
```go
// ent/schema/mixin.go
package schema

import (
	"time"

	"entgo.io/ent"
	"entgo.io/ent/dialect/entsql"
	"entgo.io/ent/schema/field"
	"entgo.io/ent/schema/mixin"
	"github.com/google/uuid"
)

func newUUIDv7() uuid.UUID { return uuid.Must(uuid.NewV7()) }

// IDMixin: UUIDv7 made in Go, with uuidv7() as the column default for rows inserted by hand.
type IDMixin struct{ mixin.Schema }

func (IDMixin) Fields() []ent.Field {
	return []ent.Field{
		field.UUID("id", uuid.UUID{}).
			Default(newUUIDv7).
			Immutable().
			Annotations(entsql.DefaultExpr("uuidv7()")),
	}
}

type TimeMixin struct{ mixin.Schema }

func (TimeMixin) Fields() []ent.Field {
	return []ent.Field{
		field.Time("created_at").Default(time.Now).Immutable().
			Annotations(entsql.Default("CURRENT_TIMESTAMP")),
		field.Time("updated_at").Default(time.Now).UpdateDefault(time.Now).
			Annotations(entsql.Default("CURRENT_TIMESTAMP")),
	}
}
```

```go
// ent/schema/user.go
package schema

import (
	"entgo.io/ent"
	"entgo.io/ent/dialect/entsql"
	"entgo.io/ent/schema/edge"
	"entgo.io/ent/schema/field"
)

type User struct{ ent.Schema }

func (User) Mixin() []ent.Mixin { return []ent.Mixin{IDMixin{}} }

func (User) Fields() []ent.Field { return []ent.Field{field.String("name").NotEmpty()} }

func (User) Edges() []ent.Edge {
	return []ent.Edge{
		// OnDelete goes on the edge.To side.
		edge.To("projects", Project.Type).Annotations(entsql.OnDelete(entsql.Cascade)),
		edge.To("shopping_items", ShoppingListItem.Type).Annotations(entsql.OnDelete(entsql.Cascade)),
		edge.To("threads", Thread.Type).Annotations(entsql.OnDelete(entsql.Cascade)),
	}
}
```

```go
// ent/schema/project.go
package schema

import (
	"entgo.io/ent"
	"entgo.io/ent/dialect"
	"entgo.io/ent/dialect/entsql"
	"entgo.io/ent/schema"
	"entgo.io/ent/schema/edge"
	"entgo.io/ent/schema/field"
	"entgo.io/ent/schema/index"
	"github.com/google/uuid"
)

type Project struct{ ent.Schema }

func (Project) Mixin() []ent.Mixin { return []ent.Mixin{IDMixin{}} }

func (Project) Fields() []ent.Field {
	return []ent.Field{
		field.String("name").NotEmpty(),
		field.UUID("user_id", uuid.UUID{}),
		field.Enum("status").
			NamedValues("Abstract", "abstract", "Planning", "planning", "Ready", "ready",
				"InProgress", "in_progress", "Done", "done", "Shelved", "shelved").
			Default("abstract"),
		field.Time("deadline").Optional().Nillable().
			SchemaType(map[string]string{dialect.Postgres: "date"}),
		field.String("recipient").Optional().Nillable(),
	}
}

func (Project) Edges() []ent.Edge {
	return []ent.Edge{
		edge.From("owner", User.Type).Ref("projects").Field("user_id").Unique().Required(),
		edge.To("documents", Document.Type).Annotations(entsql.OnDelete(entsql.SetNull)),
	}
}

func (Project) Indexes() []ent.Index {
	return []ent.Index{index.Fields("user_id", "status")}
}

func (Project) Annotations() []schema.Annotation {
	return []schema.Annotation{entsql.Checks(map[string]string{
		"projects_status_check": "status IN ('abstract','planning','ready','in_progress','done','shelved')",
	})}
}
```

```go
// ent/schema/document.go
package schema

import (
	"entgo.io/ent"
	"entgo.io/ent/dialect/entsql"
	"entgo.io/ent/schema/edge"
	"entgo.io/ent/schema/field"
	"entgo.io/ent/schema/index"
	"github.com/google/uuid"
)

type Document struct{ ent.Schema }

func (Document) Mixin() []ent.Mixin { return []ent.Mixin{IDMixin{}, TimeMixin{}} }

func (Document) Fields() []ent.Field {
	return []ent.Field{
		field.String("name").NotEmpty(),
		// Optional FK: Optional() makes it NULLable, Nillable() makes the Go field *uuid.UUID.
		field.UUID("project_id", uuid.UUID{}).Optional().Nillable(),
		field.String("path").Optional().Nillable(),
	}
}

func (Document) Edges() []ent.Edge {
	return []ent.Edge{
		edge.From("project", Project.Type).Ref("documents").Field("project_id").Unique(),
		edge.To("items", ShoppingListItem.Type).Annotations(entsql.OnDelete(entsql.SetNull)),
	}
}

func (Document) Indexes() []ent.Index { return []ent.Index{index.Fields("project_id")} }
```

```go
// ent/schema/shoppinglistitem.go
package schema

import (
	"entgo.io/ent"
	"entgo.io/ent/dialect/entsql"
	"entgo.io/ent/schema"
	"entgo.io/ent/schema/edge"
	"entgo.io/ent/schema/field"
	"entgo.io/ent/schema/index"
	"github.com/google/uuid"
)

type ShoppingListItem struct{ ent.Schema }

func (ShoppingListItem) Mixin() []ent.Mixin { return []ent.Mixin{IDMixin{}} }

func (ShoppingListItem) Fields() []ent.Field {
	return []ent.Field{
		field.String("name").NotEmpty(),
		field.UUID("user_id", uuid.UUID{}),
		field.UUID("list_id", uuid.UUID{}).Optional().Nillable(),
		field.Text("note").Default(""),
		field.Int("quantity").Default(1).Positive(),
		field.Bool("in_hand").Default(false),
	}
}

func (ShoppingListItem) Edges() []ent.Edge {
	return []ent.Edge{
		edge.From("owner", User.Type).Ref("shopping_items").Field("user_id").Unique().Required(),
		edge.From("list", Document.Type).Ref("items").Field("list_id").Unique(),
	}
}

func (ShoppingListItem) Indexes() []ent.Index {
	return []ent.Index{index.Fields("user_id", "in_hand"), index.Fields("list_id")}
}

func (ShoppingListItem) Annotations() []schema.Annotation {
	return []schema.Annotation{entsql.Checks(map[string]string{
		"shopping_list_items_quantity_check": "quantity > 0",
	})}
}
```

```go
// ent/schema/thread.go
package schema

import (
	"entgo.io/ent"
	"entgo.io/ent/dialect"
	"entgo.io/ent/dialect/entsql"
	"entgo.io/ent/schema"
	"entgo.io/ent/schema/edge"
	"entgo.io/ent/schema/field"
	"entgo.io/ent/schema/index"
	"github.com/google/uuid"
)

type Thread struct{ ent.Schema }

func (Thread) Mixin() []ent.Mixin { return []ent.Mixin{IDMixin{}} }

func (Thread) Fields() []ent.Field {
	return []ent.Field{
		field.UUID("user_id", uuid.UUID{}).Immutable(),
		field.String("dmc_id").MaxLen(10).NotEmpty().Immutable().
			SchemaType(map[string]string{dialect.Postgres: "varchar(10)"}),
		field.Int16("red").Range(0, 255),
		field.Int16("lightness").Range(0, 100),
		field.Int16("alpha").Range(-128, 127),
		field.Bool("owned").Default(false),
	}
}

func (Thread) Edges() []ent.Edge {
	return []ent.Edge{
		edge.From("owner", User.Type).Ref("threads").Field("user_id").Unique().Required().Immutable(),
	}
}

func (Thread) Indexes() []ent.Index {
	return []ent.Index{index.Fields("user_id", "dmc_id").Unique()}
}

func (Thread) Annotations() []schema.Annotation {
	return []schema.Annotation{entsql.Checks(map[string]string{
		"threads_red_check":       "red BETWEEN 0 AND 255",
		"threads_lightness_check": "lightness BETWEEN 0 AND 100",
		"threads_alpha_check":     "alpha BETWEEN -128 AND 127",
	})}
}
```

The remaining columns (`green`, `blue`, `beta`, project `type` and `path`, document `type`, item `store`) follow the same patterns and were left out of the test schema.

**Queries** (these exact snippets were compiled; the same operations were run in tests with slightly different arguments) **[tested]**
```go
// Eager loading. 5 projects: a loop made 6 queries, this made 2.
projects, err := client.Project.Query().
	Where(project.UserID(userID)).
	WithDocuments(func(q *ent.DocumentQuery) { q.Order(document.ByCreatedAt()) }).
	All(ctx)

// Upsert. Needs --feature sql/upsert.
id, err := client.Thread.Create().
	SetUserID(userID).SetDmcID("310").SetRed(1).SetLightness(1).SetAlpha(-5).
	OnConflictColumns(thread.FieldUserID, thread.FieldDmcID).
	Update(func(u *ent.ThreadUpsert) { u.UpdateRed() }). // only the columns meant to change
	ID(ctx)

// Bulk delete with a predicate; returns the number of rows. ALWAYS include the user.
n, err := client.ShoppingListItem.Delete().
	Where(shoppinglistitem.UserID(userID), shoppinglistitem.InHand(true)).
	Exec(ctx)

// Keyset pagination: ask for one extra row to learn whether there is a next page.
q := client.Document.Query().Where(document.ProjectID(projectID)).
	Order(document.ByID()).Limit(pageSize + 1)
if after != uuid.Nil {
	q = q.Where(document.IDGT(after))
}
rows, err := q.All(ctx)

// Ownership check inside the write. Another user's row gives ent.IsNotFound(err) == true.
p, err := client.Project.UpdateOneID(id).Where(project.UserID(userID)).SetName(name).Save(ctx)
```

- **Upsert trap** **[tested]**: `UpdateNewValues()` writes every column of the attempted insert, including defaults. An existing row with `owned = true` became `false` because `owned` was not set. Use the explicit `Update(...)` form for partial changes.
- Upsert keeps the original row's ID, and `.ID(ctx)` returns it; `CreateBulk(...).OnConflictColumns(...)` works **[tested]**. Postgres requires a conflict target. — [ent feature flags](https://entgo.io/docs/feature-flags)
- `DoNothing()` returns `sql.ErrNoRows` when the row exists; treat that as success **[tested]**.
- ent loads each edge with an additional query rather than one big join. — [ent eager loading](https://entgo.io/docs/eager-load)
- Error mapping **[tested]**: `ent.IsNotFound`, `ent.IsValidationError`, and `ent.IsConstraintError` (true for `23505` and `23503`). `errors.As(err, &pgErr)` with `*pgconn.PgError` works through ent's wrapping and gives `Code` and `ConstraintName`.

### Inferences
- Renaming an enum value means editing both the Go list and the CHECK, in one migration. Add values to the database before deploying code that writes them.
- `Document` has no `user_id` in the planned model. A document with no project therefore has **no owner**, so it cannot be scoped to a user. Add a required `user_id` to `Document` before the first migration.
- Deleting a project sets `project_id` to null here, leaving its documents behind. Cascade is the alternative; stored files would then need separate cleanup. This is a product choice.
- A table called `users` (ent's plural) avoids the reserved word `user`.
- The ID cursor gives creation order only approximately when several instances create IDs. That is fine here; for another sort order, use `(sort column, id)` as the cursor.
- Cap page size on the server (for example 100).

### Gaps
- Native Postgres enums through ent were not tested.

## 5. Transactions

### Takeaway
One `WithTx` helper, default isolation (Read Committed), no outside effects inside it. Use the retrying version with Serializable only for read-then-write logic.

### Cited Findings
- ent documents the same helper shape (roll back on error or panic, else commit), `BeginTx` with `sql.TxOptions` for isolation, and `tx.OnCommit` / `tx.OnRollback` hooks. — [ent transactions](https://entgo.io/docs/transactions)
- If the context given to `BeginTx` is cancelled, `database/sql` rolls back and `Commit` returns an error. — [database/sql](https://pkg.go.dev/database/sql)

```go
// internal/db/tx.go
package db

import (
	"context"
	"database/sql"
	"errors"
	"fmt"
	"math/rand/v2"
	"time"

	"example.com/app/ent"

	"github.com/jackc/pgx/v5/pgconn"
)

// WithTx runs fn in one transaction. fn must use tx only, never the outer client.
func WithTx(ctx context.Context, c *ent.Client, opts *sql.TxOptions, fn func(ctx context.Context, tx *ent.Tx) error) (err error) {
	tx, err := c.BeginTx(ctx, opts)
	if err != nil {
		return fmt.Errorf("begin: %w", err)
	}
	defer func() {
		if v := recover(); v != nil {
			_ = tx.Rollback()
			panic(v)
		}
	}()
	if err := fn(ctx, tx); err != nil {
		if rerr := tx.Rollback(); rerr != nil && !errors.Is(rerr, sql.ErrTxDone) {
			err = errors.Join(err, fmt.Errorf("rollback: %w", rerr))
		}
		return err
	}
	if err := tx.Commit(); err != nil {
		return fmt.Errorf("commit: %w", err)
	}
	return nil
}

// RetryableTx reports errors after which Postgres guarantees the transaction did not commit.
func RetryableTx(err error) bool {
	var pg *pgconn.PgError
	if errors.As(err, &pg) {
		switch pg.Code {
		case "40001", "40P01": // serialization_failure, deadlock_detected
			return true
		}
		return false
	}
	return pgconn.SafeToRetry(err) // nothing was sent
}

// WithTxRetry re-runs the whole function, so fn must have no outside side effects.
func WithTxRetry(ctx context.Context, c *ent.Client, opts *sql.TxOptions, fn func(ctx context.Context, tx *ent.Tx) error) error {
	const attempts = 4
	var err error
	for i := range attempts {
		if err = WithTx(ctx, c, opts, fn); err == nil || !RetryableTx(err) {
			return err
		}
		if i == attempts-1 {
			break
		}
		backoff := time.Duration(20<<i)*time.Millisecond + rand.N(20*time.Millisecond)
		select {
		case <-ctx.Done():
			return errors.Join(ctx.Err(), err)
		case <-time.After(backoff):
		}
	}
	return fmt.Errorf("transaction failed after %d attempts: %w", attempts, err)
}
```

- **[tested]** Three concurrent Serializable increments: with `WithTx`, 2 of 3 failed with `40001`; with `WithTxRetry`, 0 failed and the total was right.
- **[tested]** `Query().Where(...).ForUpdate()` works inside a transaction with `--feature sql/lock`. — [ent row locks](https://entgo.io/docs/feature-flags)

Example use (compiled only):
```go
err := db.WithTx(ctx, client, nil, func(ctx context.Context, tx *ent.Tx) error {
	p, err := tx.Project.Create().SetName(name).SetUserID(userID).Save(ctx)
	if err != nil {
		return err
	}
	return tx.Document.Create().SetName("Notes").SetProjectID(p.ID).Exec(ctx)
})
```

### Inferences
- A single ent create, update or delete normally needs no helper. Prefer one atomic statement (`AddQuantity(1)`, an upsert, a predicate delete) over read-then-write.
- Inside `fn`, using the outer client asks for a second connection: the self-deadlock in section 2.
- Keep network calls (Cloud Storage, email) out of `fn`: they hold a connection and may run twice. Do them after `WithTx` returns nil, which is easier to follow than an `OnCommit` hook.
- ent schema hooks (for example audit fields) run in the app only; raw SQL bypasses them.

### Gaps
- None that affect the guide.

## 6. Keeping automatic migration out of production

### Takeaway
Never call `client.Schema.Create` in the service. Generate SQL with Atlas, review and commit it, apply it as the owner role, then deploy. The app role's lack of DDL rights enforces this.

### Cited Findings
- Versioned mode writes migration files instead of applying computed changes directly. Replay mode rebuilds state on a throwaway dev database and needs no production connection. — [ent versioned migrations](https://entgo.io/docs/versioned-migrations)
- **[tested]** Atlas v1.4.0 standard binary, **without login**, ran `migrate diff --to ent://ent/schema` and `migrate apply` against PostgreSQL 18.7. It emitted `DEFAULT uuidv7()`, all CHECKs, foreign keys and indexes. This closes an open question in the companion migration notes.
- **[tested]** A running PostgreSQL 18 database can be the dev database, so Docker is optional.

```bash
atlas migrate diff init \
  --dir "file://ent/migrate/migrations" --to "ent://ent/schema" \
  --dev-url "docker://postgres/18/dev?search_path=public"     # docker:// form not run here

atlas migrate apply --dir "file://ent/migrate/migrations" \
  --url "postgres://app_owner@HOST:5432/appdb?search_path=public&sslmode=require"
```
- **[tested]** As the app role, `CREATE TABLE` failed with `42501 permission denied for schema public`. `Schema.Create` failed with `42501 must be owner of table documents`, **even though migrations had just been applied**: ent still saw differences.

### Inferences
- Service role: CONNECT, schema USAGE, and SELECT/INSERT/UPDATE/DELETE on tables. No sequence grants are needed with UUID keys. Grant future tables through `ALTER DEFAULT PRIVILEGES FOR ROLE app_owner`, or each new table gives `42501` at runtime.
- The companion setup notes use a schema named `app`, while this test used `public`. Use the same `search_path` in the Atlas URL as the role's `search_path`; otherwise tables land in one schema and the app reads another.
- Atlas keeps `atlas_schema_revisions` beside the tables when the URL has a `search_path`; revoke the app role's access to it.
- CI check: run `go generate ./ent`, then `atlas migrate diff`, and fail if `git status` shows changes.
- Order: backup, migrate, deploy. Additive changes first, removals after the old revision is gone.

### Gaps
- Atlas behaviour behind the `docker://` URL was not run.

## 7. Testing

### Takeaway
Test against real PostgreSQL 18 with the real migration files. SQLite would not run this schema or reproduce its failures.

### Cited Findings
- testcontainers' Postgres module: `postgres.Run(ctx, image, opts...)`, `BasicWaitStrategies()` (there is no default wait), `ConnectionString(ctx, "sslmode=disable")`. `Snapshot`/`Restore` reset state between tests; do not name the database `postgres` when using them. — [testcontainers Postgres](https://golang.testcontainers.org/modules/postgres/)
- ent's testing page shows `enttest.Open` with in-memory SQLite and auto-migration, and does not mention Postgres. — [ent testing](https://entgo.io/docs/testing)
- testcontainers-go v0.45.0 declares Go 1.26.0 as its minimum. — [Go proxy go.mod](https://proxy.golang.org/github.com/testcontainers/testcontainers-go/@v/v0.45.0.mod)

Helper. **[tested]** for `Migrate` and `db.Open` against local PostgreSQL 18.7; the container function `New` is **compiled only**:
```go
// internal/dbtest/dbtest.go
// Package dbtest starts a throwaway PostgreSQL 18 and applies the real migrations to it.
package dbtest

import (
	"context"
	"os"
	"path/filepath"
	"sort"
	"testing"

	"example.com/app/internal/db"

	"github.com/jackc/pgx/v5"
	"github.com/testcontainers/testcontainers-go"
	"github.com/testcontainers/testcontainers-go/modules/postgres"
)

// Migrate runs every .sql file in name order. Simple protocol, so a file may hold many statements.
func Migrate(t testing.TB, dsn, dir string) {
	t.Helper()
	ctx := context.Background()
	conn, err := pgx.Connect(ctx, dsn)
	if err != nil {
		t.Fatal(err)
	}
	defer conn.Close(ctx)
	files, err := filepath.Glob(filepath.Join(dir, "*.sql"))
	if err != nil || len(files) == 0 {
		t.Fatalf("no migrations in %s: %v", dir, err)
	}
	sort.Strings(files)
	for _, f := range files {
		b, err := os.ReadFile(f)
		if err != nil {
			t.Fatal(err)
		}
		if _, err := conn.PgConn().Exec(ctx, string(b)).ReadAll(); err != nil {
			t.Fatalf("%s: %v", filepath.Base(f), err)
		}
	}
}

func New(t testing.TB, migrationsDir string) *db.DB {
	t.Helper()
	ctx := context.Background()
	ctr, err := postgres.Run(ctx, "postgres:18-alpine",
		postgres.WithDatabase("app_test"),
		postgres.WithUsername("app"),
		postgres.WithPassword("test-only"),
		postgres.BasicWaitStrategies(),
	)
	testcontainers.CleanupContainer(t, ctr)
	if err != nil {
		t.Fatalf("start postgres: %v", err)
	}
	dsn, err := ctr.ConnectionString(ctx, "sslmode=disable")
	if err != nil {
		t.Fatal(err)
	}
	Migrate(t, dsn, migrationsDir)
	d, err := db.Open(ctx, db.Config{DSN: dsn, Password: "test-only", MaxConns: 4})
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = d.Close() })
	return d
}
```

Without testcontainers:
```bash
docker run --rm -d --name pgtest -e POSTGRES_PASSWORD=test-only -p 127.0.0.1:55432:5432 postgres:18-alpine
```

### Inferences
- Why not SQLite: it has no `uuidv7()`, `timestamptz`, roles, `FOR UPDATE`, SQLSTATE codes, or Postgres concurrency behaviour. `enttest` also auto-migrates, so the committed SQL is never tested.
- Start one container per package (`TestMain` or `sync.Once`) and create a new user per test. Every query is scoped by user, so tests stay separate without resets.
- `Migrate` ignores Atlas directives such as `txmode none`. Once a migration needs them, run the Atlas CLI in the test setup instead.
- Tests worth having: migrations apply from empty; each constraint rejects bad data; user A cannot read or change user B's rows; upsert leaves unspecified columns alone; the app role cannot run DDL.
- Pin the image to the server's major version.

### Gaps
- The container path was not executed. First use should confirm it with Docker running.
