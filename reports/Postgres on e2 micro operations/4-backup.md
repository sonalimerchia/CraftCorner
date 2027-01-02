# 4. Back up and restore Postgres

Part of [Postgres on e2 micro operations](../Postgres%20on%20e2%20micro%20operations.md). Do this straight after [1. Setup](1-setup.md).

## Overview

Every night the VM writes a compressed copy (a "dump") of each database, plus the roles and the Postgres config files. It checks that each dump can be read back, then uploads everything to a private Cloud Storage bucket. Google deletes old copies for you: daily ones after 30 days, monthly ones after 180.

The VM may **add** files to the bucket but cannot read, overwrite or delete them, so a break-in on the VM cannot destroy your backups. You restore with your own Google account, from your laptop. An outside service, healthchecks.io, emails you if a backup fails or simply never happens.

- **Most you can lose:** about 24 hours of data. Take an extra backup before anything risky.
- **Cost:** $0 while everything stored fits in the free 5 GB. That is a compressed dump of up to roughly 110 MB, because about 44 copies exist at once.

**What was tested:** the backup script and the restore commands below ran on a local Postgres 14.5 (macOS) with uploads faked. In earlier research a near-identical script uploaded through the real gcloud CLI to a mock bucket that allowed only file creation. The systemd units, Docker commands and a real bucket were not tested.

## Prerequisites

- [Setup](1-setup.md) is finished. The VM already has the service account and scope that backups need, so you do not have to stop it.
- [Docker](https://docs.docker.com/get-started/get-docker/) on your laptop, for the restore drill.
- A free [healthchecks.io](https://healthchecks.io/pricing/) account (20 checks included).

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

## Set up backups

### 1. Create the bucket (Laptop)

```bash
cat > /tmp/lifecycle.json <<'JSON'
{"rule": [
  {"action": {"type": "Delete"}, "condition": {"age": 30,  "matchesPrefix": ["daily-"]}},
  {"action": {"type": "Delete"}, "condition": {"age": 180, "matchesPrefix": ["monthly-"]}}
]}
JSON

gcloud storage buckets create "gs://${BUCKET}" \
  --location="$REGION" \
  --default-storage-class=STANDARD \
  --uniform-bucket-level-access \
  --public-access-prevention \
  --soft-delete-duration=7d \
  --lifecycle-file=/tmp/lifecycle.json
```

**Why:** Free storage applies only to Standard class in `us-central1`, `us-west1` or `us-east1`, and [the location cannot be changed later](https://docs.cloud.google.com/sdk/gcloud/reference/storage/buckets/create). Public access prevention means a later mistake cannot publish your database. Soft delete gives you 7 days to undo a deletion.

**Check:** `gcloud storage buckets describe "gs://${BUCKET}"` shows your region and the lifecycle rules.

### 2. Let the VM add files, and nothing else (Laptop)

```bash
gcloud storage buckets add-iam-policy-binding "gs://${BUCKET}" \
  --member="serviceAccount:pg-vm@${PROJECT_ID}.iam.gserviceaccount.com" \
  --role=roles/storage.objectCreator
```

**Why:** This role [cannot view, delete or overwrite files](https://docs.cloud.google.com/storage/docs/access-control/iam-roles). Do not give the VM a broader one.

### 3. Create the heartbeat (browser)

In healthchecks.io create a check named `pg-backup` with a period of **1 day** and a grace time of **2 hours**. Copy its ping URL, which looks like `https://hc-ping.com/<uuid>`.

**Why:** A dead VM cannot email you, but silence can trigger an alert. This is not optional: if backups quietly stop, the 30-day cleanup eventually deletes your last daily copy.

### 4. Install the backup script (VM)

Log in with `gcloud compute ssh "$VM" --zone="$ZONE" --tunnel-through-iap`, then paste:

```bash
sudo tee /usr/local/bin/pg-backup > /dev/null <<'SCRIPT'
#!/usr/bin/env bash
# Dump every database, the roles and the config to Cloud Storage. Runs as OS user postgres.
set -Eeuo pipefail
umask 077

: "${BUCKET:?set BUCKET=gs://name in /etc/pg-backup.env}"
HC_URL="${HC_URL:-}"
WORK_ROOT="${STATE_DIRECTORY:-/var/lib/pg-backup}"   # on disk; /tmp is RAM on Debian 13

ping_hc() {
  if [[ -n "$HC_URL" ]]; then curl -fsS -m 10 --retry 3 -o /dev/null "$HC_URL/$1" || true; fi
}

WORK="$(mktemp -d "$WORK_ROOT/run.XXXXXXXX")"
finish() { rc=$?; rm -rf -- "$WORK"; ping_hc "$rc"; exit "$rc"; }
trap finish EXIT

# Refuse to run if the largest possible dump might fill the disk.
need_kb=$(psql -XAtqc "select (sum(pg_database_size(oid))/1024)::bigint from pg_database")
free_kb=$(df -Pk "$WORK_ROOT" | awk 'NR==2 {print $4}')
(( free_kb > need_kb + 524288 )) || { echo "not enough free disk: ${free_kb}kB" >&2; exit 1; }

ts=$(date -u +%Y%m%dT%H%M%SZ)
prefixes=(daily)
if [[ "$(date -u +%d)" == "01" ]]; then prefixes+=(monthly); fi

pg_dumpall --globals-only --file="$WORK/globals-$ts.sql"
[[ -s "$WORK/globals-$ts.sql" ]]
tar -C /etc -czf "$WORK/config-$ts.tar.gz" postgresql

dbs=$(psql -XAtqc "select datname from pg_database where datallowconn and not datistemplate order by 1")
[[ -n "$dbs" ]]
while IFS= read -r db; do
  f="$WORK/$db-$ts.dump"
  pg_dump --format=custom --lock-wait-timeout=60s --file="$f" --dbname="$db"
  pg_restore --file=/dev/null "$f"     # reads and decompresses the whole archive
done <<<"$dbs"

# Upload to the bucket ROOT only. A path such as gs://bucket/daily/x makes gcloud read
# the destination first, which the create-only role forbids. Hence name prefixes.
for p in "${prefixes[@]}"; do
  for f in "$WORK"/*-"$ts".*; do
    up="$WORK/$p-$(basename "$f")"
    ln "$f" "$up"
    gcloud storage cp --quiet "$up" "$BUCKET/"
    rm -- "$up"
  done
done
echo "backup $ts uploaded to $BUCKET"
SCRIPT
sudo chmod 755 /usr/local/bin/pg-backup
```

**Why:** It writes to disk first, because Debian 13 keeps `/tmp` [in RAM](https://www.debian.org/releases/trixie/release-notes/issues.en.html) and because streaming could leave half a file in the bucket. It reads each dump fully: in testing, the quicker `pg_restore --list` accepted a dump that had been cut in half. Any failure stops the script and reports a non-zero code.

### 5. Configure and schedule it (VM)

Replace both placeholder values:

```bash
sudo tee /etc/pg-backup.env > /dev/null <<'ENV'
BUCKET=gs://your-project-id-pg-backups
HC_URL=https://hc-ping.com/your-pg-backup-uuid
CLOUDSDK_STORAGE_PARALLEL_COMPOSITE_UPLOAD_ENABLED=False
CLOUDSDK_STORAGE_PROCESS_COUNT=1
CLOUDSDK_STORAGE_THREAD_COUNT=1
ENV
sudo chmod 600 /etc/pg-backup.env

sudo tee /etc/systemd/system/pg-backup.service > /dev/null <<'UNIT'
[Unit]
Description=Back up PostgreSQL to Cloud Storage
Wants=network-online.target
After=network-online.target postgresql.service

[Service]
Type=oneshot
User=postgres
Group=postgres
EnvironmentFile=/etc/pg-backup.env
Environment=CLOUDSDK_CONFIG=/var/lib/pg-backup/gcloud
StateDirectory=pg-backup
StateDirectoryMode=0700
ExecStart=/usr/local/bin/pg-backup
TimeoutStartSec=30min
Nice=10
IOSchedulingClass=idle
UNIT

sudo tee /etc/systemd/system/pg-backup.timer > /dev/null <<'UNIT'
[Unit]
Description=Nightly PostgreSQL backup

[Timer]
OnCalendar=*-*-* 09:15:00 UTC
RandomizedDelaySec=10min
Persistent=true

[Install]
WantedBy=timers.target
UNIT

sudo systemctl daemon-reload
sudo systemctl enable --now pg-backup.timer
```

**Why:** The job runs as the `postgres` system user, so no database password is stored anywhere. 09:15 UTC is night in the US; pick an hour that suits you. `Persistent=true` runs a missed backup when the VM comes back. Turning off parallel uploads and extra threads saves memory and avoids calls that the create-only role would reject.

### 6. Run it now, and look in the bucket (VM, then Laptop)

```bash
# VM: this waits until the backup ends, and prints nothing on success
sudo systemctl start pg-backup.service
journalctl -u pg-backup.service -n 30 --no-pager
```

```bash
# Laptop
gcloud storage ls -l "gs://${BUCKET}/"
```

**Why:** The VM cannot list the bucket, so only you can confirm that the files arrived.

**Check:** the log ends with `backup ... uploaded`. The bucket holds `daily-appdb-*.dump`, `daily-postgres-*.dump`, `daily-globals-*.sql` and `daily-config-*.tar.gz`. The healthchecks.io check is green.

### 7. Do a restore drill now

Follow the next section. Until you have restored a backup, you do not know that it works.

## Restore drill (Laptop, about 15 minutes)

Do this after first setup, every quarter, and after any change to the script or the Postgres major version. It uses a throwaway container and cannot touch the live database.

**1. Download one matching set.**

```bash
gcloud storage ls -l "gs://${BUCKET}/daily-*"
export TS=20270101T091500Z            # copy a timestamp from the list
mkdir -p ~/pg-restore && cd ~/pg-restore
gcloud storage cp "gs://${BUCKET}/daily-*-${TS}.*" .
```

*Why:* this also proves that **your** account can read the backups. Files from one run belong together.

**2. Start an empty server of the same major version.**

```bash
docker run -d --name pgdrill -e POSTGRES_PASSWORD=drill -v "${PWD}:/backup:ro" postgres:18
until docker exec pgdrill pg_isready -h 127.0.0.1 -U postgres; do sleep 1; done
```

*Why:* a dump may not load into an older major version.

**3. Restore the roles, then the database, then the statistics.**

```bash
docker exec pgdrill psql -X -U postgres -d postgres -f "/backup/daily-globals-${TS}.sql"
docker exec pgdrill pg_restore -U postgres -d postgres --clean --if-exists --create --exit-on-error "/backup/daily-appdb-${TS}.dump"
docker exec pgdrill vacuumdb -U postgres --all --analyze-only
```

*Why:* the dump grants access to `app_owner` and `app_rw`, so those roles must exist first. One `role "postgres" already exists` error is normal. `--exit-on-error` matters because `pg_restore` otherwise carries on past problems.

**4. Count the rows.**

```bash
docker exec -i pgdrill psql -X -U postgres -d appdb <<'SQL'
SELECT table_name,
       (xpath('/row/c/text()', query_to_xml(format('SELECT count(*) AS c FROM %I.%I',
         table_schema, table_name), false, true, '')))[1]::text::bigint AS row_count
FROM information_schema.tables
WHERE table_schema = 'public' AND table_type = 'BASE TABLE'
ORDER BY table_name;
SQL
```

*Why:* an empty restore can look successful. Compare the counts with what you expect, and look at a few recent rows.

**5. Clean up.** These files contain all your data and your password hashes.

```bash
docker rm -f pgdrill
cd ~ && rm -rf ~/pg-restore
```

Note how long the drill took: that is your realistic recovery time. Once a year, keep a monthly set somewhere outside Google, because every other copy depends on one Google account.

## Restore for real

> **Destructive:** this replaces `appdb` on the VM with the backup. Anything written since that backup is lost.

**1. Stop the backend, and save the current state if Postgres still runs.** Even a damaged copy may contain rows that you want.

```bash
# Laptop
gcloud run services update "$SERVICE" --region="$REGION" --scaling=0
# VM
sudo systemctl start pg-backup.service
```

**2. Download the set and copy it to the VM (Laptop).** The VM cannot read the bucket by design. Choose a `TS` from before the damage.

```bash
export TS=20270101T091500Z
mkdir -p ~/pg-restore && cd ~/pg-restore
gcloud storage cp "gs://${BUCKET}/daily-*-${TS}.*" .
gcloud compute scp daily-*-"${TS}".* "${VM}:" --zone="$ZONE" --tunnel-through-iap
```

**3. Restore (VM).**

```bash
export TS=20270101T091500Z            # the same value
sudo install -d -o postgres -g postgres -m 700 /var/lib/pg-restore
sudo install -o postgres -g postgres -m 600 ~/daily-*-"${TS}".* /var/lib/pg-restore/
cd /

# New or rebuilt VM only: bring back the roles and their passwords
sudo -u postgres psql -X -d postgres -f "/var/lib/pg-restore/daily-globals-${TS}.sql"

# DESTRUCTIVE: drops appdb if it exists, then recreates it from the backup
sudo -u postgres pg_restore -d postgres --clean --if-exists --create --exit-on-error \
  "/var/lib/pg-restore/daily-appdb-${TS}.dump"
sudo -u postgres vacuumdb -d appdb --analyze-only
```

*Why `vacuumdb`:* without fresh statistics, Postgres guesses how to run queries and can be slow.

If `pg_restore` says the database is being accessed by other users, close your own tunnels and psql windows, then run it again.

**4. Check, restart the backend, and clean up.** Run the row-count query from the drill with `sudo -u postgres psql -X -d appdb`, then:

```bash
# Laptop
gcloud run services update "$SERVICE" --region="$REGION" --scaling=auto
# VM, once the app works
sudo rm -rf /var/lib/pg-restore && rm -f ~/daily-*
```

**If the whole VM is gone:** the network, firewall rules, service accounts, reserved address, secret and bucket still exist. In [Setup](1-setup.md), run only the `instances create` command from step 4, then steps 5 to 9, 11 and 13. Skip step 10, because the roles and database come from the backup. Restore as above, then repeat steps 4 to 6 of this doc and the one-time setup in [Maintenance](2-maintenance.md). `daily-config-*.tar.gz` holds your old Postgres config for reference.

If the old `pg-data` disk survived, **keep it until the restore is checked**. Its name is taken, so create the new disk with `name=pg-data-2` and leave `device-name=pg-data`.

### Get back a few rows or one table

Restore into a scratch database, then copy across what you need:

```bash
cd /
sudo -u postgres createdb -T template0 scratch
sudo -u postgres pg_restore -d scratch --no-owner --exit-on-error "/var/lib/pg-restore/daily-appdb-${TS}.dump"
sudo -u postgres psql -X -d scratch -c "\copy (select * from my_table) to '/var/lib/pg-restore/my_table.csv' csv header"
# inspect the file, load the missing rows into appdb, then:
sudo -u postgres dropdb scratch
```

Avoid `pg_restore -t my_table` into an empty database: in testing it reported success but silently lost the primary key, index and default value.

### Undo a deleted backup file (Laptop, within 7 days)

```bash
gcloud storage ls "gs://${BUCKET}/**" --soft-deleted
gcloud storage restore "gs://${BUCKET}/FILE_NAME#GENERATION"
```

## Take an extra backup before risky work

```bash
sudo systemctl start pg-backup.service && echo "backup OK"
```

Run this before every migration, update and manual fix. Continue only if it prints `backup OK`.

## Troubleshooting

| Problem | What to do |
|---|---|
| Upload fails with 403 | Repeat step 2. Check that `BUCKET` has no folder after the bucket name. On the VM, `gcloud auth list` should show the `pg-vm` account |
| Upload hangs or cannot connect | Run the connection tests in [setup step 5](1-setup.md#5-log-in-and-test-outbound-access-laptop-then-vm) |
| `not enough free disk` | `df -h /`. Staging uses the 10 GB boot disk and needs the total database size plus 512 MB |
| Killed, or the VM swaps heavily | Look for `Out of memory` in `journalctl -k`. gcloud's memory use on an e2-micro was never measured |
| Storage is nearing 5 GB | Lower the daily `age` to 14 and run `gcloud storage buckets update "gs://${BUCKET}" --lifecycle-file=...` |

## Alternatives, briefly

- **Disk snapshots** restore a whole disk quickly, but no free allowance was found for them: they cost about $0.05 per GB-month. They are an addition, not a replacement, because they copy any corruption too.
- **Point-in-time recovery** with pgBackRest loses only minutes of data, but it is more to run and needs delete rights on its bucket. To lose less with no new tools, run the timer more often. Six-hourly means four times the daily copies, so shorten their retention.
- **Incremental backups** are not worth it here. The [Postgres docs](https://www.postgresql.org/docs/current/continuous-archiving.html) say to simply take full backups of a small database.
- The Postgres manual also says plain dumps are generally not the right choice for production databases. For a small hobby database, the simplicity is worth it.

## Sources

[pg_dump](https://www.postgresql.org/docs/current/app-pgdump.html) · [pg_restore](https://www.postgresql.org/docs/current/app-pgrestore.html) · [pg_dumpall](https://www.postgresql.org/docs/current/app-pg-dumpall.html) · [SQL dump chapter](https://www.postgresql.org/docs/current/backup-dump.html) · [Storage pricing](https://cloud.google.com/storage/pricing) · [Free tier](https://docs.cloud.google.com/free/docs/free-cloud-features) · [Permissions for gcloud storage](https://docs.cloud.google.com/storage/docs/access-control/iam-gcloud) · [Parallel uploads](https://docs.cloud.google.com/storage/docs/parallel-composite-uploads) · [Lifecycle rules](https://docs.cloud.google.com/storage/docs/lifecycle) · [Soft delete](https://docs.cloud.google.com/storage/docs/soft-delete) · [Restoring soft-deleted files](https://docs.cloud.google.com/storage/docs/use-soft-deleted-objects) · [Snapshot pricing](https://cloud.google.com/compute/disks-image-pricing) · [healthchecks.io exit codes](https://healthchecks.io/docs/signaling_failures/) · [systemd timers](https://manpages.debian.org/trixie/systemd/systemd.timer.5.en.html) · [Cloud Run manual scaling](https://docs.cloud.google.com/run/docs/configuring/services/manual-scaling)
