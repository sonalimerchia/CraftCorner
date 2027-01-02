# Migrating a small self-hosted PostgreSQL database (schema migrations with Atlas + ent; host-to-host moves)

Research date 2027-01-01. Current versions seen: PostgreSQL 19 (released 2026-11-19), Atlas v1.4.0 (2026-11-17), ent v0.14.6 (2026-03-17). **Nothing here was executed**: commands come from the cited docs; anything assembled by the researcher is under "Inferences" and labelled. Docs examples often say `postgres/15`; replace with the major version the VM really runs.

## 1. Atlas + ent versioned workflow, and what is free

### Takeaway
The free path works: use the **standard Atlas binary (no login needed for the core commands per the docs)** for `migrate diff/apply/status/validate/hash/new`. The Community (Apache 2.0) binary does **not** support `ent://`, so it cannot replace it for generating migrations. `migrate lint` in the standard binary, plus `migrate down`, `migrate test`, pre-migration checks and migration hooks, are Pro features ($9/seat/month after a 30-day trial). Roll forward instead of relying on `down`.

### Cited Findings

**Editions and licensing**
- Two editions: standard CLI (proprietary build, free to use under the Atlas MSA; `atlas login` unlocks Pro) and Community Edition (Apache 2.0, minimal). — [Atlas: Community Edition](https://atlasgo.io/community-edition)
- Pro: 30-day free trial, then a license is required; $9/developer/month, plus usage pricing for CI/CD projects ($59/project in the estimator). Starter is free and includes ORM integration plus migration planning and execution. — [Features](https://atlasgo.io/features), [Pricing](https://atlasgo.io/pricing)

| Capability | Standard binary, free | Community binary | Pro | Source |
|---|---|---|---|---|
| `migrate diff`, `apply`, `status` | yes | yes | yes | [Community page](https://atlasgo.io/community-edition) |
| `ent://` schema URL | yes (ent docs use it with no login step) | **No** | yes | [ent docs](https://entgo.io/docs/versioned-migrations/); [Atlas source, `EntLoader` returns "not supported by the community version"](https://github.com/ariga/atlas/blob/master/cmd/atlas/internal/cmdext/cmdext.go) |
| `external_schema` data source | yes (listed "Open") | **No** (same source file) although the features page says "Open" | yes | [Features](https://atlasgo.io/features), [source](https://github.com/ariga/atlas/blob/master/cmd/atlas/internal/cmdext/cmdext.go) |
| `migrate lint` | **No** since v0.38 (Oct 2025) | **Sources conflict, see below** | yes | [v0.38 post](https://atlasgo.io/blog/2025/10/28/v038-analyzers-pii-and-migration-hooks) |
| `migrate down`, `test`, `checkpoint`, `rebase`, `edit`, `rm`, `push` | treat as Pro/login (see Gaps) | **No** (stub commands) | yes | [Community page](https://atlasgo.io/community-edition), [source](https://github.com/ariga/atlas/blob/master/cmd/atlas/internal/cmdapi/cmdapi.go) |
| Pre-execution checks, migration hooks, custom lock name | No | No | yes | [Apply docs](https://atlasgo.io/versioned/apply) |
| Views, triggers, functions, extensions, sequences, RLS, partitions | No | No | yes | [Features](https://atlasgo.io/features) |
| Tables, columns, indexes, FKs, checks, enum types | yes | yes | yes | [Features](https://atlasgo.io/features) |

- **Conflict on `migrate lint` in Community.** The current docs page marks it unavailable: [Community Edition](https://atlasgo.io/community-edition). But the v0.38 announcement said the old lint engine stays in the Community build: [v0.38 post](https://atlasgo.io/blog/2025/10/28/v038-analyzers-pii-and-migration-hooks). The open-source master branch still has a real `migrate lint` implementation, while `down`, `test`, `rm` etc. are stubs: [cmdapi.go](https://github.com/ariga/atlas/blob/master/cmd/atlas/internal/cmdapi/cmdapi.go). Check with `atlas migrate lint --help` on the installed community binary before documenting it as available.
- The Postgres lock analyzers (PG1xx concurrent index, PG3xx table locks) are mostly marked Pro; the basic destructive (DS), data-dependent (MF) and backward-incompatible (BC) rules are listed as open. — [Analyzers](https://atlasgo.io/lint/analyzers), [Features](https://atlasgo.io/features)

**Install**
- Standard: `curl -sSf https://atlasgo.sh | sh` or `brew install ariga/tap/atlas`; image `arigaio/atlas`. — [Community Edition page](https://atlasgo.io/community-edition)
- Community: `curl -sSf https://atlasgo.sh | sh -s -- --community`; image `arigaio/atlas:latest-community`. — [same](https://atlasgo.io/community-edition)

**Generate**
```bash
atlas migrate diff migration_name \
  --dir "file://ent/migrate/migrations" \
  --to "ent://ent/schema" \
  --dev-url "docker://postgres/15/test?search_path=public"
```
— [ent versioned migrations](https://entgo.io/docs/versioned-migrations/)
- Why a dev database: Atlas replays the migration directory onto it to compute the current state, compares that with `ent/schema`, and writes the difference. ent recommends this replay mode because it needs no connection to production. — [ent](https://entgo.io/docs/versioned-migrations/)
- The `docker://` driver starts a temporary container and cleans it up. `?search_path=public` is for single-schema work; drop it for multi-schema. — [Dev database](https://atlasgo.io/concepts/dev-database)
- Output is `<timestamp>_<name>.sql` plus `atlas.sum`. — [ent](https://entgo.io/docs/versioned-migrations/)
- Fully open-source alternative to `ent://`: enable `--feature sql/versioned-migration` and generate files with a small Go program calling `migrate.NamedDiff`. — [ent, Option 2](https://entgo.io/docs/versioned-migrations/)
- Hand-written SQL (backfills): `atlas migrate new <name> --dir ...`, edit, then `atlas migrate hash --dir ...`. ent recommends keeping data and schema migrations in separate files. — [ent data migrations](https://entgo.io/docs/data-migrations/)

**atlas.sum**
- Holds a checksum per file and one for the directory, so parallel or after-the-fact edits surface as a mismatch or a git conflict. `migrate apply` aborts if the directory and the sum differ. — [Directory integrity](https://atlasgo.io/concepts/migration-directory-integrity), [CLI reference](https://atlasgo.io/cli-reference)
- `atlas migrate validate` checks it; with `--dev-url` it also executes the files to validate the SQL. `atlas migrate hash` recomputes it after an intentional edit. — [CLI reference](https://atlasgo.io/cli-reference)

**atlas.hcl**
- An `env` block holds `url`, `dev`, `src` and `migration { dir }`; select it with `--env`. `getenv("DATABASE_URL")` reads secrets from the environment. — [Project config](https://atlasgo.io/atlas-schema/projects)
- `diff { concurrent_index { add = true  drop = true } }` makes Atlas write `CONCURRENTLY` and tag the file `-- atlas:txmode none`. It is not marked Pro. — [Diff docs](https://atlasgo.io/versioned/diff)
- The automated lock-safe `not_null` diff policy is Pro. — [Lock-safe NOT NULL](https://atlasgo.io/guides/lock-safe-not-null)

**Apply**
- `atlas migrate status --dir ... --url ...` shows current version and pending files. — [ent](https://entgo.io/docs/versioned-migrations/)
- `--dry-run` prints pending SQL without running it. `atlas migrate apply 1` limits the run to one file. — [Apply](https://atlasgo.io/versioned/apply)
- `--tx-mode file` (default): one transaction per file, rolled back on failure, then stop. `all`: one transaction for all files. `none`: no transaction; a retry resumes at the failed statement. Per file: `-- atlas:txmode none`. — [Apply](https://atlasgo.io/versioned/apply)
- History is stored in `atlas_schema_revisions`: in the connected schema if the URL has `search_path`, otherwise in its own schema. Override with `--revisions-schema`. — [Apply](https://atlasgo.io/versioned/apply)
- Atlas takes a Postgres advisory lock; a second run waits up to `--lock-timeout` (10s default). **This is not the Postgres `lock_timeout` setting.** — [Apply](https://atlasgo.io/versioned/apply)
- Files older than the applied version fail by default (`--exec-order linear`). — [Apply](https://atlasgo.io/versioned/apply)

**Baseline an existing database**
- On a non-empty database with no revision table, Atlas refuses to run. Generate an initial migration matching the deployed schema, then run once: `atlas migrate apply --dir ... --url ... --baseline "<version>"`. Atlas marks that version as applied without executing it. — [Apply](https://atlasgo.io/versioned/apply), [ent: upgrading production](https://entgo.io/docs/versioned/upgrade-prod/)
- `--allow-dirty` is the other override, meant for databases with unrelated tables that should not be in a baseline. — [Apply](https://atlasgo.io/versioned/apply)

**Rollback**
- `atlas migrate down` computes a reverse plan from the live state, needs `--dev-url`, supports `--dry-run`, an amount, or `--to-version`, and by default checks that it will not delete data. — [Down](https://atlasgo.io/versioned/down)
- Atlas itself says real environments are "roll-forward" by default: undo a change by generating a new migration. — [Down](https://atlasgo.io/versioned/down)

### Inferences
- Suggested `atlas.hcl` (assembled from the docs, untested):
```hcl
env "prod" {
  src = "ent://ent/schema"
  dev = "docker://postgres/18/dev?search_path=public"   // match server major
  url = getenv("DATABASE_URL")
  migration { dir = "file://ent/migrate/migrations" }
  diff {
    concurrent_index {
      add  = true
      drop = true
    }
  }
}
```
- Everyday loop: edit `ent/schema` -> `go generate ./ent` -> `atlas migrate diff <name> --env prod` -> read the SQL -> `atlas migrate validate --env prod` -> commit SQL and `atlas.sum` together -> back up -> `status` -> `apply --dry-run` -> `apply` -> `status` -> deploy the app.
- Free rollback plan: failed file = the default transaction rolls it back; bad but applied = new forward migration; data damaged = restore the pre-migration backup. Never edit an applied file.
- Without lint, the replacement is a human SQL review (section 3 table) plus `migrate validate --dev-url`. Validation proves that the SQL runs on an empty schema, not that it is safe with real rows.
- With `concurrent_index` on, generated index files run without a transaction, so a failure can leave partial work. For tiny tables, leaving it off is simpler.

### Gaps
- Not run: whether v1.4 standard `migrate diff --to ent://` works with no login, and the exact message `migrate down` gives when logged out. Docs list `down` as absent from Community and describe login as unlocking Pro; they do not put a "Pro" badge on the `down` page itself.
- The docs pages consulted show no `docker://postgres/19` example; Atlas support for PG 19 was not confirmed.

## 2. Reaching a private-IP database to run migrations

### Takeaway
For one person, the simplest safe route is the laptop through IAP, using an SSH port-forward so 5432 is never opened to anything new. A Cloud Run job with Direct VPC egress is the better upgrade once deploys are automated. Do not migrate at app startup.

### Cited Findings
- IAP TCP forwarding works for VMs with no external IP. It needs an ingress rule from `35.235.240.0/20` on the target port, and the `roles/iap.tunnelResourceAccessor` role. — [IAP TCP forwarding](https://docs.cloud.google.com/iap/docs/using-tcp-forwarding)
- Direct tunnel: `gcloud compute start-iap-tunnel INSTANCE_NAME 5432 --local-host-port=localhost:LOCAL_PORT --zone=ZONE`. The local port is reachable only from the laptop. SSH through IAP uses `--tunnel-through-iap`. — [same](https://docs.cloud.google.com/iap/docs/using-tcp-forwarding)
- Limits: sessions drop after one hour of inactivity, and IAP is not intended for bulk transfer and may be rate-limited. — [same](https://docs.cloud.google.com/iap/docs/using-tcp-forwarding)
- The default `default-allow-ssh` rule lets any address reach SSH; Google suggests disabling it if you want IAP-only access. — [same](https://docs.cloud.google.com/iap/docs/using-tcp-forwarding)
- Cloud Run job on the VPC: `gcloud run jobs create JOB --image=IMAGE --network=NETWORK --subnet=SUBNET --network-tags=TAGS --vpc-egress=private-ranges-only --region=REGION`. The subnet must be /26 or larger. Job IPs are ephemeral. — [Direct VPC egress](https://docs.cloud.google.com/run/docs/configuring/vpc-direct-vpc)
- Connection setup can be delayed a minute or more at startup with Direct VPC egress. — [same](https://docs.cloud.google.com/run/docs/configuring/vpc-direct-vpc)
- Jobs retry failed tasks 3 times by default (`--max-retries`, 0-10) and time out after 10 minutes. — [Create jobs](https://docs.cloud.google.com/run/docs/create-jobs)
- Instance-billed Cloud Run includes 240,000 vCPU-seconds and 450,000 GiB-seconds free per month, aggregated per billing account. — [Cloud Run pricing](https://cloud.google.com/run/pricing)
- Migration image: `FROM arigaio/atlas:latest` + `COPY migrations /migrations`. — [Atlas image guide](https://atlasgo.io/guides/deploying/image)
- Google's example runs migrations with `gcloud run jobs execute ... --wait`. To migrate first you must split the steps: build, run job, deploy service. — [Google Cloud blog](https://cloud.google.com/blog/topics/developers-practitioners/running-database-migrations-cloud-run-jobs)
- Atlas advises against boot-time migrations: replicas race, a failure becomes a crash loop, and the tool ends up in the runtime image. Use a discrete pipeline step before the app version change, halt on failure, one runner at a time. — [Deploying migrations](https://atlasgo.io/guides/deploying/intro)
- ent's auto-migration is `client.Schema.Create(ctx)` in app initialization; that is the call to remove. — [ent auto migration](https://entgo.io/docs/migrate/)

### Inferences
| Route | For | Against |
|---|---|---|
| **Laptop + IAP SSH forward** (recommended) | no new firewall port, no image, human reads the dry-run | depends on laptop; not automated |
| Laptop + `start-iap-tunnel` to 5432 | no SSH login needed | needs an IAP firewall rule on 5432 and `pg_hba.conf` to accept 35.235.240.0/20 |
| Cloud Run job | repeatable, same network path as the app | image build, secret handling, first-connection delay |
| On the VM | no tunnel | copies SQL and a tool onto a 1 GB machine; `docker://` dev DB should not run there |

- SSH forward (assembled, untested): `gcloud compute ssh VM --zone=ZONE --tunnel-through-iap -- -N -L 15432:localhost:5432`, then `DATABASE_URL="postgres://migrator:PASS@localhost:15432/appdb?search_path=public&sslmode=disable"`. Postgres sees a loopback connection. `sslmode=disable` is tolerable only because SSH encrypts the hop.
- Only `diff`, `validate --dev-url`, `lint` and `down` need Docker; `status` and `apply` do not, so they can run anywhere.
- For a job, set `--max-retries=0` so a failed migration is looked at rather than repeated, and pin the image tag instead of `latest`. The `arigaio/atlas:latest-community` image is enough for `apply`.

### Gaps
- No Google page found stating IAP TCP forwarding is free; the [IAP pricing page](https://cloud.google.com/iap/pricing) only says IAP includes no-charge features. Expect about $0, unconfirmed.

## 3. Safe migration practice on Postgres

### Takeaway
Most small changes are instant, but even a fast `ALTER TABLE` can freeze the app if it waits behind a long query. Set `lock_timeout`, use expand/contract, and split risky changes into steps. At hobby size, scans take moments; the habits that always matter are backup, `lock_timeout`, and additive-first ordering.

### Cited Findings

**Locks**
- `ALTER TABLE` takes `ACCESS EXCLUSIVE` unless noted otherwise. — [ALTER TABLE](https://www.postgresql.org/docs/current/sql-altertable.html)
- A waiting `ALTER TABLE` makes every later query on that table queue behind it, including plain `SELECT`. Timeouts under 2 seconds are common; Postgres does not retry for you. — [Xata](https://xata.io/blog/migrations-and-exclusive-locks)
- `lock_timeout` defaults to 0 (off). Setting it in `postgresql.conf` is not recommended because it affects all sessions. — [Client settings](https://www.postgresql.org/docs/current/runtime-config-client.html)
- Doctolib's tool defaults to 5-second lock and statement timeouts for DDL, and disables both for concurrent index operations. — [safe-pg-migrations](https://github.com/doctolib/safe-pg-migrations)

**What is cheap and what is not** (all from [ALTER TABLE](https://www.postgresql.org/docs/current/sql-altertable.html) unless linked)

| Change | Cost | Safer form |
|---|---|---|
| Add nullable column, or with a constant/non-volatile default | no rewrite, fast | as is |
| Add column with volatile default (`clock_timestamp()`), stored generated, identity | **rewrites table and indexes** | add nullable, backfill, then set default |
| Change column type | **normally rewrites**; not if binary coercible (text <-> varchar) | new column, copy, switch |
| `SET NOT NULL` | full scan under the strong lock, unless a valid CHECK proves no NULLs | see SQL below |
| Add CHECK / FK / NOT NULL | full scan | `NOT VALID`, then `VALIDATE CONSTRAINT` |
| `VALIDATE CONSTRAINT` | scan, but only `SHARE UPDATE EXCLUSIVE`, so writes continue | as is |
| `CREATE INDEX` | blocks writes, not reads ([docs](https://www.postgresql.org/docs/current/sql-createindex.html)) | `CONCURRENTLY` |

- Rewriting forms are not MVCC-safe: transactions with an older snapshot see the table as empty. — [ALTER TABLE](https://www.postgresql.org/docs/current/sql-altertable.html)
- `NOT VALID` still enforces the rule for new and updated rows. It is allowed for foreign-key, CHECK and not-null constraints. — [same](https://www.postgresql.org/docs/current/sql-altertable.html). Not-null support is new in Postgres 18. — [Bytebase](https://www.bytebase.com/blog/postgres-schema-migration-without-downtime/)
- `CREATE INDEX CONCURRENTLY` cannot run in a transaction block. On failure it leaves an INVALID index that still adds write cost (and a unique one may still enforce uniqueness). — [CREATE INDEX](https://www.postgresql.org/docs/current/sql-createindex.html)
- `ALTER TYPE ... ADD VALUE` may run in a transaction, but the new value cannot be used until commit. — [ALTER TYPE](https://www.postgresql.org/docs/current/sql-altertype.html)
- Native Postgres enums through ent's Atlas guide are marked a Pro feature. — [ent enum types](https://entgo.io/docs/migration/enum-types)

**Roles**
- `ALTER DEFAULT PRIVILEGES` affects only objects created **later**, by the named `FOR ROLE` (or the current role). — [docs](https://www.postgresql.org/docs/current/sql-alterdefaultprivileges.html)

**Order**
- Run migrations before the app version change, and stop the release if they fail. — [Atlas](https://atlasgo.io/guides/deploying/intro)

### Inferences
- **Expand/contract**: (1) expand: add the new nullable column/table; (2) deploy code that writes both and tolerates either; (3) backfill; (4) deploy code that reads only the new one; (5) contract: drop the old one in a later release. Additive changes go before the app; destructive ones after no running revision uses the object. This also keeps a Cloud Run rollback to the previous revision safe. ent note: ent queries name their columns, so remove the field from `ent/schema` and deploy before dropping the column.
- A rename is a drop plus an add to old code, so treat it as expand/contract. Also check generated SQL for renames, which a diff tool can express as a drop and add that loses data.
- NOT NULL, working on all supported versions. Use **separate migration files**, because Atlas wraps each file in one transaction and the first lock would otherwise be held through validation:
```sql
-- file 1 (after the backfill)
ALTER TABLE items ADD CONSTRAINT items_name_nn CHECK (name IS NOT NULL) NOT VALID;
-- file 2
ALTER TABLE items VALIDATE CONSTRAINT items_name_nn;
-- file 3 (scan skipped because the CHECK proves it)
ALTER TABLE items ALTER COLUMN name SET NOT NULL;
-- file 4: must be a later command; the docs say the CHECK must not be dropped in the same command
ALTER TABLE items DROP CONSTRAINT items_name_nn;
```
  On 18+: `ADD CONSTRAINT items_name_nn NOT NULL name NOT VALID;`, then `VALIDATE CONSTRAINT`. Hand-written helper constraints that ent does not know about may show up in the next `migrate diff`; finish the sequence before generating another migration.
- Concurrent index file:
```sql
-- atlas:txmode none
SET lock_timeout = 0;
CREATE INDEX CONCURRENTLY items_owner_idx ON items (owner_id);
```
  On failure: `DROP INDEX CONCURRENTLY items_owner_idx;` then rerun. Find leftovers: `SELECT indexrelid::regclass FROM pg_index WHERE NOT indisvalid;`
- Put an enum `ADD VALUE` in its own file, before any file that uses the value.
- Role setup (run as superuser; untested). The role-level timeout replaces Atlas's Pro-only hook:
```sql
CREATE ROLE migrator LOGIN PASSWORD '...';
CREATE ROLE app LOGIN PASSWORD '...';
GRANT CONNECT ON DATABASE appdb TO migrator, app;
GRANT USAGE, CREATE ON SCHEMA public TO migrator;
GRANT USAGE ON SCHEMA public TO app;
ALTER ROLE migrator SET lock_timeout = '2s';
ALTER DEFAULT PRIVILEGES FOR ROLE migrator IN SCHEMA public
  GRANT SELECT, INSERT, UPDATE, DELETE ON TABLES TO app;
ALTER DEFAULT PRIVILEGES FOR ROLE migrator IN SCHEMA public
  GRANT USAGE, SELECT ON SEQUENCES TO app;
```
  Existing tables also need a one-off `GRANT ... ON ALL TABLES/SEQUENCES IN SCHEMA public`, and must be **owned** by `migrator` for it to alter them. With `search_path=public`, the defaults also give `app` write access to `atlas_schema_revisions`; revoke it after the first apply.
- Why a separate role: the internet-facing service cannot drop or alter tables even if compromised.
- Take a `pg_dump -Fc` immediately before each production apply: DDL rollback covers a failed file, not a successful wrong one.

### Gaps
- The expand/contract text is synthesis of common practice, not one authoritative source.
- ent's handling of hand-added constraints during `migrate diff` was not tested.

## 4. Moving the whole database to another host

### Takeaway
For a small single-user database: stop writes, `pg_dump -Fc`, `pg_restore`, verify, switch the connection string, keep the old VM for a while. Minutes of downtime, no extra infrastructure, and it works across versions. Logical replication and DMS solve a downtime problem this workload does not have. Cloud SQL ends the $0 target.

### Cited Findings

**pg_dump / pg_restore**
- `pg_dump` takes a consistent export while the database is in use and does not block readers or writers. — [pg_dump](https://www.postgresql.org/docs/current/app-pgdump.html)
- Custom (`-Fc`) and directory (`-Fd`) formats are compressed and allow selective and parallel restore. Parallel **dump** (`-j`) needs `-Fd`; parallel **restore** works with both. — [pg_dump](https://www.postgresql.org/docs/current/app-pgdump.html)
- `pg_dump` refuses a server newer than its own major version; output loads into newer servers but is not guaranteed on older ones. — [same](https://www.postgresql.org/docs/current/app-pgdump.html)
- It covers one database. Roles and tablespaces come from `pg_dumpall --globals-only`, which normally needs a superuser. "Role already exists" for the bootstrap superuser is harmless. — [pg_dumpall](https://www.postgresql.org/docs/current/app-pg-dumpall.html)
- `--no-owner`: all objects become owned by the connecting user; without it the restore needs a superuser or the same owner. — [pg_restore](https://www.postgresql.org/docs/current/app-pgrestore.html)
- `--single-transaction` makes the restore all-or-nothing and implies `--exit-on-error`; it cannot be combined with `--create` or `-j`. — [same](https://www.postgresql.org/docs/current/app-pgrestore.html)
- A dump runs code chosen by the source superuser on the destination; only restore dumps you trust. — [same](https://www.postgresql.org/docs/current/app-pgrestore.html)
- Running ANALYZE after bulk loading is strongly recommended; even dumps with statistics may omit some. — [Populating a database](https://www.postgresql.org/docs/current/populate.html), [pg_dump](https://www.postgresql.org/docs/current/app-pgdump.html)
- Going to PG 19 from older: dumps made by a pre-19 `pg_dump` with `standard_conforming_strings = off` will not load correctly; use the v19 tools. — [PG 19 notes](https://www.postgresql.org/docs/19/release-19.html)

**Disk snapshot / machine image**
- A machine image captures configuration, metadata, permissions and all disks, but not memory, VM name or IP. Consistency is crash-level, not application-level. — [Machine images](https://docs.cloud.google.com/compute/docs/machine-images)
- Pausing the application so pending writes flush gives an application-consistent snapshot. — [Snapshot best practices](https://docs.cloud.google.com/compute/docs/disks/snapshot-best-practices)
- Machine images are billed by stored size. — [Machine images](https://docs.cloud.google.com/compute/docs/machine-images)
- An OS library change can alter collation order and corrupt indexes; affected objects must be rebuilt. This matters when moving raw files, not for dump/restore. — [ALTER COLLATION](https://www.postgresql.org/docs/current/sql-altercollation.html)

**Logical replication**
- DDL is not replicated (copy the schema with `pg_dump --schema-only`), ongoing sequence changes are not replicated, large objects are not replicated. — [Restrictions](https://www.postgresql.org/docs/current/logical-replication-restrictions.html)
- PG 19 adds `ALTER SUBSCRIPTION ... REFRESH SEQUENCES`; the publisher must be 19 or later. On older sources, set sequences by hand. — [ALTER SUBSCRIPTION](https://www.postgresql.org/docs/current/sql-altersubscription.html)
- The replication role needs `REPLICATION` plus `SELECT` on the tables; creating a subscription needs `pg_create_subscription` and `CREATE` on the database. — [Security](https://www.postgresql.org/docs/current/logical-replication-security.html)

**Cloud SQL and DMS**
- Dump with `--no-owner` and, if needed, `--no-acl`; remove statements for unsupported extensions and for `plpgsql`. Google's recipe builds a filtered list: `pg_restore --list db.dmp | sed -E 's/(.* EXTENSION )/; \1/g' > db.toc`, then `pg_restore --use-list=db.toc`. — [Cloud SQL import](https://docs.cloud.google.com/sql/docs/postgres/import-export/import-export-dmp)
- Cloud SQL default major version is 18; 19 is in Preview. — [Versions](https://docs.cloud.google.com/sql/docs/postgres/db-versions)
- Smallest instance, `db-f1-micro`: $0.0105/hour, 0.6 GB RAM, no SLA. — [Cloud SQL pricing](https://cloud.google.com/sql/pricing)
- DMS has no additional charge for homogeneous moves to Cloud SQL. — [DMS pricing](https://cloud.google.com/database-migration/pricing)
- DMS needs `pglogical` in `shared_preload_libraries`, `wal_level = logical` and primary keys; tables without one get only the snapshot and later INSERTs. — [Configure source](https://docs.cloud.google.com/database-migration/docs/postgres/configure-source-database)
- DMS does not migrate login credentials and roles, large objects, or materialized-view data. — [Limitations](https://docs.cloud.google.com/database-migration/docs/postgres/known-limitations)

**Cost of running two VMs**
- The e2-micro free tier is measured in hours, pooled across all eligible e2-micro VMs, and covers 30 GB-months of standard disk. — [Google Cloud free tier](https://docs.cloud.google.com/free/docs/free-cloud-features)

### Inferences
| Method | Downtime | Fit |
|---|---|---|
| **dump/restore** | minutes | best default; any host or version upward |
| Machine image / snapshot | VM stop to start | good for the same Postgres in another zone or region; stop Postgres first |
| Logical replication | seconds | overkill here |
| DMS | seconds | only for a large or busy move to Cloud SQL |

- db-f1-micro is about $7.70/month (0.0105 x 730 h) before storage.
- Two e2-micros running together use up the free hours twice as fast, so an overlap of a few days costs a little. Stop the old VM but keep its disk; the disk still counts towards the 30 GB.

**Guide (assembled from the docs; untested). Rehearse steps 2-6 first without stopping the app.**
1. Prepare the target: same or newer major version, required extensions, `pg_hba.conf`, firewall. *Why: an older target may reject the dump.*
2. Roles: `pg_dumpall --globals-only > globals.sql`, review, load with `psql -f globals.sql postgres`. *Why: pg_dump omits roles, so grants would fail.* For Cloud SQL create the users by hand.
3. Stop writes: remove traffic from the app, then on the old host `ALTER DATABASE appdb SET default_transaction_read_only = on;` and end remaining sessions. *Why: anything written after the dump starts is lost.* This is a guard, not a hard block: a session can override it.
4. Dump, using the target version's tools: `pg_dump -Fc -d appdb -f appdb.dump`; check with `pg_restore --list appdb.dump`. *Why: proves the archive is readable before you depend on it.*
5. Restore: `createdb appdb`, then `pg_restore -d appdb --single-transaction appdb.dump`. Add `--no-owner --no-acl --role=<owner>` when roles differ, then re-grant. On 1 GB RAM skip `-j`. *Why: all-or-nothing avoids a half-loaded database.*
6. `vacuumdb --analyze-only -d appdb`. *Why: without statistics the planner guesses.*
7. Verify (below). 8. Put the new address in the app's secret and deploy a new revision. 9. Smoke-test one read and one write. 10. Set up backups on the new host and take one **before** deleting anything.

**Verify**
```sql
SELECT count(*) FROM each_table;                     -- exact, both sides (not pg_stat estimates)
SELECT schemaname, sequencename, last_value FROM pg_sequences;
SELECT extname, extversion FROM pg_extension;
SELECT indexrelid::regclass FROM pg_index WHERE NOT indisvalid;   -- expect none
```
- Also compare `pg_dump --schema-only` from both sides, and run `atlas migrate status` on the new host: the dump carries `atlas_schema_revisions`, so it should report the same version.
- Fix a lagging sequence: `SELECT setval(pg_get_serial_sequence('items','id'), (SELECT max(id) FROM items));` ([setval](https://www.postgresql.org/docs/current/functions-sequence.html)). Symptom: duplicate-key errors on insert.

**Rollback**: before new writes reach the new host, point the secret back and lift the old host's read-only setting (`ALTER DATABASE appdb RESET default_transaction_read_only;`, run while connected to the `postgres` database, since sessions in `appdb` are read-only). After new writes, going back means a dump in the other direction or losing them. Keep the old disk 1-2 weeks.

- IAP is not meant for bulk transfer, but a small dump is fine; for anything large, copy VM to VM over the VPC or through a bucket.
- Local to VM is the same guide with the laptop as source. `read-only` in step 3 travels with a dump only if `--create` is used, so the recipe above does not copy it.

### Gaps
- No timings were measured on an e2-micro.
- PG 19 support in DMS was not confirmed.
- The `cloudsqlsuperuser` permissions needed for `--role` restores on Cloud SQL were not tested.
