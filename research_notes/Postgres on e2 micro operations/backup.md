# Backup and restore of a small self-hosted PostgreSQL on an e2-micro VM, with backups in Cloud Storage

*Research date 2027-01-01. Items marked **[tested]** were run locally by the researcher, not on a real VM or bucket: PostgreSQL 14.5 on macOS, and the real gcloud CLI 596.0.2 pointed at a local mock of the Cloud Storage API that returned 403 for anything except object creation. Current supported Postgres majors: 19.0 (released 2026-11-19), 18.7, 17.12, 16.16, 15.20 — [PostgreSQL versioning](https://www.postgresql.org/support/versioning/). Placeholders: `BUCKET_NAME`, `PROJECT_ID`, `VM_NAME`, `ZONE`, `pg-vm` (service account), `appdb`, `HC_URL`.*

## 1. Which backup strategy should a tiny hobby database use?

### Takeaway
Default: a nightly `pg_dump -Fc` of each database plus `pg_dumpall --globals-only`, uploaded to a regional bucket in the VM's region, with a dead-man's-switch alert. Optional layer 1: a weekly disk snapshot (a few cents to tens of cents a month) for quick whole-machine recovery. Optional layer 2, only if losing up to a day of data is unacceptable: pgBackRest with WAL archiving. Skip native incremental backups at this size; the PostgreSQL docs say so themselves.

### Comparison (RPO = data you can lose; RTO = time to recover. RPO/RTO/complexity/memory ratings are researcher estimates, not sourced benchmarks)

| Strategy | RPO | RTO (DB < 1 GB) | Complexity | Memory on 1 GB VM | Cost |
|---|---|---|---|---|---|
| **Nightly pg_dump to Cloud Storage (default)** | up to 24 h (or the timer interval) | minutes, plus VM setup if the VM is gone | low | low; the short-lived gcloud Python process is probably the largest part (not measured) | $0 within the 5 GB-month free tier |
| Disk snapshot schedule | schedule interval (hourly at best) | minutes; whole VM, no single-table restore | lowest | none on the VM | about $0.05/GB-month; no free allotment found |
| pgBackRest + WAL archiving | about `archive_timeout` (1-15 min) | minutes to tens of minutes | medium-high | low with `process-max=1` | probably near $0; watch Class A operations |
| WAL-G + WAL archiving | same | same | medium-high | tune down: defaults to 16 upload streams | same |
| Barman (barman-cloud) | same | same | high (Python; GCP auth through a credentials env var) | higher (Python) | same |
| pg_basebackup `--incremental` + pg_combinebackup | backup interval, or `archive_timeout` if WAL is also archived | slower: must combine the chain first | high; you track the chain yourself | extra summarizer process | same bucket costs |

### Cited Findings

**pg_dump**
- Makes consistent exports while the database is in use and does not block readers or writers. — [pg_dump docs](https://www.postgresql.org/docs/current/app-pgdump.html)
- The dump is a snapshot as of the time pg_dump began. The exception to non-blocking is operations needing an exclusive lock, such as most `ALTER TABLE`. — [SQL Dump chapter](https://www.postgresql.org/docs/current/backup-dump.html)
- pg_dump output can generally be loaded into newer Postgres versions, whereas file-level backups and continuous archiving are "extremely server-version-specific". — [SQL Dump chapter](https://www.postgresql.org/docs/current/backup-dump.html)
- Counterpoint to disclose: the manual also says that, except in simple cases, pg_dump is "generally not the right choice for taking regular backups of production databases". — [pg_dump docs](https://www.postgresql.org/docs/current/app-pgdump.html)
- pg_dump does not capture roles or tablespaces; `pg_dumpall --globals-only` is "necessary to fully backup the cluster" when dumping databases individually. — [SQL Dump chapter](https://www.postgresql.org/docs/current/backup-dump.html)
- pg_dump/pg_dumpall output cannot be used as the base for WAL replay, so nightly dumps can never give point-in-time recovery. — [Continuous archiving](https://www.postgresql.org/docs/current/continuous-archiving.html)

**Persistent disk snapshots**
- Snapshots taken without pausing the workload are crash consistent; restoring one will likely require replaying file system and application journals. — [Snapshot best practices](https://docs.cloud.google.com/compute/docs/disks/snapshot-best-practices)
- Postgres's WAL exists primarily for this: after a crash the database is brought back to consistency by replaying the log since the last checkpoint. — [Continuous archiving](https://www.postgresql.org/docs/current/continuous-archiving.html)
- For application-consistent snapshots on Linux Persistent Disk you write pre/post scripts and use the guest-flush option. — [Snapshot best practices](https://docs.cloud.google.com/compute/docs/disks/snapshot-best-practices)
- Standard snapshots are incremental and compressed, and are not deleted when the source disk is deleted (instant snapshots are). — [About snapshots](https://docs.cloud.google.com/compute/docs/disks/snapshots)
- Price: regional standard snapshots cost $0.000068493 per GiB-hour (the page's worked example gives $0.05 per GB-month for us-central1); the US multi-region rate is $0.000113699 per GiB-hour (about $0.083/GiB-month at 730 h), plus network charges. A snapshot stored in the disk's own region incurs no network charge. Minimum billing is 1 hour. — [Disk and image pricing](https://cloud.google.com/compute/disks-image-pricing)
- Archive snapshots are cheaper per GiB but are billed for a 90-day minimum plus retrieval. — [Disk and image pricing](https://cloud.google.com/compute/disks-image-pricing)
- **Are any snapshots free? None found.** The Compute Engine free-tier entry lists only the e2-micro VM, 30 GB-months of standard persistent disk and 1 GB of outbound transfer. — [Google Cloud free tier](https://docs.cloud.google.com/free/docs/free-cloud-features)
- Schedules can be hourly, daily or weekly and must have a retention policy; the start time must be on the hour, in UTC. By default, auto-snapshots are kept after the source disk is deleted. — [Snapshot schedules](https://docs.cloud.google.com/compute/docs/disks/scheduled-snapshots)
- The snapshot recycle bin (Preview) can hold deleted standard snapshots for 3 days by default; free during Preview, charged after GA. — [About snapshots](https://docs.cloud.google.com/compute/docs/disks/snapshots), [Disk pricing](https://cloud.google.com/compute/disks-image-pricing)

**WAL archiving / PITR**
- `archive_command` is called only for completed segments, so on a quiet server recent transactions could stay unarchived for a long time; `archive_timeout` forces a switch. Force-switched files are still full length (16 MB by default), so a very short timeout bloats the archive. "A minute or so" is usually reasonable. — [Continuous archiving](https://www.postgresql.org/docs/current/continuous-archiving.html)
- Main risk on a small disk: if archiving keeps failing, `pg_wal/` keeps growing; if that file system fills, Postgres does a PANIC shutdown and stays offline until space is freed. — [Continuous archiving](https://www.postgresql.org/docs/current/continuous-archiving.html)

**Maintenance status of the PITR tools (verified on GitHub and project sites, 2027-01-01)**
- **pgBackRest: maintained again. Many 2026 articles are out of date.** On 2026-04-27 the author announced it was no longer maintained; on 2026-05-18 he announced it would continue, funded by a coalition of sponsors. — [pgBackRest news](https://pgbackrest.org/news.html)
- Latest release is 2.60.2 (2026-12-21), with monthly-ish releases since October. — [pgBackRest releases](https://github.com/pgbackrest/pgbackrest/releases)
- pgBackRest 2.59.2 and later support PostgreSQL 19rc2. — [pgBackRest news](https://pgbackrest.org/news.html)
- pgBackRest supports Cloud Storage repositories and can use the VM's own service account with `repo1-gcs-key-type=auto`, so no key file is needed. It recommends file bundling (`repo1-bundle=y`) because creating files in GCS is slow. `process-max` defaults to 1. — [pgBackRest user guide](https://pgbackrest.org/user-guide.html)
- **WAL-G: active.** Latest normal release v3.0.10 (2026-11-17); v3.0.11 (2026-12-02) is flagged as a pre-release. v3.0.10 notes say integration tests cover Postgres 10 and 14-18 (19 not listed). — [WAL-G releases](https://github.com/wal-g/wal-g/releases)
- WAL-G gets GCS credentials from the GCE metadata service if nothing is set. — [WAL-G storages](https://wal-g.readthedocs.io/STORAGES/) It defaults to 16 upload streams (`WALG_UPLOAD_CONCURRENCY`). — [WAL-G PostgreSQL docs](https://wal-g.readthedocs.io/PostgreSQL/)
- **Barman: active.** Latest release 3.21.1 (2026-12-30). — [Barman releases](https://github.com/EnterpriseDB/barman/releases)
- Barman's cloud scripts support GCS, but for GCP "only authentication with GOOGLE_APPLICATION_CREDENTIALS env is supported", and its GCS IAM permissions are not yet documented. — [Barman cloud docs](https://docs.pgbarman.org/release/3.21.1/user_guide/barman_cloud.html)

**Built-in incremental backup (Postgres 17+)**
- `pg_basebackup --incremental=<old manifest>` copies only changed blocks; the result cannot be used directly and must be combined with `pg_combinebackup`. — [pg_basebackup](https://www.postgresql.org/docs/current/app-pgbasebackup.html)
- It depends on WAL summaries in `pg_wal/summaries`; if they are missing, the incremental backup fails. — [Continuous archiving](https://www.postgresql.org/docs/current/continuous-archiving.html)
- Postgres does not track which backups depend on which; delete an earlier one and the later ones cannot be restored. — [pg_combinebackup](https://www.postgresql.org/docs/current/app-pgcombinebackup.html)
- Decisive quote: "Incremental backups typically only make sense for relatively large databases ... For a small database, it's simpler to ignore the existence of incremental backups and simply take full backups." — [Continuous archiving](https://www.postgresql.org/docs/current/continuous-archiving.html)

### Inferences
- "Incrementally update", if it means backups, needs nothing special here: a full compressed dump of a sub-1 GB database is small enough to take every night.
- Snapshot cost for a boot disk with about 5 GB used: roughly $0.25/month plus changed blocks. Small, but not $0.
- Snapshots do not replace dumps: they live in the same project, restore only the whole disk, and copy any silent corruption. Dumps are portable across Postgres versions and machines.
- WAL operations: at `archive_timeout=60s` on a constantly active database there are up to 1,440 segments a day, about 43,000 uploads a month. That exceeds the 5,000 free Class A operations and costs about $0.19/month at $0.005 per 1,000. At `archive_timeout=15min` it is at most about 2,900 a month, inside the free tier. Actual request counts per segment may differ by tool.
- pgBackRest needs to read and delete objects for expiry, so it cannot run with create-only access. Moving to it weakens protection against a compromised VM; keep soft delete on and give it a separate bucket.
- Upgrade path: (1) run the dump every 6 h or hourly (RPO drops, no new tools); (2) weekly snapshots; (3) pgBackRest.

Optional weekly snapshot (run from your own machine; keep the location regional):
```bash
gcloud compute resource-policies create snapshot-schedule weekly-boot \
  --region=us-central1 --max-retention-days=14 \
  --weekly-schedule=sunday --start-time=09:00 \
  --storage-location=us-central1
gcloud compute disks add-resource-policies VM_NAME --zone=ZONE --resource-policies=weekly-boot
```
(`create snapshot-schedule` flags per [Snapshot schedules](https://docs.cloud.google.com/compute/docs/disks/scheduled-snapshots). The disk name usually equals the VM name; verify it.)

Optional pgBackRest starting point (not tested; directives from the [user guide](https://pgbackrest.org/user-guide.html)):
```ini
# /etc/pgbackrest/pgbackrest.conf
[main]
pg1-path=/var/lib/postgresql/18/main
[global]
repo1-type=gcs
repo1-gcs-bucket=SEPARATE_BUCKET
repo1-gcs-key-type=auto
repo1-path=/pgbackrest
repo1-bundle=y
repo1-retention-full=2
start-fast=y
# process-max stays at its default of 1 on an e2-micro
```
Postgres also needs `archive_mode=on` (restart), `archive_command='pgbackrest --stanza=main archive-push %p'` and `archive_timeout`.

### Gaps
- No published memory figures for these tools on a 1 GB VM were found.
- PostgreSQL 19 (GA) support is not explicitly confirmed for WAL-G or Barman.

## 2. Exactly how should the bucket be set up?

### Takeaway
One Standard-class regional bucket in the VM's region (us-west1, us-central1 or us-east1), uniform access, public access prevention enforced, default 7-day soft delete kept, lifecycle deletion by name prefix, no versioning, no locked retention policy.

### Cited Findings
- Free tier: 5 GB-months of regional storage, 5,000 Class A and 50,000 Class B operations a month, 100 GB outbound from North America. It applies only to us-east1, us-west1 and us-central1, aggregated across them. — [Free tier](https://docs.cloud.google.com/free/docs/free-cloud-features). The pricing page specifies *Standard* storage. — [Cloud Storage pricing](https://cloud.google.com/storage/pricing)
- If `--location` is omitted, the bucket goes to the `us` multi-region, and location cannot be changed later. — [buckets create reference](https://docs.cloud.google.com/sdk/gcloud/reference/storage/buckets/create) (A multi-region bucket would miss the free tier.)
- Uploads, lists and copies are Class A ($0.005 per 1,000, Standard regional); gets are Class B ($0.0004 per 1,000); deletes, including lifecycle deletes, are free. A resumable upload counts as one Class A operation. — [Cloud Storage pricing](https://cloud.google.com/storage/pricing)
- Uniform bucket-level access is off by default in `gcloud storage buckets create`; use `--uniform-bucket-level-access`. `--public-access-prevention` sets enforcement. — [buckets create reference](https://docs.cloud.google.com/sdk/gcloud/reference/storage/buckets/create)
- Enforced public access prevention stays on even if the project/folder/org setting is later disabled. — [Public access prevention](https://docs.cloud.google.com/storage/docs/public-access-prevention)
- **Soft delete** is on by default for 7 days (configurable 3-90 days; 0 disables). Soft-deleted objects cannot be permanently deleted during that time and can be restored. — [Soft delete](https://docs.cloud.google.com/storage/docs/soft-delete)
- Soft-deleted objects are billed at the same rates as live ones. — [Cloud Storage pricing](https://cloud.google.com/storage/pricing)
- **Lifecycle:** rules can match on `age` and `matchesPrefix`. A lifecycle delete soft-deletes first. Configuration changes can take up to 24 hours to take effect. — [Object Lifecycle Management](https://docs.cloud.google.com/storage/docs/lifecycle)
- **Minimum durations:** Nearline 30 days, Coldline 90, Archive 365; deleting earlier is billed as if stored the full time. — [Storage classes](https://docs.cloud.google.com/storage/docs/storage-classes), [pricing](https://cloud.google.com/storage/pricing)
- **Retention policy / Bucket Lock:** an unlocked policy blocks deletion or replacement until the object reaches the set age but can be removed by an admin; locking is irreversible, and the period can then only be increased. Lifecycle deletes wait for it. — [Bucket Lock](https://docs.cloud.google.com/storage/docs/bucket-lock)

### Setup commands (run as yourself from your own machine or Cloud Shell, never from the VM)
```bash
cat > lifecycle.json <<'JSON'
{"rule": [
  {"action": {"type": "Delete"}, "condition": {"age": 30,  "matchesPrefix": ["daily-"]}},
  {"action": {"type": "Delete"}, "condition": {"age": 180, "matchesPrefix": ["monthly-"]}}
]}
JSON

gcloud storage buckets create gs://BUCKET_NAME \
  --location=us-central1 \
  --default-storage-class=STANDARD \
  --uniform-bucket-level-access \
  --public-access-prevention \
  --soft-delete-duration=7d \
  --lifecycle-file=lifecycle.json

# Optional: nobody, including you, can delete a backup younger than 7 days
# until this is removed with --clear-retention-period. Do not lock it.
gcloud storage buckets update gs://BUCKET_NAME --retention-period=7d
```
Why each setting matters: location = free tier, no cross-region traffic, cannot be changed later; Standard = no early-deletion charge and the only class with free storage; uniform access = one place (IAM) to reason about; public access prevention = a later mistake cannot publish your database; soft delete = undo for a bad deletion; lifecycle = the VM needs no delete permission and storage stays inside 5 GB.

### Inferences
- Storage budget: stored GB is roughly dump size x (30 daily + 7 soft-deleted + ~6 monthly + 7 soft-deleted only when a monthly expires), about 43-44 copies. Compressed dumps up to about **110 MB** stay under 5 GB. Above that, shorten daily retention to 14 days.
- Operations are negligible: with two databases and globals, about 3 uploads a night.
- **Age-based lifecycle is dangerous if backups silently stop**: after 30 days the last daily is deleted too. This is the main reason the alert is mandatory. Monthly copies soften it.
- Object versioning is unnecessary: every file name has a timestamp and create-only access cannot overwrite. It would only add billable copies.
- Do not use Nearline/Coldline: a 30-day daily rotation sits at the edge of the early-deletion charge, there is no free allotment, and there are retrieval fees.
- Locking a retention policy on a hobby project risks being unable to delete data or the bucket for no real benefit.

### Gaps
- Commands were checked against reference docs but not run against Google Cloud.

## 3. What is the least-privilege access, and does `gcloud storage cp` work with it?

### Takeaway
A dedicated service account with only `roles/storage.objectCreator` on that one bucket, and the `cloud-platform` scope on the VM. This works with `gcloud storage cp` **only when uploading a local file to the bucket root** (`gs://BUCKET_NAME/`). Uploading to an object path or from stdin makes gcloud read the destination first and fails with 403.

### Cited Findings
- `roles/storage.objectCreator` "does not give permission to view, delete, or overwrite objects". — [Cloud Storage IAM roles](https://docs.cloud.google.com/storage/docs/access-control/iam-roles)
- Google's table for `cp` lists `storage.objects.create`, with caveats: `storage.objects.list` only when the destination contains an object path; `storage.objects.delete` only for parallel composite uploads or overwriting; `storage.buckets.get` only for the composite-upload check. — [IAM permissions for gcloud storage](https://docs.cloud.google.com/storage/docs/access-control/iam-gcloud)
- **Streaming** (`... | gcloud storage cp - gs://...`): the docs say gcloud needs `storage.objects.list` in addition to create, and that checksum validation is often not feasible when streaming; they advise another method if you need validation before the object becomes visible. — [Streaming uploads](https://docs.cloud.google.com/storage/docs/streaming-uploads)
- **Parallel composite uploads** are on by default for files of 150 MiB or more. With create-only access and default settings, gcloud logs an `ERROR: Cannot check if the destination bucket is compatible...` line but uploads normally and exits 0. If you disable only the *compatibility check*, large uploads fail with 403. The fix is `storage/parallel_composite_upload_enabled False`; then "the principal needs only" objectCreator. — [Parallel composite uploads](https://docs.cloud.google.com/storage/docs/parallel-composite-uploads)
- **Scopes:** the default VM scopes include only *read-only* Cloud Storage access, so uploads fail whatever the IAM role. Best practice is the `cloud-platform` scope with limits set through IAM. — [Service accounts on Compute Engine](https://docs.cloud.google.com/compute/docs/access/service-accounts)
- Changing a VM's service account or scopes requires stopping the VM. — [Change the service account](https://docs.cloud.google.com/compute/docs/instances/change-service-account)
- An account with the project-level Editor role automatically gets legacy bucket/object owner roles on new buckets. — [IAM roles](https://docs.cloud.google.com/storage/docs/access-control/iam-roles)

### Test results **[tested]** (gcloud CLI 596.0.2 against a mock API allowing only object creation)
| Command | Result |
|---|---|
| `cp file gs://b/` | works |
| `cp file gs://b/daily/file` | fails: 403 on `objects.get` |
| `cmd \| cp - gs://b/file` | fails: 403 on `objects.get` |
| `cp --no-clobber file gs://b/` | fails: 403 on `objects.get` |
| 160 MiB file to root, default settings | prints the compatibility ERROR, then uploads as a normal single upload |
| 160 MiB file to root, composite uploads disabled | uploads with no compatibility error |
- The gcloud source agrees: for an object-path destination it fetches that object's metadata and re-raises any error other than "not found"; for a bucket destination it makes no such call. — source inspected in [google-cloud-cli 596.0.2](https://storage.googleapis.com/cloud-sdk-release/google-cloud-cli-596.0.2-linux-x86_64.tar.gz)

### Commands
```bash
gcloud iam service-accounts create pg-vm --display-name="Postgres VM"

gcloud storage buckets add-iam-policy-binding gs://BUCKET_NAME \
  --member="serviceAccount:pg-vm@PROJECT_ID.iam.gserviceaccount.com" \
  --role="roles/storage.objectCreator"

gcloud compute instances stop VM_NAME --zone=ZONE
gcloud compute instances set-service-account VM_NAME --zone=ZONE \
  --service-account=pg-vm@PROJECT_ID.iam.gserviceaccount.com \
  --scopes=cloud-platform
gcloud compute instances start VM_NAME --zone=ZONE
```

### Inferences
- Since the "folder" must be avoided, use file-name prefixes (`daily-...`, `monthly-...`). Lifecycle `matchesPrefix` works on them equally well.
- Do not reuse the default Compute Engine service account: if it holds Editor, the VM can delete its own backups, which defeats the design. A separate account with one bucket role limits an intruder to adding files.
- No service-account key file is needed on the VM; gcloud gets short-lived credentials from the metadata server.
- An ephemeral external IP may change after stop/start; check DNS or client settings.
- Restores use a *different* identity: your own account, from your own machine.

### Gaps
- The mock denies `objects.get` unconditionally. Whether real Cloud Storage would return 404 rather than 403 to a caller with `objects.list` but not `objects.get` (which would let object-path uploads work, as Google's table implies) was not verified. The bucket-root form avoids the question.
- Create-only uploads were not tested on a real bucket. First-run check for the guide: run the service once by hand, then list the bucket from your own machine.

## 4. What does a robust backup script and timer look like?

### Takeaway
Dump to a private temporary directory, fully read each archive back, then upload the finished file to the bucket root, and report the exit code to a dead-man's-switch service. Run it as the `postgres` OS user from a systemd timer with `Persistent=true`.

### Cited Findings
- Custom format (`-Fc`) is compressed by default (gzip), allows selective and reordered restore, and supports parallel restore. `--compress` also accepts `lz4` and `zstd`. — [pg_dump](https://www.postgresql.org/docs/current/app-pgdump.html)
- `--lock-wait-timeout` makes pg_dump fail instead of waiting forever for table locks. — [pg_dump](https://www.postgresql.org/docs/current/app-pgdump.html)
- pg_dump has no special permissions; to back up everything you almost always run it as a superuser. — [SQL Dump](https://www.postgresql.org/docs/current/backup-dump.html)
- `pg_dumpall --no-role-passwords` omits role passwords; restored roles then cannot use password login until one is set. — [pg_dumpall](https://www.postgresql.org/docs/current/app-pg-dumpall.html)
- Healthchecks.io: append `/<exit-status>` to the ping URL; 0 is success, anything else is failure. — [Signaling failures](https://healthchecks.io/docs/signaling_failures/) The free plan covers 20 jobs. — [Pricing](https://healthchecks.io/pricing/)
- systemd `Persistent=true` runs a missed job after the machine comes back. — [systemd.timer](https://manpages.debian.org/trixie/systemd/systemd.timer.5.en.html) `StateDirectory=` creates the service's directory for you. — [systemd.exec](https://manpages.debian.org/trixie/systemd/systemd.exec.5.en.html)
- `age -r <public key>` encrypts to a recipient, so only the public key needs to be on the VM. — [age](https://github.com/FiloSottile/age)

### `/usr/local/bin/pg-backup-gcs` (root-owned, mode 0755)
```bash
#!/usr/bin/env bash
# Logical backup of every database + globals to Cloud Storage. Runs as OS user postgres.
set -Eeuo pipefail
umask 077

: "${BUCKET:?set BUCKET=gs://name in /etc/pg-backup.env}"
HC_URL="${HC_URL:-}"
WORK_ROOT="${STATE_DIRECTORY:-/var/lib/pg-backup}"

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

dbs=$(psql -XAtqc "select datname from pg_database where datallowconn and not datistemplate order by 1")
[[ -n "$dbs" ]]
while IFS= read -r db; do
  f="$WORK/$db-$ts.dump"
  pg_dump --format=custom --lock-wait-timeout=60s --file="$f" --dbname="$db"
  pg_restore --file=/dev/null "$f"     # reads and decompresses the whole archive
done <<<"$dbs"

# Optional client-side encryption: set AGE_RECIPIENT=age1... (public key only on the VM)
if [[ -n "${AGE_RECIPIENT:-}" ]]; then
  for f in "$WORK"/*; do age -r "$AGE_RECIPIENT" -o "$f.age" "$f"; rm -- "$f"; done
fi

# Destination must be the bucket ROOT: an object path makes gcloud do a GET, which
# roles/storage.objectCreator cannot do. So the "folder" is a file-name prefix.
for p in "${prefixes[@]}"; do
  for f in "$WORK"/*-"$ts".*; do
    up="$WORK/$p-$(basename "$f")"
    ln "$f" "$up"
    gcloud storage cp --quiet "$up" "$BUCKET/"
    rm -- "$up"
  done
done
echo "backup $ts uploaded to $BUCKET"
```

### `/etc/pg-backup.env` (owner `root:postgres`, mode 0640)
```ini
BUCKET=gs://BUCKET_NAME
HC_URL=https://hc-ping.com/your-uuid-here
#AGE_RECIPIENT=age1...
CLOUDSDK_STORAGE_PARALLEL_COMPOSITE_UPLOAD_ENABLED=False
CLOUDSDK_STORAGE_PROCESS_COUNT=1
CLOUDSDK_STORAGE_THREAD_COUNT=1
```

### `/etc/systemd/system/pg-backup.service`
```ini
[Unit]
Description=Dump PostgreSQL to Cloud Storage
Wants=network-online.target
After=network-online.target postgresql.service

[Service]
Type=oneshot
User=postgres
Group=postgres
EnvironmentFile=/etc/pg-backup.env
StateDirectory=pg-backup
StateDirectoryMode=0700
Environment=CLOUDSDK_CONFIG=/var/lib/pg-backup/gcloud
ExecStart=/usr/local/bin/pg-backup-gcs
TimeoutStartSec=30min
Nice=10
IOSchedulingClass=idle
```

### `/etc/systemd/system/pg-backup.timer`
```ini
[Unit]
Description=Nightly PostgreSQL backup

[Timer]
OnCalendar=*-*-* 09:15:00 UTC
RandomizedDelaySec=10min
Persistent=true

[Install]
WantedBy=timers.target
```
```bash
sudo systemctl daemon-reload
sudo systemctl enable --now pg-backup.timer
sudo systemctl start pg-backup.service            # first run, by hand
journalctl -u pg-backup.service -n 50 --no-pager
systemctl list-timers pg-backup.timer
# then, from your own machine:
gcloud storage ls -l gs://BUCKET_NAME/
```
Cron alternative: `15 9 * * * postgres set -a; . /etc/pg-backup.env; set +a; /usr/local/bin/pg-backup-gcs` in `/etc/cron.d/` (create `/var/lib/pg-backup` by hand). No catch-up for missed runs and no journal.

### Test results **[tested]**
- The script ran end to end with create-only access: dumps and globals were uploaded, temp files removed, exit 0. With the storage endpoint down it exited 1 and still cleaned up.
- **`pg_restore --list` is not a sufficient check.** On an archive cut in half, `--list` exited 0, while `pg_restore -f /dev/null` exited 1 ("could not read from input file: end of file"). The script therefore uses the second form.
- Not tested: the systemd units, Linux, the `age` branch, and the `HC_URL` ping. A `ping_hc start` line was removed after the test run; the remaining script was syntax-checked only.

### Why each part matters (inferences unless cited above)
- `set -Eeuo pipefail`: any failure stops the run instead of uploading a broken file. The database list is captured in a variable, not `< <(psql ...)`, because a failure inside process substitution is ignored by `set -e`.
- Dump to file, then upload: a pipe straight to gcloud can leave a truncated object if pg_dump dies mid-stream, skips pre-upload validation, and fails under create-only access.
- `umask 077` and the 0700 directory: the globals file contains password hashes.
- Free-space guard: a full disk would stop Postgres itself. It requires total database size plus 512 MB, a conservative limit because dumps are compressed.
- Peer auth as `postgres`: no database password is stored anywhere.
- Dead-man's switch: alerts when the job *does not run* (VM off, timer disabled, out of memory), which an on-failure email cannot. Set the check's period to 1 day and grace to 1-2 hours.
- Keep default gzip at this size. `--compress=zstd:3` is usually smaller and faster, but needs Postgres 16+ tools built with zstd, including wherever you restore.
- Client-side encryption is optional; Cloud Storage already encrypts at rest. If used, keep the `age` private key off the VM and in two places: lose it and every backup is useless. Also test decrypting in the restore drill.
- Fallback without gcloud (less memory): `curl -X POST --data-binary @FILE` to `https://storage.googleapis.com/upload/storage/v1/b/BUCKET_NAME/o?uploadType=media&name=NAME` with a bearer token from the metadata server; endpoint documented in [Upload objects](https://docs.cloud.google.com/storage/docs/uploading-objects). `--data-binary` loads the whole file into memory; use `-T FILE -X POST` to stream it. Untested.

### Gaps
- On Ubuntu images gcloud may be a snap, which can refuse to run for a user whose home is outside `/home` (the `postgres` user). From general knowledge, not verified. Installing the apt package is documented for Debian/Ubuntu: [Install gcloud](https://docs.cloud.google.com/sdk/docs/install-sdk).
- gcloud's memory use on an e2-micro was not measured.

## 5. How do you restore, and how do you prove the backups work?

### Takeaway
Order: globals first with `psql`, then each database with `pg_restore --create`, then `ANALYZE`, then check row counts. Rehearse quarterly, in a throwaway Docker container on your own machine, and take a fresh backup before every migration or upgrade.

### Cited Findings
- `--create` creates the database named in the archive; `-d` is only the database to connect to first. It cannot be combined with `--single-transaction`. `--clean --create` drops and recreates an existing database. — [pg_restore](https://www.postgresql.org/docs/current/app-pgrestore.html)
- A globals restore always reports "role already exists" for the bootstrap superuser; this is harmless. Use `psql -X`. — [pg_dumpall](https://www.postgresql.org/docs/current/app-pg-dumpall.html)
- Run `ANALYZE` on each database after restoring so the planner has statistics. — [SQL Dump](https://www.postgresql.org/docs/current/backup-dump.html) pg_dump does not include statistics by default. — [pg_dump](https://www.postgresql.org/docs/current/app-pgdump.html)
- `pg_restore -t` does **not** restore the table's indexes or other dependent objects, and a single-table restore into an empty database may fail. — [pg_restore](https://www.postgresql.org/docs/current/app-pgrestore.html)
- `--jobs` needs a regular file and a custom or directory archive, and cannot be combined with a single transaction. — [pg_restore](https://www.postgresql.org/docs/current/app-pgrestore.html)
- **Versions:** pg_dump cannot dump a server newer than itself, but can dump older ones (back to 9.2). Output loads into newer servers; loading into an *older* major is not guaranteed. — [pg_dump](https://www.postgresql.org/docs/current/app-pgdump.html)
- Going to Postgres 19: dumps made by pre-19 tools with `standard_conforming_strings = off` will not load properly. — [PG 19 release notes](https://www.postgresql.org/docs/release/19.0/)
- Since the August 2025 minors (e.g. 17.6), plain-SQL dumps contain a `\restrict` command that psql must understand. — [17.6 release notes](https://www.postgresql.org/docs/release/17.6/)
- Restoring executes arbitrary code chosen by the source superusers; only restore dumps you trust. — [pg_restore](https://www.postgresql.org/docs/current/app-pgrestore.html)
- Recover a deleted backup within the soft-delete window: `gcloud storage ls gs://BUCKET_NAME/** --soft-deleted`, then `gcloud storage restore gs://BUCKET_NAME/OBJECT#GENERATION`. — [Use soft-deleted objects](https://docs.cloud.google.com/storage/docs/use-soft-deleted-objects)

### Restore drill / full restore into local Docker
```bash
# 1. As yourself, pick and download one set (same timestamp)
gcloud storage ls -l "gs://BUCKET_NAME/daily-*"
TS=20270101T091500Z
mkdir -p restore && cd restore
gcloud storage cp "gs://BUCKET_NAME/daily-*-$TS.*" .
# if encrypted: age -d -i key.txt -o FILE FILE.age

# 2. Check the archive end to end
pg_restore --list daily-appdb-$TS.dump
pg_restore --file=/dev/null daily-appdb-$TS.dump

# 3. Empty server, same major version as production
docker run -d --name pgdrill -e POSTGRES_PASSWORD=drill -v "$PWD:/backup:ro" postgres:18
until docker exec pgdrill pg_isready -h 127.0.0.1 -U postgres; do sleep 1; done

# 4. Globals, then the database, then statistics
docker exec pgdrill psql -X -U postgres -d postgres -f /backup/daily-globals-$TS.sql
docker exec pgdrill pg_restore -U postgres -d postgres --create --exit-on-error /backup/daily-appdb-$TS.dump
docker exec pgdrill vacuumdb -U postgres --all --analyze-only

# 5. Prove it: tables exist, row counts and newest row look right
docker exec pgdrill psql -X -U postgres -d appdb -c '\dt+' -c 'select count(*), max(created_at) from your_main_table'
docker rm -f pgdrill
```
Step 2 can be run inside the container if `pg_restore` is not installed locally, or is older than the production version.

### Full restore on a fresh VM
1. Create the VM and install the same Postgres major (setup guide).
2. Download the files on your own machine and copy them over with `gcloud compute scp`; the VM's account cannot read the bucket by design. Make them readable by `postgres`.
3. `sudo -u postgres psql -X -d postgres -f daily-globals-TS.sql`
4. `sudo -u postgres pg_restore -d postgres --create --exit-on-error daily-appdb-TS.dump`
5. `sudo -u postgres vacuumdb --all --analyze-only`
6. Reapply `postgresql.conf` and `pg_hba.conf` (not in any dump), then re-enable the backup timer.

The dump of the built-in `postgres` database normally needs no restoring.

### Overwrite a damaged database on the live VM
```bash
sudo systemctl start pg-backup.service      # keep a copy of the damaged state first
# stop the application, then:
sudo -u postgres pg_restore -d postgres --clean --if-exists --create --exit-on-error daily-appdb-TS.dump
sudo -u postgres vacuumdb -d appdb --analyze-only
```

### Single table
Restore into a scratch database, then copy only what you need:
```bash
sudo -u postgres createdb -T template0 scratch
sudo -u postgres pg_restore -d scratch --no-owner daily-appdb-TS.dump
sudo -u postgres psql -X -d scratch -c "\copy (select * from items) to '/tmp/items.csv' csv"
# inspect, then load the missing rows into appdb; finally:
sudo -u postgres dropdb scratch
```

### Test results **[tested]** on PostgreSQL 14.5
- Globals, then `--create --exit-on-error`: restored 200,000 rows, indexes and foreign keys intact; the only error was the expected `role "postgres" already exists`.
- `--clean --if-exists --create` over the existing database: succeeded.
- `-t items` into an empty database: exited 0 but **silently lost the primary key, index and id default**. Hence the scratch-database method.
- Docker steps were not run (no Docker daemon available).

### When to back up and drill (researcher recommendations)
- Immediately before every schema migration, major upgrade and OS upgrade: `sudo systemctl start pg-backup.service`, and continue only if it succeeds.
- Drill after first setup, then quarterly, and after any change to the script or Postgres major. Time it: that is your real RTO.
- For a major upgrade, take the dump with the *new* version's pg_dump where possible.
- Off-site copy: download one monthly backup to your own machine, since every other copy depends on one Google account and billing status.

### Inferences
- Save `postgresql.conf`, `pg_hba.conf` and the backup units in version control (no secrets); dumps do not contain them.
- `--exit-on-error` matters because pg_restore otherwise continues past errors and can look successful.
- Official image tag `postgres:18` is illustrative; match your production major.

### Gaps
- No authoritative source prescribes a restore-drill cadence for hobby systems; quarterly is a judgement.
- Restore times on an e2-micro were not measured.
