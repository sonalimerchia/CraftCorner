# Maintaining self-hosted PostgreSQL on a Google Cloud e2-micro VM

Research date: 2027-01-01. Postgres documentation links point to `/docs/current/`, which was **PostgreSQL 19** (released 2026-11-19) when read. Version-specific behavior is flagged. "Tested" below means the SQL ran on a temporary local PostgreSQL **14.5** cluster on macOS; anything newer, and all Linux/GCP commands, were checked against documentation only, not run on a real e2-micro.

## 0. Schedule, commands and script (synthesis for the writer)

### Takeaway
For a small single-user database, maintenance is mostly *verifying that automation is working*: autovacuum, log rotation, WAL recycling and archiving. Automate one 5-minute health check plus an external heartbeat, then spend a few minutes weekly and monthly.

### Cited Findings
- Autovacuum is sufficient for many installations; some administrators supplement it with cron-scheduled VACUUM — [Routine Vacuuming](https://www.postgresql.org/docs/current/routine-vacuuming.html)
- The most important disk task is making sure the disk does not become full — [Disk Full Failure, PG16 docs](https://www.postgresql.org/docs/16/disk-full.html) (this page is gone from `/current/`; cite the PG16 URL)
- `pg_monitor` is a built-in role that can read monitoring views and functions, so a health check need not be superuser — [Predefined Roles](https://www.postgresql.org/docs/current/predefined-roles.html)

### Inferences
**Proposed schedule** (cadences are this researcher's judgment for a hobby workload, not from a vendor document):

| Cadence | Task | Why it matters |
|---|---|---|
| Every 5-15 min (automated) | `pg-health.sh`: server up, disk %, pg_wal size, archiver, slots, XID age, stuck transactions, OOM kills; then ping an external heartbeat | A full disk or dead VM cannot report itself; silence triggers the alert |
| Daily (1 min, or only when alerted) | `systemctl --failed`; Postgres log for `FATAL\|PANIC\|ERROR`; confirm last backup (see backup guide) | Catches repeating errors before they fill disk or lose data |
| Weekly (5-10 min) | Disk and largest-table trend; dead tuples/last autovacuum; top queries; `vmstat`/swap; auth failures; `/var/run/reboot-required` | Trends are visible weeks before they become outages |
| Monthly (15 min) | XID age; invalid/unused indexes; roles and `pg_hba.conf`; billing report; journal and log sizes; collation check after OS updates; pending-restart settings | Slow-moving risks that are cheap to fix early |
| Quarterly (30 min) | Planned reboot test; test that alerts actually fire; `bt_index_check`; rotate passwords if policy requires; reset `pg_stat_statements`; re-check free-tier/pricing pages | Proves recovery and alerting work, and catches pricing changes |
| After any glibc/OS major change | Collation version check, then REINDEX | Changed sort order can silently corrupt text indexes |

**Weekly commands**
```bash
df -h / && df -i /                                   # space and inodes
sudo du -xh --max-depth=2 /var | sort -h | tail -15  # what is growing
free -m; swapon --show; vmstat 5 6                   # si/so = swapping, st = CPU steal, wa = disk wait
journalctl -k --since "-7 days" | grep -iE "out of memory|killed process"
sudo journalctl --disk-usage
systemctl --failed
sudo grep -hE "FATAL|PANIC|ERROR" /var/log/postgresql/*.log | tail -50
sudo grep -h "authentication failed" /var/log/postgresql/*.log | tail
sudo journalctl -u ssh --since "-7 days" | grep -iE "failed|invalid" | tail
[ -f /var/run/reboot-required ] && echo "reboot pending"
```

**Health-check script.** Control flow and its SQL were tested against PG 14.5 in healthy, abandoned-slot and server-down cases. Not tested: the OOM counter (Linux only), the heartbeat curl, the systemd units.
```bash
#!/usr/bin/env bash
# /usr/local/bin/pg-health.sh -- run as the postgres OS user
set -uo pipefail
DB=${DB:-postgres}; DISK_WARN=${DISK_WARN:-80}; WAL_WARN_MB=${WAL_WARN_MB:-2048}
STATE=${STATE_DIRECTORY:-/var/tmp}; PING_URL=${PING_URL:-}
problems=()
q() { PGCONNECT_TIMEOUT=5 psql -XAtq -d "$DB" -c "SET statement_timeout='20s'" -c "$1"; }
over() { # over "label" value limit
  if ! [[ $2 =~ ^[0-9]+$ ]]; then problems+=("$1: check failed")
  elif (( $2 > $3 )); then problems+=("$1: $2 (limit $3)"); fi; }

over "disk used %" "$(df -P /var/lib/postgresql | awk 'NR==2{sub("%","",$5);print $5}')" "$DISK_WARN"
if pg_isready -q -t 5; then
  over "pg_wal MB"            "$(q "SELECT coalesce(sum(size),0)::bigint/1048576 FROM pg_ls_waldir()")" "$WAL_WARN_MB"
  over "archiving failing"    "$(q "SELECT coalesce((last_failed_time > coalesce(last_archived_time,'-infinity'))::int, 0) FROM pg_stat_archiver")" 0
  over "inactive slots"       "$(q "SELECT count(*) FROM pg_replication_slots WHERE NOT active")" 0
  over "max XID age"          "$(q "SELECT max(age(datfrozenxid)) FROM pg_database")" 500000000
  over "transactions >15 min" "$(q "SELECT count(*) FROM pg_stat_activity WHERE backend_type='client backend' AND xact_start < now()-interval '15 minutes'")" 0
  over "checksum failures"    "$(q "SELECT coalesce(sum(checksum_failures),0) FROM pg_stat_database")" 0
  over "connections % of max" "$(q "SELECT 100*count(*)/current_setting('max_connections')::int FROM pg_stat_activity WHERE backend_type='client backend'")" 80
else
  problems+=("pg_isready: server not accepting connections")
fi
# oom_kill is a counter since boot; report only when it has grown since the last run
oom=$(awk '$1=="oom_kill"{print $2}' /proc/vmstat); last=$(cat "$STATE/oom_last" 2>/dev/null || echo 0)
(( ${oom:-0} > last )) && problems+=("OOM kills since last run: $((oom-last))")
echo "${oom:-0}" > "$STATE/oom_last"

if ((${#problems[@]})); then
  printf 'PROBLEM: %s\n' "${problems[@]}"
  [[ -n $PING_URL ]] && curl -fsS -m 10 --retry 3 -o /dev/null "$PING_URL/fail"
  exit 1
fi
echo OK
[[ -n $PING_URL ]] && curl -fsS -m 10 --retry 3 -o /dev/null "$PING_URL"
exit 0
```
```ini
# /etc/systemd/system/pg-health.service
[Unit]
Description=PostgreSQL health check
[Service]
Type=oneshot
User=postgres
StateDirectory=pg-health
EnvironmentFile=-/etc/pg-health.env
ExecStart=/usr/local/bin/pg-health.sh

# /etc/systemd/system/pg-health.timer
[Unit]
Description=Run PostgreSQL health check
[Timer]
OnBootSec=3min
OnUnitActiveSec=10min
[Install]
WantedBy=timers.target
```
```bash
# /etc/pg-health.env (chmod 600, root-owned): PING_URL=https://hc-ping.com/<uuid>
sudo chmod 755 /usr/local/bin/pg-health.sh
sudo systemctl daemon-reload && sudo systemctl enable --now pg-health.timer
sudo systemctl start pg-health.service; journalctl -u pg-health -n 20
```
Notes: running as the `postgres` OS user relies on local peer authentication (Debian default; confirm in `pg_hba.conf`). Remove or adjust the inactive-slot check if a slot is legitimately intermittent. Checksum failures and failed archives stay flagged until the cause is fixed or stats are reset, which is intended.

### Gaps
- No authoritative source prescribes a schedule for hobby-scale Postgres.

## 1. Autovacuum, wraparound, REINDEX and collations

### Takeaway
Leave autovacuum on with default thresholds; check that it runs. Never use a nightly `VACUUM FULL`. Wraparound is very unlikely at hobby volume but takes one query to check. After a glibc change, REINDEX first and only then refresh the collation version.

### Cited Findings
**Why vacuum**
- VACUUM reclaims/reuses space, updates planner statistics, updates the visibility map, and protects against transaction ID wraparound — [Routine Vacuuming](https://www.postgresql.org/docs/current/routine-vacuuming.html)

**Defaults** — all from [Autovacuum settings](https://www.postgresql.org/docs/current/runtime-config-autovacuum.html)
- VACUUM triggers at 50 tuples + 20% of the table updated/deleted; ANALYZE at 50 + 10% changed; insert-triggered vacuum at 1,000 + 20% of unfrozen pages.
- Naptime 1 minute; 3 workers; cost delay 2 ms.
- `autovacuum_vacuum_max_threshold` caps the trigger at 100 million tuples (irrelevant at this scale). It was added in PG18 — [PG18 release notes](https://www.postgresql.org/docs/18/release-18.html)
- These can be overridden per table with storage parameters.

**PG19 changes worth a sidebar**
- Autovacuum now orders tables by a score, visible in `pg_stat_autovacuum_scores`; parallel autovacuum exists but defaults to 0 (off) — [Routine Vacuuming](https://www.postgresql.org/docs/current/routine-vacuuming.html), [Autovacuum settings](https://www.postgresql.org/docs/current/runtime-config-autovacuum.html)
- New `REPACK` command replaces VACUUM FULL and CLUSTER (old names still work); `REPACK (CONCURRENTLY)` rebuilds without blocking reads and writes — [PG19 release notes](https://www.postgresql.org/docs/current/release-19.html)
- JIT is off by default; `log_lock_waits` is on by default; `log_autoanalyze_min_duration` split out from `log_autovacuum_min_duration` — [PG19 release notes](https://www.postgresql.org/docs/current/release-19.html)

**What stops autovacuum from cleaning up**
- An open transaction, even idle, prevents removal of recently dead tuples and contributes to bloat — [Client settings](https://www.postgresql.org/docs/current/runtime-config-client.html)
- Replication slots can also hold back VACUUM (`xmin`) — [pg_replication_slots](https://www.postgresql.org/docs/current/view-pg-replication-slots.html)
- Regularly running commands that take conflicting locks (e.g. ANALYZE) can prevent autovacuum from ever finishing — [Routine Vacuuming](https://www.postgresql.org/docs/current/routine-vacuuming.html)
- Autovacuum does not ANALYZE partitioned parent tables or touch temporary tables; run ANALYZE manually there — [Routine Vacuuming](https://www.postgresql.org/docs/current/routine-vacuuming.html)

**Wraparound** — [Routine Vacuuming](https://www.postgresql.org/docs/current/routine-vacuuming.html) unless noted
- Every table must be vacuumed at least once every two billion transactions. Autovacuum is forced at `autovacuum_freeze_max_age` (default 200 million) even if autovacuum is disabled.
- Warnings begin 100 million transactions before wraparound in PG19, but 40 million in PG18 ([PG18 docs](https://www.postgresql.org/docs/18/routine-vacuuming.html)). New XIDs are refused below 3 million remaining.
- Recovery: resolve old prepared transactions, end long-running transactions, drop old slots, then run plain database-wide `VACUUM` as superuser. Do **not** use VACUUM FULL or VACUUM FREEZE, and do not use single-user mode.

**REINDEX**
- Useful when most but not all keys in ranges are deleted, leaving sparse pages; monitor size of non-B-tree indexes — [Routine Reindexing](https://www.postgresql.org/docs/current/routine-reindex.html)
- Plain REINDEX takes ACCESS EXCLUSIVE; CONCURRENTLY takes only SHARE UPDATE EXCLUSIVE — [Routine Reindexing](https://www.postgresql.org/docs/current/routine-reindex.html)
- CONCURRENTLY cannot run in a transaction block or on system catalogs. A failure leaves an INVALID index that still costs writes: drop a `_ccnew` index and retry; for `_ccold`, just drop it — [REINDEX](https://www.postgresql.org/docs/current/sql-reindex.html)

**Collation mismatch**
- Changed collations can corrupt indexes, typically after an OS major upgrade. Rebuild dependent objects, **then** refresh the version. Refreshing does not verify that anything was rebuilt — [ALTER COLLATION](https://www.postgresql.org/docs/current/sql-altercollation.html)
- The glibc version is only a proxy: distributions may back-port collation changes without a version change — [ALTER COLLATION](https://www.postgresql.org/docs/current/sql-altercollation.html)
- Affected: B-tree indexes on text/varchar/char/citext. Unaffected: numeric types, `C`/`POSIX` collations, ICU collations (with respect to glibc), and data moved by pg_dump — [Postgres wiki: Locale data changes](https://wiki.postgresql.org/wiki/Locale_data_changes)

**Corruption checks**
- Checksums are on by default for clusters initialized with PG18+ — [PG18 release notes](https://www.postgresql.org/docs/18/release-18.html). Verify with `SHOW data_checksums;` — [Data Checksums](https://www.postgresql.org/docs/current/checksums.html)
- `bt_index_check` (amcheck extension) verifies B-tree invariants — [amcheck](https://www.postgresql.org/docs/current/amcheck.html)

### Inferences
**SQL** (tested on PG14, except the collation statements, which need PG15+ and were checked against docs only)
```sql
-- Dead tuples and last autovacuum
SELECT schemaname, relname, n_live_tup, n_dead_tup,
       round(100.0*n_dead_tup/nullif(n_live_tup+n_dead_tup,0),1) AS dead_pct,
       last_autovacuum, last_autoanalyze, n_mod_since_analyze
FROM pg_stat_user_tables ORDER BY n_dead_tup DESC LIMIT 15;

-- Wraparound age (also multixact)
SELECT datname, age(datfrozenxid) AS xid_age, mxid_age(datminmxid) AS mxid_age,
       round(100.0*age(datfrozenxid)/current_setting('autovacuum_freeze_max_age')::bigint,1) AS pct_of_freeze_max
FROM pg_database ORDER BY 2 DESC;

-- Database default collation mismatch (empty result = good)
SELECT datname, datcollversion, pg_database_collation_actual_version(oid) AS actual
FROM pg_database
WHERE datcollversion IS DISTINCT FROM pg_database_collation_actual_version(oid);

-- Invalid indexes, and never-used non-unique indexes
SELECT indexrelid::regclass, indrelid::regclass FROM pg_index WHERE NOT indisvalid;
SELECT s.relid::regclass AS tbl, s.indexrelid::regclass AS idx, s.idx_scan,
       pg_size_pretty(pg_relation_size(s.indexrelid)) AS size
FROM pg_stat_user_indexes s JOIN pg_index i USING (indexrelid)
WHERE s.idx_scan=0 AND NOT i.indisunique ORDER BY pg_relation_size(s.indexrelid) DESC;
```
```sql
-- Manual actions
VACUUM (VERBOSE, ANALYZE) my_table;            -- after a bulk delete/update/load
ANALYZE;                                       -- after a restore or bulk load
REINDEX (VERBOSE) INDEX CONCURRENTLY my_idx;   -- bloated index, server stays usable
ALTER TABLE busy SET (autovacuum_vacuum_scale_factor=0.05);  -- tune one table, not the server

-- After a collation mismatch, IN EACH DATABASE, in this order:
REINDEX DATABASE CONCURRENTLY mydb;            -- or only the affected text indexes
ALTER DATABASE mydb REFRESH COLLATION VERSION; -- only after the rebuild succeeds
```
- Interpretation: an empty `last_autovacuum` on a tiny table is normal if it never crossed the threshold. Investigate when `n_dead_tup` is well above 50 + 20% of rows and `last_autovacuum` is old: look first for long transactions or stale slots.
- XID age climbing towards 200 million then dropping is normal. Suggested alert: 500 million (judgment), since forced vacuum should already have run.
- Tune per table only for (a) a large, heavily updated table or (b) insert-mostly data needing fresher stats. On ~22 read IOPS (section 3), more aggressive settings compete with queries.
- Plain VACUUM makes space reusable inside the table and usually does not shrink the file. VACUUM FULL/REPACK needs room for a second copy, so it is a poor choice when the disk is already nearly full.
- Unique violations found while reindexing after a collation change mean duplicates already exist; fix the data first.
- Unused-index counts are only meaningful since the last statistics reset; do not drop indexes on young statistics.

### Gaps
- No benchmark of autovacuum on an e2-micro with 30 GB pd-standard.

## 2. Disk space, WAL and logs

### Takeaway
Keep the disk below 80%. Most surprise growth is WAL retained by a failing archiver or abandoned slot. Never delete files in `pg_wal`. Growing the disk works online but is irreversible and costs about $0.04/GiB-month above 30 GiB.

### Cited Findings
**What a full disk does**
- A full data disk does not corrupt data but may block activity; a full WAL disk may cause a panic and shutdown — [Disk Full Failure, PG16](https://www.postgresql.org/docs/16/disk-full.html)
- When `pg_wal` fills: PANIC shutdown, no committed transactions lost, offline until space is freed — [Continuous Archiving](https://www.postgresql.org/docs/current/continuous-archiving.html)
- Never remove WAL by hand; take a filesystem-level backup first, then add space and fix the root cause — [Crunchy Data](https://www.crunchydata.com/blog/postgres-is-out-of-disk-and-how-to-recover-the-dos-and-donts). It calls in-place resizing a "softer don't": acceptable if it is the only option.

**Why WAL grows**
- `max_wal_size` (default 1 GB) is a soft limit, exceeded under heavy load, a failing archive command, or high `wal_keep_size` — [WAL settings](https://www.postgresql.org/docs/current/runtime-config-wal.html)
- With archiving on, old segments cannot be removed until archived; an abandoned slot has the same effect — [WAL Configuration](https://www.postgresql.org/docs/current/wal-configuration.html)
- Setting `archive_command=''` while archiving is enabled also accumulates WAL — [Continuous Archiving](https://www.postgresql.org/docs/current/continuous-archiving.html)
- `max_slot_wal_keep_size` defaults to -1 (unlimited). `idle_replication_slot_timeout` defaults to 0 (off) — [Replication settings](https://www.postgresql.org/docs/current/runtime-config-replication.html); the latter arrived in PG18 — [PG18 release notes](https://www.postgresql.org/docs/18/release-18.html)

**Logs**
- Debian's postgresql-common logrotate rule: `/var/log/postgresql/*.log`, weekly, keep 10, compress, copytruncate — [Debian source, 278+deb13u1](https://sources.debian.org/data/main/p/postgresql-common/278+deb13u1/debian/postgresql-common.logrotate)
- If using Postgres' own logging collector instead, rotation defaults are 24 hours/10 MB; fixed weekday names plus `log_truncate_on_rotation` keep seven days — [Logging settings](https://www.postgresql.org/docs/current/runtime-config-logging.html). Rotation alone does not delete old files — [Log Maintenance](https://www.postgresql.org/docs/current/logfile-maintenance.html)
- Logs can contain plaintext passwords and row data; restrict access — [Log Maintenance](https://www.postgresql.org/docs/current/logfile-maintenance.html)
- journald's persistent journal defaults to at most 10% of the filesystem, capped at 4 GB; `SystemMaxUse=` sets a limit — [journald.conf](https://man7.org/linux/man-pages/man5/journald.conf.5.html)

**Growing the disk**
- `gcloud compute disks resize DISK --size N --zone Z`. Disks cannot be shrunk; Google advises a snapshot before resizing — [Resize a Persistent Disk](https://docs.cloud.google.com/compute/docs/disks/resize-persistent-disk)
- For public images the boot partition and filesystem expand automatically, without restart; otherwise use `parted` then `resize2fs` (ext4) or `xfs_growfs` — [same page](https://docs.cloud.google.com/compute/docs/disks/resize-persistent-disk)
- If SSH fails because the boot disk is full: check serial output for "No space left on device", snapshot, restart, then stop, resize, start — [Full-disk troubleshooting](https://docs.cloud.google.com/compute/docs/troubleshooting/troubleshooting-disk-full-resize)
- Standard PD: first 30 GiB-month free, then $0.000054795/GiB-hour; billed on provisioned, not used, space — [Disk pricing](https://cloud.google.com/compute/disks-image-pricing)

### Inferences
- Cost above 30 GiB: $0.000054795 x 730 h = **about $0.04/GiB-month**; 40 GB costs about $0.40/month, 50 GB about $0.80. Because disks cannot shrink, grow in small steps. Snapshots are billed separately.
```bash
sudo -u postgres du -sh /var/lib/postgresql/*/main/pg_wal
sudo du -sh /var/log/postgresql /var/log/journal
```
```sql
SELECT count(*) AS files, pg_size_pretty(sum(size)) FROM pg_ls_waldir();
SELECT archived_count, failed_count, last_archived_time, last_failed_wal, last_failed_time FROM pg_stat_archiver;
SELECT slot_name, slot_type, active, wal_status,
       pg_size_pretty(pg_wal_lsn_diff(pg_current_wal_lsn(), restart_lsn)) AS retained
FROM pg_replication_slots;
-- only if you are sure nothing uses it:  SELECT pg_drop_replication_slot('name');
SELECT datname, pg_size_pretty(pg_database_size(oid)) FROM pg_database ORDER BY pg_database_size(oid) DESC;
SELECT relid::regclass, pg_size_pretty(pg_total_relation_size(relid)) AS total,
       pg_size_pretty(pg_indexes_size(relid)) AS indexes
FROM pg_stat_user_tables ORDER BY pg_total_relation_size(relid) DESC LIMIT 10;
```
- Suggested guardrail: `max_slot_wal_keep_size = '2GB'`. Trade-off: a slot that falls further behind is invalidated and its consumer must be rebuilt. This setting does **not** limit WAL held by a failing archiver, so archiver monitoring is still needed.
- Cap the journal (200M is a judgment):
```bash
sudo mkdir -p /etc/systemd/journald.conf.d
printf '[Journal]\nSystemMaxUse=200M\n' | sudo tee /etc/systemd/journald.conf.d/size.conf
sudo systemctl restart systemd-journald
sudo journalctl --vacuum-size=200M
```
- Weekly logrotate has no size trigger in Debian's rule, so a noisy week is unbounded. Keep statement logging selective rather than `log_statement='all'`.
- **Full-disk runbook:** (1) do not touch `pg_wal`; (2) free non-database space: `sudo apt-get clean`, `journalctl --vacuum-size=100M`, old *rotated* logs; (3) if still full, snapshot then grow the disk a few GB; (4) start Postgres and let crash recovery finish; (5) fix the archiver, slot or growth; (6) run `CHECKPOINT;` and confirm `pg_wal` shrinks.
- Optional safety margin: a ballast file, `sudo fallocate -l 500M /var/ballast`, deletable in an emergency (common practice; no source gathered).

### Gaps
- Logrotate content was checked for Debian 13's package only. Ubuntu uses the same package family but should be confirmed with `cat /etc/logrotate.d/postgresql-common`.

## 3. Memory, CPU and disk performance

### Takeaway
RAM is the tightest resource: keep swap, watch for OOM kills, keep connections and `work_mem` low. CPU is 25% of a core sustained with about 30 seconds of full burst. The disk allows roughly 22 read and 45 write IOPS at 30 GB, so "slow" often means disk or CPU throttling rather than bad Postgres settings.

### Cited Findings
**OOM and overcommit**
- If the kernel kills a Postgres child, the server typically terminates all remaining connections and recovers — [Kernel Resources](https://www.postgresql.org/docs/current/kernel-resources.html)
- The docs suggest: more swap if memory is tight; lower `shared_buffers`, `work_mem`, `hash_mem_multiplier`; fewer `max_connections`; and `vm.overcommit_memory=2`, which lowers OOM chances significantly but does not eliminate them — [Kernel Resources](https://www.postgresql.org/docs/current/kernel-resources.html)
- Under mode 2, total commit is limited to swap plus a percentage of RAM (default 50%) — [Kernel docs](https://www.kernel.org/doc/Documentation/vm/overcommit-accounting)
- Strict mode applies to everything on the VM. ClickHouse still recommends it for Postgres, yet reports SSH and sudo failing with 4.5 GiB free on a 7.5 GiB VM, and a metrics exporter hanging after a refused allocation — [ClickHouse](https://clickhouse.com/blog/lessons-from-strict-overcommit-on-postgres)
- Debian's `postgresql@.service` already sets `OOMScoreAdjust=-900` to shield the postmaster; backends reset to 0 — [Debian unit file](https://sources.debian.org/data/main/p/postgresql-common/278+deb13u1/systemd/system/postgresql@.service)

**CPU**
- e2-micro exposes 2 vCPUs, each sustained at 12.5% of CPU time (25% total). It can burst to 100% per vCPU for about 30 seconds at full use, longer at lower use (token bucket), at no extra charge — [General-purpose machines](https://docs.cloud.google.com/compute/docs/general-purpose-machines)
- `compute.googleapis.com/instance/cpu/scheduler_wait_time` measures time a vCPU was ready but not scheduled; available for E2 — [Compute metrics](https://docs.cloud.google.com/monitoring/api/metrics_gcp_c)
- CPU utilization on burstable types can read above 100% — [same page](https://docs.cloud.google.com/monitoring/api/metrics_gcp_c)

**Disk**
- Zonal pd-standard maximums: 0.75 read IOPS, 1.5 write IOPS and 0.12 MiB/s per GiB; these are limits, not guarantees, and performance scales with disk size — [Persistent Disk performance](https://docs.cloud.google.com/compute/docs/disks/performance)

### Inferences
- At 30 GiB: **22.5 read IOPS, 45 write IOPS, 3.6 MiB/s**. Reading 1 GiB takes nearly five minutes. Hence: schedule dumps, REINDEX and VACUUM off-peak and one at a time, index common queries, and keep the working set cached. Real bursts may be better; no source on pd-standard bursting was found.
- **Overcommit recommendation:** on 1 GB, keep the default (0) with swap unless deliberately tested. Mode 2 without swap gives a commit limit of only about 0.5 GB, and could break SSH or apt. With 2 GB swap and ratio 50, the limit is about 2.5 GB, which is workable. If trying it, first compare `grep -i commit /proc/meminfo`.
- Persistent nonzero `si`/`so` in vmstat means real memory pressure; merely having some swap used does not. High `wa` = disk limit; high `st` or sustained low throughput after a ~30 s burst = CPU throttling.
```bash
free -m; vmstat 5 6
awk '$1=="oom_kill"' /proc/vmstat                  # kills since boot
journalctl -k | grep -iE "out of memory|killed process"
sudo grep -h "terminated by signal 9" /var/log/postgresql/*.log
ps -eo pid,rss,comm --sort=-rss | head
```
- RSS double-counts shared buffers across backends, so do not add Postgres processes together.

### Gaps
- Whether `st` in vmstat accurately reflects E2 throttling was not confirmed; prefer `scheduler_wait_time`.
- No e2-micro-specific disk IOPS cap was found; size-based limits are far lower than typical machine limits, so they should be what binds.

## 4. Monitoring and alerts at about $0

### Takeaway
Skip the Ops Agent on a 1 GB VM by default. Use the health script, an external heartbeat, and agentless Compute metrics, which for E2 include memory and swap. **Cloud Monitoring alerting becomes chargeable no sooner than 2027-09-01** ($0.35/month per metric reference), so design for that now.

### Cited Findings
**Postgres-side**
- `pg_isready` exit codes: 0 accepting, 1 rejecting (e.g. starting), 2 no response, 3 no attempt — [pg_isready](https://www.postgresql.org/docs/current/app-pg-isready.html)
- `pg_stat_statements` needs `shared_preload_libraries` and a restart; memory use is proportional to `.max` (default 5000) and consumed whenever loaded; then `CREATE EXTENSION` per database — [pg_stat_statements](https://www.postgresql.org/docs/current/pgstatstatements.html)
- `log_min_duration_statement` is off (-1) by default; `log_checkpoints` is on; `log_temp_files` is off; `log_autovacuum_min_duration` is 10 minutes — [Logging settings](https://www.postgresql.org/docs/current/runtime-config-logging.html)

**Agentless Google metrics**
- For E2 VMs without an agent: `instance/memory/balloon/ram_used`, `ram_size`, `swap_in_bytes_count`, `swap_out_bytes_count`, plus CPU utilization and scheduler wait — [Compute metrics](https://docs.cloud.google.com/monitoring/api/metrics_gcp_c)
- **Apparent conflict:** the VM observability page says memory metrics need the Ops Agent, and its Memory and Disk Space Utilization graphs are empty without it — [Observe VMs](https://docs.cloud.google.com/compute/docs/instances/observe-monitor-vms). Likely reconciliation: that statement concerns the agent's guest metrics; the E2 balloon metrics are in Metrics Explorer. Filesystem usage needs the agent or a script.
- Google Cloud's own metrics are free — [Observability pricing](https://cloud.google.com/products/observability/pricing)

**Ops Agent**
- Uses Fluent Bit for logs and the OpenTelemetry Collector for metrics — [Ops Agent overview](https://docs.cloud.google.com/monitoring/agent/ops-agent). Logging moved into the collector process by default in 2.66.0, and for all supported pipelines in 2.72.0 — [Troubleshooting](https://docs.cloud.google.com/monitoring/agent/ops-agent/troubleshoot-run-ingest)
- No official memory footprint found. Samples: 65.3 MB + 58.3 MB in Google's [install troubleshooting output](https://docs.cloud.google.com/monitoring/agent/ops-agent/troubleshoot-install-startup); collector 126 MB + diagnostics 75 MB in a [2022 forum post](https://discuss.google.dev/t/ops-agent-version-and-compatibility/96947); 33 + 31 + 22 MB seconds after start in a [2024 forum post](https://discuss.google.dev/t/gce-memory-monitoring/160455). None is an e2-micro measurement, and all appear to predate the logging change.
- Failed exports can queue batches in memory; disk buffers are capped since 2.28.0 — [Troubleshooting](https://docs.cloud.google.com/monitoring/agent/ops-agent/troubleshoot-run-ingest)
- The Postgres integration collects backends, database size, commits/rollbacks, table size, vacuum count, WAL age and more, plus logs from `/var/log/postgresql/postgresql*.log`. It needs agent 2.21.0+ for metrics and lists support for PostgreSQL "10.18+" — [PostgreSQL integration](https://docs.cloud.google.com/monitoring/agent/ops-agent/third-party/postgresql)

**Free allotments and prices** — [Observability pricing](https://cloud.google.com/products/observability/pricing) unless noted
- Logging: 50 GiB per project per month; no retention cost within default retention — [Free features](https://docs.cloud.google.com/free/docs/free-cloud-features)
- Chargeable metrics (agent, Postgres integration, custom): first 150 MiB per billing account per month, then $0.2580/MiB.
- Uptime checks: 1 million executions per project per month free, then $0.30/1,000.
- **Alerting, starting no sooner than 2027-09-01:** $0.35/month per metric reference plus $0.50 per million points returned. No free allotment. A log-match condition counts as a metric reference. **Policies on Billing, Quota or Uptime metrics are exempt.**

**Checks and budgets**
- Public uptime checks support HTTP, HTTPS or TCP and need the target reachable from Google's checkers through the firewall — [Uptime checks](https://docs.cloud.google.com/monitoring/uptime-checks)
- Google says not to alert on `instance/uptime`; use an uptime check for availability — [Compute metrics](https://docs.cloud.google.com/monitoring/api/metrics_gcp_c)
- Default budget thresholds: 50%, 90%, 100% of actual spend; forecast triggers are available. An alerts-only budget does **not** cap spending, and reporting lags — [Budgets](https://docs.cloud.google.com/billing/docs/how-to/budgets)
- A newer "spend cap budget" can pause supported services when exceeded, until manually lifted — [Budgets](https://docs.cloud.google.com/billing/docs/how-to/budgets)
- healthchecks.io Hobbyist plan: $0/month, 20 jobs — [Pricing](https://healthchecks.io/pricing/). Append `/fail` to the ping URL to signal failure — [Docs](https://healthchecks.io/docs/signaling_failures/)

### Inferences
- **Ops Agent verdict:** roughly 100-200 MB would be 10-20% of RAM, competing with Postgres cache. Not advisable by default; reconsider on e2-small or larger. If trialing it, measure with `systemctl status 'google-cloud-ops-agent*'` and remove it if swapping begins.
- **Alert design:**

| Condition | Mechanism | Expected cost |
|---|---|---|
| VM down, Postgres down | Heartbeat goes silent, or `/fail` | $0 |
| Disk, WAL, archiver, OOM | Health script reports `/fail` | $0 |
| Public endpoint down (only if one already exists) | Uptime check plus alert | $0, exempt metric |
| Memory/CPU pressure | View Metrics Explorer; optional alert | Free now; $0.35/month each plus points from Sept 2027 at the earliest |
| Unexpected charges | Budget of e.g. $1 with email alerts | $0 (no charge found) |

- Do not open port 5432 to the internet just for an uptime check. A heartbeat is outbound only, so it needs no firewall rule.
- One uptime check per minute from six checkers is about 263,000 executions/month, within the free million.
- Avoid a spend cap as the primary protection: pausing services could take the database offline.
- `pg_stat_statements` is the one extension worth its memory; `pg_stat_statements.max = 1000` is ample here (judgment).
```conf
# /etc/postgresql/<ver>/main/conf.d/monitoring.conf
shared_preload_libraries = 'pg_stat_statements'   # restart; append if something is already listed
pg_stat_statements.max = 1000
log_min_duration_statement = 1000   # ms
log_lock_waits = on                 # default only from PG19
log_temp_files = 10240              # kB; finds work_mem spills
log_autovacuum_min_duration = 60000 # ms
```
```sql
SELECT calls, round(total_exec_time::numeric) AS total_ms, round(mean_exec_time::numeric,1) AS mean_ms,
       rows, left(query,90) AS query
FROM pg_stat_statements ORDER BY total_exec_time DESC LIMIT 10;
SELECT pg_stat_statements_reset();   -- quarterly, or after tuning

SELECT pid, usename, application_name, state, now()-xact_start AS xact_age,
       pg_blocking_pids(pid) AS blocked_by, left(query,80) AS query
FROM pg_stat_activity
WHERE backend_type='client backend' AND xact_start < now()-interval '5 minutes' ORDER BY xact_start;
-- SELECT pg_cancel_backend(pid);     -- cancel the query first
-- SELECT pg_terminate_backend(pid);  -- then end the session if needed

SELECT datname, deadlocks, temp_files, pg_size_pretty(temp_bytes) AS temp, checksum_failures,
       round(100.0*blks_hit/nullif(blks_hit+blks_read,0),1) AS cache_hit_pct
FROM pg_stat_database WHERE datname IS NOT NULL;
```

### Gaps
- No e2-micro measurement of the current Ops Agent; the verdict rests on non-representative samples.
- Whether Compute Engine supports spend cap budgets was not verified (the linked page could not be retrieved).
- It is not confirmed that the balloon metrics are populated on every e2-micro image; check Metrics Explorer.

## 5. Operational hygiene

### Takeaway
Google live-migrates E2 VMs, so host maintenance is nearly invisible; keep automatic restart on and confirm Postgres starts at boot. Prevent one stuck client from harming the server using per-role timeouts and connection limits.

### Cited Findings
**Google maintenance**
- E2 VMs can only live migrate during host maintenance, unless Spot/preemptible — [Host maintenance options](https://docs.cloud.google.com/compute/docs/instances/setting-vm-host-options)
- Live migration does not reboot the VM or change its properties; disruption is typically much less than 1 second — [Live migration](https://docs.cloud.google.com/compute/docs/instances/live-migration-process)
- After a host crash, automatic restart (on by default) typically completes within 3 minutes of detection, up to 5.5 — [Host events](https://docs.cloud.google.com/compute/docs/instances/host-maintenance-overview)

**systemd**
- Debian's unit deliberately leaves `Restart=on-failure` commented out: it interferes with `pg_ctlcluster stop`, and the postmaster restarts itself after most problems — [Debian unit file](https://sources.debian.org/data/main/p/postgresql-common/278+deb13u1/systemd/system/postgresql@.service) (same in the Debian 12 package)
- `restart_after_crash` is on by default and reinitializes the server after a backend crash — [Error handling settings](https://www.postgresql.org/docs/current/runtime-config-error-handling.html)

**Timeouts and connections**
- `statement_timeout`, `lock_timeout`, `transaction_timeout` and `idle_in_transaction_session_timeout` all default to 0 (off). The docs advise against setting the first three in `postgresql.conf` because they affect all sessions; `lock_timeout` should be lower than `statement_timeout` — [Client settings](https://www.postgresql.org/docs/current/runtime-config-client.html)
- `idle_session_timeout` can upset connection poolers — [Client settings](https://www.postgresql.org/docs/current/runtime-config-client.html)
- `max_connections` is typically 100 by default; raising it raises shared memory use; changing it needs a restart — [Connection settings](https://www.postgresql.org/docs/current/runtime-config-connection.html)

**Passwords**
- `ALTER ROLE ... PASSWORD` sends cleartext that may be logged; psql's `\password` avoids this — [ALTER ROLE](https://www.postgresql.org/docs/current/sql-alterrole.html)
- MD5 passwords are deprecated and will be removed in a future release; move to SCRAM by setting `password_encryption`, resetting passwords, and updating `pg_hba.conf` — [Password authentication](https://www.postgresql.org/docs/current/auth-password.html)
- PG19 warns on login when a `VALID UNTIL` password is within 7 days of expiry — [Connection settings](https://www.postgresql.org/docs/current/runtime-config-connection.html)

### Inferences
```sql
-- Per-role limits for the application (values are starting points)
ALTER ROLE app CONNECTION LIMIT 10;
ALTER ROLE app SET statement_timeout = '30s';
ALTER ROLE app SET lock_timeout = '5s';
ALTER ROLE app SET idle_in_transaction_session_timeout = '60s';
-- Server-wide safety net; the docs carry no warning against this one
ALTER SYSTEM SET idle_in_transaction_session_timeout = '10min';
SELECT pg_reload_conf();

-- Monthly access review
SELECT rolname, rolsuper, rolcreaterole, rolcreatedb, rolreplication, rolbypassrls, rolconnlimit, rolvaliduntil
FROM pg_roles WHERE rolcanlogin ORDER BY 1;
SELECT rolname, left(rolpassword,13) AS hash_type   -- expect SCRAM-SHA-256
FROM pg_authid WHERE rolcanlogin AND rolpassword IS NOT NULL;
SELECT line_number, type, database, user_name, address, auth_method, error FROM pg_hba_file_rules;
-- Config sanity
SELECT name, setting FROM pg_settings WHERE pending_restart;
SELECT sourcefile, name, error FROM pg_file_settings WHERE error IS NOT NULL;
```
- Role settings apply to **new** sessions only; reconnect or restart the application.
- Keep timeouts off the roles used for backups, migrations and maintenance: a 30 s `statement_timeout` would kill a dump or REINDEX.
- Do not enable systemd `Restart=` on Debian/Ubuntu. Rely on the postmaster's own recovery plus the heartbeat; a crash loop on a full disk is not fixed by restarting.
- Rotate passwords on exposure, on a person/device leaving, or on a fixed schedule if preferred; no Postgres source gathered mandates an interval. Use `\password app`, update the app secret, reconnect, then verify.
- **Reboot drill:**
```bash
gcloud compute instances describe VM --zone ZONE --format="yaml(scheduling)"   # MIGRATE, automaticRestart: true
systemctl is-enabled postgresql pg-health.timer
pg_lsclusters
sudo systemctl stop postgresql && sudo reboot
# afterwards
pg_isready && pg_lsclusters && swapon --show && systemctl --failed
```
- **Alert drill:** stop Postgres briefly, run `sudo systemctl start pg-health.service`, confirm the message arrives, then start Postgres.
```sql
-- Quarterly index integrity check; run off-peak (reads every index page). Tested on PG14.
CREATE EXTENSION IF NOT EXISTS amcheck;
SELECT c.oid::regclass, bt_index_check(c.oid)
FROM pg_index i JOIN pg_class c ON c.oid=i.indexrelid JOIN pg_am am ON am.oid=c.relam
WHERE am.amname='btree' AND i.indisvalid AND c.relpersistence='p';
```

### Gaps
- Ubuntu's unit file was not fetched separately; confirm with `systemctl cat postgresql@<ver>-main`.
- The guide should state which Postgres major it targets: defaults differ between PG18 and PG19 (`log_lock_waits`, JIT, wraparound warning point, REPACK).
- Free-tier and pricing facts were read on 2027-01-01 and can change; the alerting date is stated by Google as "no sooner than".
