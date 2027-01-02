# 3. Migrate the schema, or move the whole database

Part of [Postgres on e2 micro operations](../Postgres%20on%20e2%20micro%20operations.md). Needs [1. Setup](1-setup.md) and [4. Backup](4-backup.md).

"Migration" means two different things, so this doc has two parts:

- **Part A: schema migrations.** Changing tables and columns as the app grows. You will do this often.
- **Part B: moving the database** to another VM or host. You may never need it, except for an operating system upgrade.

Nothing in this doc has been run on a VM. `atlas migrate diff`, `validate`, `apply` and `status` were run on a local Postgres 18.7, but not with the `docker://` dev database used here. The other commands come from the Atlas and ent docs; the role permissions, the restore commands and the row-count query were tested on a local Postgres 14.5.

---

# Part A: Schema migrations with ent and Atlas

## Overview

You describe your tables in Go (ent). Atlas compares that description with your existing migration files and writes a new SQL file containing the difference. You read the SQL, commit it, take a backup and apply it through an SSH tunnel. Atlas records what it has applied in a table called `atlas_schema_revisions`, so each file runs once. If a change turns out to be wrong, you write another migration that fixes it: you **roll forward**, not back.

### Free and paid Atlas features

| Use | Status |
|---|---|
| `migrate diff`, `apply`, `status`, `validate`, `hash`, `new` with the **standard** binary | Free. `diff`, `validate`, `apply` and `status` worked without logging in when tested with Atlas 1.4.0 |
| `migrate lint` with the standard binary | **Paid** (Pro) [since v0.38](https://atlasgo.io/blog/2025/10/28/v038-analyzers-pii-and-migration-hooks). ent's docs still show it |
| `migrate down`, `migrate test`, pre-migration checks, hooks | Treat as **paid**. The docs do not plainly label `down`, and this was not tested |
| Views, triggers, functions, extensions, row-level security | **Paid**. Write these by hand as SQL if you need them |

There is also an open-source "Community" binary. **Do not use it here:** its source code says [`ent://` is not supported](https://github.com/ariga/atlas/blob/master/cmd/atlas/internal/cmdext/cmdext.go). Atlas's own pages disagree on whether it includes `migrate lint`: the [edition page](https://atlasgo.io/community-edition) says no, while the v0.38 announcement and the source say yes. This guide needs neither `lint` nor `down`.

## Prerequisites

- Go and [Docker](https://docs.docker.com/get-started/get-docker/) on your laptop. Atlas uses a throwaway Postgres container.
- The `app_owner` password from [setup step 10](1-setup.md#10-create-the-database-and-roles-vm).

**Laptop variables**

```bash
setopt interactivecomments 2>/dev/null || true
export PROJECT_ID=your-project-id
export REGION=us-central1
export ZONE=us-central1-a
export VM=pg-vm
export SERVICE=backend
export BUCKET="${PROJECT_ID}-pg-backups"
gcloud config set project "$PROJECT_ID"
```

## One-time setup (Laptop)

### 1. Install Atlas

```bash
brew install ariga/tap/atlas
atlas version
```

**Why:** This is the standard binary, the one that can read ent schemas.

### 2. Create `backend/atlas.hcl`

```hcl
# Used to write and check migrations. Never touches the real database.
env "local" {
  src = "ent://db_models/schema"
  dev = "docker://postgres/18/dev?search_path=public"
  migration {
    dir = "file://migrations"
  }
}

# Used to apply migrations, through the SSH tunnel.
env "prod" {
  url = getenv("DATABASE_URL")
  migration {
    dir = "file://migrations"
  }
}
```

**Why:** Two environments mean that writing a migration can never touch production by accident. The `18` must match your server's major version.

The paths assume ent schemas in `backend/db_models/schema`, generated code in `backend/db_models` and migrations in `backend/migrations`, based on the backend README. ent's own default is `ent/schema`. If your layout differs, change the two paths. Run every `atlas` and `go` command below from `backend/`.

## Steps for every schema change

### 1. Edit the ent schema and regenerate the code

```bash
go generate ./db_models
```

**Why:** The Go code and the migration must come from the same description. This needs the `generate.go` file that ent creates, pointing at `./schema`.

### 2. Write the migration

```bash
atlas migrate diff add_shopping_list --env local
```

**Why:** Atlas replays the old files in a temporary container, compares the result with ent and writes only the difference.

**Check:** there is a new `migrations/<timestamp>_add_shopping_list.sql`, and `migrations/atlas.sum` has changed.

### 3. Read the SQL

**Why:** Without paid linting, you are the safety check. Look for:

| If you see | Then |
|---|---|
| `DROP COLUMN` plus `ADD COLUMN` where you meant to rename | **Stop: this loses data.** Edit the file to use `RENAME COLUMN`, and mind the order in [Changes that need more than one step](#changes-that-need-more-than-one-step) |
| `DROP TABLE` or `DROP COLUMN` | Deploy code that no longer uses it first; drop it in a later release |
| `ADD COLUMN ... NOT NULL` with no default | This fails if the table has rows. Use the several-step way below |
| `ALTER COLUMN ... TYPE` | Usually rewrites the whole table while locking it. Fine when small |
| `ADD COLUMN` that is nullable or has a constant default | Fast and safe |

If you edit the file, run `atlas migrate hash --env local` afterwards.

### 4. Check it and commit it

```bash
atlas migrate validate --env local
git add db_models migrations atlas.hcl   # add gen/ and protos/ too if you changed the RPCs
git commit -m "Add shopping list tables"
```

**Why:** This runs every migration on an empty container and checks that `atlas.sum` matches. It proves that the SQL is valid, not that it is safe with your real rows. Always commit `atlas.sum` with the SQL.

### 5. Take a backup (VM)

```bash
sudo systemctl start pg-backup.service && echo "backup OK"
```

**Why:** A migration that succeeds but does the wrong thing can only be undone from a backup. Continue only if it prints `backup OK`.

### 6. Open the tunnel (Laptop, second terminal)

```bash
gcloud compute ssh "$VM" --zone="$ZONE" --tunnel-through-iap -- -N -L 15432:127.0.0.1:5432
```

**Why:** The database has no public address. This uses the SSH access that you already have and opens no new port. Leave it running.

### 7. Preview, then apply

```bash
# Paste the app_owner password, then press Enter
read -rs PW && export DATABASE_URL="postgres://app_owner:${PW}@127.0.0.1:15432/appdb?search_path=public&sslmode=disable" ; unset PW

atlas migrate status --env prod
atlas migrate apply  --env prod --dry-run
atlas migrate apply  --env prod
atlas migrate status --env prod
```

**Why:** `status` shows what is waiting and `--dry-run` prints the exact SQL. Each file runs in one transaction, so a failing file undoes itself. `sslmode=disable` is acceptable only because SSH encrypts the connection. The simple password from `openssl rand -hex` needs no escaping in the URL.

**Check:** the last `status` reports nothing pending.

### 8. First time only: protect Atlas's own table

```bash
psql "$DATABASE_URL" -c "REVOKE ALL ON atlas_schema_revisions FROM app_rw"
```

**Why:** The default privileges from setup give `app_rw` write access to every new table, including this one. The backend has no reason to touch migration history.

**Check:** the permissions work as designed. The first line shows `t` and the second `f`. Use one of your own table names.

```bash
psql "$DATABASE_URL" -Atc "select has_table_privilege('app_rw', 'users', 'INSERT')" \
  -c "select has_table_privilege('app_rw', 'atlas_schema_revisions', 'INSERT')"
```

### 9. Deploy the app, then close up

Deploy as in [the Go guide, step 11](../Postgres%20from%20Go%20gRPC%20backend.md#11-build-and-deploy) and load the app. Then run `unset DATABASE_URL` and stop the tunnel with Ctrl+C.

**Why:** [Migrate first, then deploy](https://atlasgo.io/guides/deploying/intro): the new code needs the new tables. Do not run migrations when the app starts, because several instances would race and a failure would become a crash loop.

## Changes that need more than one step

While you deploy, old and new code run side by side. So **add first, remove last**:

1. Add the new column or table, allowing NULL.
2. Deploy code that writes both the old and the new.
3. Copy the existing data across.
4. Deploy code that uses only the new.
5. Drop the old column in a later release.

For a single-user app you can instead accept a minute of downtime: stop the backend (`gcloud run services update "$SERVICE" --region="$REGION" --scaling=0`), migrate, deploy, then set `--scaling=auto`.

**To copy data or write SQL by hand,** create an empty file, edit it, then update the checksum:

```bash
atlas migrate new backfill_item_names --env local
atlas migrate hash --env local
```

**To make an existing column required,** first fill in the missing values:

```sql
UPDATE items SET name = 'Untitled' WHERE name IS NULL;
```

Then remove `.Optional()` in ent and generate the migration as usual. Setting `NOT NULL` scans the table under a lock, which takes moments at this size.

**Enums:** by default ent stores them as [plain strings](https://entgo.io/docs/migration/enum-types), so adding a value needs only new code. ent's guide to native Postgres enums relies on a paid Atlas feature; you do not need it.

## Troubleshooting and rollback

| Problem | What to do |
|---|---|
| `canceling statement due to lock timeout` | Something is using the table. The 2-second limit from setup stopped the migration from blocking the app. See [stuck sessions](2-maintenance.md#something-is-stuck), then apply again |
| A file failed | Its changes were undone. If it was never applied anywhere, fix the file, run `atlas migrate hash --env local` and apply again |
| It applied, but it was wrong | Write a **new** migration that corrects it. Never edit a file that has been applied |
| Data was lost | [Restore the backup](4-backup.md#restore-for-real) from step 5, or only [the rows you need](4-backup.md#get-back-a-few-rows-or-one-table) |
| Checksum mismatch | Somebody edited a file, or two branches both added one. Review it, then run `atlas migrate hash --env local` |
| "Connected database is not clean" | The database has tables but no Atlas history. Generate a migration that matches it, then run `atlas migrate apply --env prod --baseline "<version>"` once |
| `permission denied for table` in the app | The table was not created by `app_owner`. As `postgres`, run `ALTER TABLE x OWNER TO app_owner;` and grant `app_rw` its rights |
| `INVALID` index after `CREATE INDEX CONCURRENTLY` | `DROP INDEX CONCURRENTLY name;`, then create it again. Atlas does not use `CONCURRENTLY` unless you configure it, and small tables do not need it |

## Later: automating it

Once deploys are automated, a [Cloud Run job](https://docs.cloud.google.com/run/docs/create-jobs) on `run-subnet` can run `atlas migrate apply` before each deploy. It needs its own `pg_hba.conf` line and a secret for `app_owner`. Set `--max-retries=0` so that a failure is looked at, not repeated.

---

# Part B: Move the whole database to another VM

## Overview

Stop the app, take a final backup, restore it on the new server, compare, then point the app at the new address. Expect minutes of downtime for a small database. Keep the old VM untouched until you are sure: it is your way back.

The steps build a second VM, `pg-vm-2` at `10.10.0.11`, in the same network. Use them for a new Debian release, a rebuild or a move to another zone.

**Cost:** two VMs share one free allowance, so the extra one costs about $0.24 a day with both running, by [VM](https://cloud.google.com/products/compute/pricing/general-purpose) and [disk](https://cloud.google.com/compute/disks-image-pricing) list prices. With the old VM stopped, its disks cost about $0.04 a day.

## Steps

### 1. Build the new VM (Laptop)

```bash
gcloud compute addresses create pg-internal-ip-2 --region="$REGION" \
  --subnet=db-subnet --addresses=10.10.0.11

gcloud compute instances create pg-vm-2 --zone="$ZONE" --machine-type=e2-micro \
  --image-family=debian-13 --image-project=debian-cloud \
  --boot-disk-size=10GB --boot-disk-type=pd-standard \
  --create-disk=name=pg-data-2,size=20GB,type=pd-standard,device-name=pg-data,auto-delete=no \
  --subnet=db-subnet --private-network-ip=10.10.0.11 \
  --no-address --stack-type=IPV4_IPV6 --ipv6-network-tier=PREMIUM \
  --service-account="pg-vm@${PROJECT_ID}.iam.gserviceaccount.com" --scopes=cloud-platform \
  --shielded-secure-boot --shielded-vtpm --shielded-integrity-monitoring \
  --metadata=enable-oslogin=TRUE --tags=postgres --deletion-protection
```

Log in to `pg-vm-2` and follow [Setup](1-setup.md) steps 5 to 9 and 11, and [Maintenance](2-maintenance.md) one-time step 1. **Skip setup step 10:** the roles and the database arrive with the backup.

**Why:** The new server must run the same or a newer Postgres major version. The `device-name` stays `pg-data` so that the setup commands work unchanged.

### 2. Rehearse

Do steps 4 to 6 once with last night's backup, while the app keeps running on the old VM.

**Why:** You find the problems and learn how long it takes, without any downtime.

### 3. Stop the app and take the final backup

```bash
# Laptop
gcloud run services update "$SERVICE" --region="$REGION" --scaling=0
```

```bash
# OLD VM: the first command should list nobody except you
sudo -u postgres psql -c "select usename, client_addr, state from pg_stat_activity where backend_type = 'client backend'"
sudo systemctl disable --now pg-backup.timer
sudo systemctl start pg-backup.service && echo "backup OK"
```

**Why:** Anything written after the dump starts would be lost. Turning off the old timer stops two servers from writing to the same bucket.

### 4. Copy the backup across (Laptop)

```bash
gcloud storage ls "gs://${BUCKET}/daily-appdb-*"
export TS=20270101T091500Z            # the newest timestamp
mkdir -p ~/pg-restore && cd ~/pg-restore
gcloud storage cp "gs://${BUCKET}/daily-*-${TS}.*" .
gcloud compute scp daily-*-"${TS}".* pg-vm-2: --zone="$ZONE" --tunnel-through-iap
```

**Why:** The VMs cannot read the bucket by design, so your laptop carries the file.

### 5. Restore on the NEW VM

> **Destructive:** this replaces `appdb` on the machine where you run it. Run `hostname` first; it must say `pg-vm-2`.

```bash
hostname
export TS=20270101T091500Z            # the same value
sudo install -d -o postgres -g postgres -m 700 /var/lib/pg-restore
sudo install -o postgres -g postgres -m 600 ~/daily-*-"${TS}".* /var/lib/pg-restore/
cd /
sudo -u postgres psql -X -d postgres -f "/var/lib/pg-restore/daily-globals-${TS}.sql"
sudo -u postgres pg_restore -d postgres --clean --if-exists --create --exit-on-error \
  "/var/lib/pg-restore/daily-appdb-${TS}.dump"
sudo -u postgres vacuumdb -d appdb --analyze-only
```

**Why:** Roles first, because the dump grants rights to them; passwords come along, so the app's secret stays the same. An error that a role already exists is harmless, for example `postgres`, or all of them after a rehearsal.

### 6. Compare old and new (both VMs)

```bash
sudo -u postgres psql -X -d appdb <<'SQL'
SELECT table_name,
       (xpath('/row/c/text()', query_to_xml(format('SELECT count(*) AS c FROM %I.%I',
         table_schema, table_name), false, true, '')))[1]::text::bigint AS row_count
FROM information_schema.tables
WHERE table_schema = 'public' AND table_type = 'BASE TABLE'
ORDER BY table_name;
SELECT schemaname, sequencename, last_value FROM pg_sequences ORDER BY 1, 2;
SQL
```

**Why:** Both outputs must match exactly, apart from changes made during a rehearsal. The Atlas history moves too, so `atlas migrate status` should report the same version.

### 7. Point the app at the new server (Laptop)

**If the app uses `verify-full`, as in the Go guide,** the commands below are not enough, because the certificate names the old address. First follow the [certificate step](../Postgres%20from%20Go%20gRPC%20backend.md#certificate-once) on `pg-vm-2` with `IP:10.10.0.11`, copying the new file from `pg-vm-2`. Then redeploy with the new file and `DB_HOST=10.10.0.11`, and set `--scaling=auto`.

Otherwise:

```bash
gcloud run services update "$SERVICE" --region="$REGION" --update-env-vars=DB_HOST=10.10.0.11
gcloud run services update "$SERVICE" --region="$REGION" --scaling=auto
```

**Why:** The firewall rule, password and database name are unchanged; only the address differs. Test one read and one write in the app.

### 8. Set up backups and monitoring on the new VM

Do [Backup](4-backup.md) steps 4 to 6 and [Maintenance](2-maintenance.md) one-time steps 2 to 6 on `pg-vm-2`. Reuse the same ping URLs.

**Why:** The new server is unprotected until its first backup succeeds.

### 9. Retire the old VM after one to two weeks (Laptop)

Stop it straight away with `gcloud compute instances stop pg-vm --zone="$ZONE"`. Delete it later.

> **Destructive and permanent.** Check the names twice, and check that a recent backup from `pg-vm-2` has passed a restore drill.

```bash
gcloud compute instances update pg-vm --zone="$ZONE" --no-deletion-protection
gcloud compute instances delete pg-vm --zone="$ZONE"
gcloud compute disks delete pg-data --zone="$ZONE"
gcloud compute addresses delete pg-internal-ip --region="$REGION"
```

**Why:** Until then, the old disks count against your 30 free GB. From now on, read `pg-vm-2`, `pg-data-2` and `10.10.0.11` wherever these docs use the old names.

## Rollback

**Before the app has written to the new server:** set `DB_HOST` back to `10.10.0.10` (with `verify-full`, send traffic back to the previous Cloud Run revision instead, because it contains the old certificate), set `--scaling=auto`, and re-enable the old timer with `sudo systemctl enable --now pg-backup.timer`. Nothing is lost.

**After it has written:** the old copy is out of date. Either fix the new server, or repeat this process in the other direction.

## Other destinations

- **Another provider or your laptop:** the same dump and restore works. You need another safe network route from Cloud Run.
- **Cloud SQL** (Google's managed Postgres) ends the $0 target: its smallest instance is [$0.0105/hour](https://cloud.google.com/sql/pricing), about $7.70 a month before storage. Create the roles by hand and restore with `--no-owner`.
- **Logical replication and Google's Database Migration Service** cut downtime to seconds, which a single-user app does not need.

## Sources

[ent versioned migrations](https://entgo.io/docs/versioned-migrations/) · [Atlas apply](https://atlasgo.io/versioned/apply) · [Atlas project config](https://atlasgo.io/atlas-schema/projects) · [Dev database](https://atlasgo.io/concepts/dev-database) · [Directory integrity](https://atlasgo.io/concepts/migration-directory-integrity) · [Atlas features and pricing](https://atlasgo.io/features) · [migrate down](https://atlasgo.io/versioned/down) · [ALTER TABLE](https://www.postgresql.org/docs/18/sql-altertable.html) · [Lock queues](https://xata.io/blog/migrations-and-exclusive-locks) · [IAP forwarding](https://docs.cloud.google.com/iap/docs/using-tcp-forwarding) · [pg_dump](https://www.postgresql.org/docs/current/app-pgdump.html) · [pg_restore](https://www.postgresql.org/docs/current/app-pgrestore.html) · [Database Migration Service limits](https://docs.cloud.google.com/database-migration/docs/postgres/known-limitations)
