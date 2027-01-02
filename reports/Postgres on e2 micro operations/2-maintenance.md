# 2. Maintain Postgres

Part of [Postgres on e2 micro operations](../Postgres%20on%20e2%20micro%20operations.md). Do [1. Setup](1-setup.md) and [4. Backup](4-backup.md) first.

## Overview

A small Postgres mostly looks after itself. A built-in process, autovacuum, clears out dead rows and refreshes statistics; Debian rotates the logs. Your job is to check that this is happening, and to hear about it when something breaks.

You will install a health check that runs every 10 minutes and pings healthchecks.io, the same service that watches your backups. A second script reviews the slower trends every week and emails you only if something needs attention. After that, expect about fifteen minutes a month. What most often takes a small server down is a **full disk** or **running out of memory**, so most checks look at those.

The health script and the SQL here ran on a local Postgres 14.5, except the collation check, which needs version 15 or later. The Linux-only parts (memory-kill counter, systemd units, gcloud commands) have not been run on a VM. The schedule is a judgement for a hobby app, not a published standard.

## Prerequisites

- [Setup](1-setup.md) is finished, and the `pg-backup` heartbeat from [Backup](4-backup.md) is green.

**Laptop variables**

```bash
setopt interactivecomments 2>/dev/null || true
export PROJECT_ID=your-project-id
export REGION=us-central1
export ZONE=us-central1-a
export VM=pg-vm
gcloud config set project "$PROJECT_ID"
```

Unless a step says otherwise, run commands on the **VM**, after logging in with `gcloud compute ssh "$VM" --zone="$ZONE" --tunnel-through-iap`.

## One-time setup

### 1. Record slow queries and lock waits

```bash
sudo tee /etc/postgresql/18/main/conf.d/20-monitoring.conf > /dev/null <<'CONF'
shared_preload_libraries = 'pg_stat_statements'
pg_stat_statements.max = 1000
log_min_duration_statement = 1000     # ms: log queries slower than 1 second
log_lock_waits = on
log_temp_files = 10240                # kB: queries that spill more than 10 MB to disk
log_autovacuum_min_duration = 60000   # ms: cleanups slower than 1 minute
CONF
sudo systemctl restart postgresql@18-main
sudo -u postgres psql -d postgres -c 'CREATE EXTENSION IF NOT EXISTS pg_stat_statements'
```

**Why:** When the app feels slow, this tells you which query is to blame. The extension goes in the `postgres` database, where it still sees every database, so that it does not clutter `appdb`. These log settings do not record every query, but logs can still contain your data.

**Check:** `sudo -u postgres psql -d postgres -c 'select count(*) from pg_stat_statements'` returns a number.

### 2. Cap the system log

```bash
sudo mkdir -p /etc/systemd/journald.conf.d
printf '[Journal]\nSystemMaxUse=200M\n' | sudo tee /etc/systemd/journald.conf.d/size.conf
sudo systemctl restart systemd-journald
```

**Why:** The boot disk is only 10 GB, and by default the log may use a tenth of it.

### 3. Create the heartbeat (browser)

In healthchecks.io create a check named `pg-health` with a period of **10 minutes** and a grace time of **20 minutes**. Copy its ping URL. Keep it separate from `pg-backup`.

**Why:** The VM calls out every 10 minutes. If it stops calling, or reports a problem, you get an email. No inbound port is needed.

### 4. Install the health check

```bash
sudo tee /usr/local/bin/pg-health > /dev/null <<'SCRIPT'
#!/usr/bin/env bash
# PostgreSQL health check. Runs as OS user postgres.
set -uo pipefail
DISK_WARN=${DISK_WARN:-80}; WAL_WARN_MB=${WAL_WARN_MB:-2048}
STATE=${STATE_DIRECTORY:-/var/lib/pg-health}; HC_URL=${HC_URL:-}
problems=()
q() { PGCONNECT_TIMEOUT=5 psql -XAtq -d postgres -c "SET statement_timeout='20s'" -c "$1"; }
over() { # over "label" value limit
  if ! [[ $2 =~ ^[0-9]+$ ]]; then problems+=("$1: check failed")
  elif (( $2 > $3 )); then problems+=("$1: $2 (limit $3)"); fi
}
disk() { df -P "$1" | awk 'NR==2 {sub("%","",$5); print $5}'; }

over "boot disk used %" "$(disk /)" "$DISK_WARN"
over "data disk used %" "$(disk /var/lib/postgresql)" "$DISK_WARN"
if pg_isready -q -t 5; then
  over "pg_wal MB"            "$(q "SELECT coalesce(sum(size),0)::bigint/1048576 FROM pg_ls_waldir()")" "$WAL_WARN_MB"
  over "inactive slots"       "$(q "SELECT count(*) FROM pg_replication_slots WHERE NOT active")" 0
  over "max XID age"          "$(q "SELECT max(age(datfrozenxid)) FROM pg_database")" 500000000
  over "transactions >15 min" "$(q "SELECT count(*) FROM pg_stat_activity WHERE backend_type='client backend' AND xact_start < now()-interval '15 minutes'")" 0
  over "checksum failures"    "$(q "SELECT coalesce(sum(checksum_failures),0) FROM pg_stat_database")" 0
  over "connections % of max" "$(q "SELECT 100*count(*)/current_setting('max_connections')::int FROM pg_stat_activity WHERE backend_type='client backend'")" 80
else
  problems+=("pg_isready: server not accepting connections")
fi
# oom_kill counts kills since boot; report only when it has grown since the last run
oom=$(awk '$1=="oom_kill" {print $2}' /proc/vmstat); last=$(cat "$STATE/oom_last" 2>/dev/null || echo 0)
(( ${oom:-0} > last )) && problems+=("out-of-memory kills since last run: $((oom-last))")
echo "${oom:-0}" > "$STATE/oom_last"

rc=0
if ((${#problems[@]})); then printf 'PROBLEM: %s\n' "${problems[@]}"; rc=1; else echo OK; fi
if [[ -n $HC_URL ]]; then curl -fsS -m 10 --retry 3 -o /dev/null "$HC_URL/$rc" || true; fi
exit "$rc"
SCRIPT
sudo chmod 755 /usr/local/bin/pg-health

echo 'HC_URL=https://hc-ping.com/your-pg-health-uuid' | sudo tee /etc/pg-health.env > /dev/null   # edit this
sudo chmod 600 /etc/pg-health.env

sudo tee /etc/systemd/system/pg-health.service > /dev/null <<'UNIT'
[Unit]
Description=PostgreSQL health check

[Service]
Type=oneshot
User=postgres
Group=postgres
EnvironmentFile=/etc/pg-health.env
StateDirectory=pg-health
ExecStart=/usr/local/bin/pg-health
UNIT

sudo tee /etc/systemd/system/pg-health.timer > /dev/null <<'UNIT'
[Unit]
Description=Run the PostgreSQL health check every 10 minutes

[Timer]
OnCalendar=*:0/10

[Install]
WantedBy=timers.target
UNIT

sudo systemctl daemon-reload
sudo systemctl enable --now pg-health.timer
sudo systemctl start pg-health.service
journalctl -u pg-health -n 10 --no-pager
```

**Why:** It watches the things that quietly get worse: disk use, leftover change logs, stuck transactions, memory kills, connections and data corruption.

**Check:** the log says `OK` and the healthchecks.io check turns green.

### 5. Prove that the alarm rings

This stops the database for a moment.

```bash
sudo systemctl stop postgresql@18-main
sudo systemctl start pg-health.service      # expected to fail
# wait for the email, then:
sudo systemctl start postgresql@18-main
sudo systemctl start pg-health.service
```

**Why:** An alert that has never fired is only a guess.

### 6. Install the weekly review

In healthchecks.io create a third check named `pg-weekly` with a period of **1 week** and a grace time of **1 day**. Then, under **Account Settings > Email Reports**, turn on daily reminders for checks that are down.

```bash
sudo tee /usr/local/bin/pg-weekly > /dev/null <<'SCRIPT'
#!/usr/bin/env bash
# Weekly PostgreSQL review. Runs as OS user postgres. Sends counts and table names, never row data.
set -uo pipefail
STATE=${STATE_DIRECTORY:-/var/lib/pg-weekly}; HC_URL=${HC_URL:-}; DB=${DB:-appdb}
DATA_DIR=${DATA_DIR:-/var/lib/postgresql}; LOG_DIR=${LOG_DIR:-/var/log/postgresql}
PROC=${PROC:-/proc}; REBOOT_FILE=${REBOOT_FILE:-/var/run/reboot-required}
problems=(); info=()
q() { PGCONNECT_TIMEOUT=5 psql -XAtq -v ON_ERROR_STOP=1 -d "$DB" -c "SET statement_timeout='60s'" -c "$1"; }
over() { # over "label" value limit
  if ! [[ $2 =~ ^-?[0-9]+$ ]]; then problems+=("$1: check failed"); return; fi
  info+=("$1: $2 (limit $3)")
  if (( $2 > $3 )); then problems+=("$1: $2 (limit $3)"); fi
}
disk() { df -P "$1" | awk 'NR==2 {sub("%","",$5); print $5}'; }

# Values saved by the previous run. Missing on the first run.
last_run=''; last_boot=''; last_swap=0; last_wait=0; last_cpu=0; last_disk=''
if [[ -r $STATE/last ]]; then read -r last_boot last_swap last_wait last_cpu last_disk last_run < "$STATE/last"; fi
[[ -n $last_run ]] || last_run=$(date -d '7 days ago' '+%F %T')
now=$(date '+%F %T')

# 1. Disk space and growth
data=$(disk "$DATA_DIR")
over "boot disk used %" "$(disk /)" 70
over "data disk used %" "$data" 70
if [[ $data =~ ^[0-9]+$ && $last_disk =~ ^[0-9]+$ ]]; then
  over "data disk growth, % points" "$((data - last_disk))" 10
fi

# 2. Memory and disk pressure since the last run (or since boot, if it rebooted)
boot=$(cat "$PROC/sys/kernel/random/boot_id")
swap=$(awk '$1=="pswpin" || $1=="pswpout" {s+=$2} END {printf "%.0f", s*4/1024}' "$PROC/vmstat")
read -r iowait cpu < <(awk '$1=="cpu" {for (i=2;i<=9;i++) t+=$i; printf "%.0f %.0f\n", $6, t}' "$PROC/stat")
if [[ $boot != "$last_boot" ]]; then last_swap=0; last_wait=0; last_cpu=0; fi
over "MB moved to or from swap" "$((swap - last_swap))" 5120
if (( cpu > last_cpu )); then
  over "% of time waiting for disk" "$((100 * (iowait - last_wait) / (cpu - last_cpu)))" 20
fi

# 3. Failed jobs, and errors in the Postgres log
if failed=$(systemctl list-units --state=failed --plain --no-legend --no-pager); then
  failed=$(awk '{printf "%s ", $1}' <<<"$failed")
  if [[ -n ${failed// /} ]]; then problems+=("failed services: $failed"); fi
else
  problems+=("failed services: check failed")
fi
if logs=$(find "$LOG_DIR" -type f -name 'postgresql-*' -mtime -9 -exec gzip -cdf {} + |
  awk -v since="$last_run" '
    ($1 " " $2) < since || $1 !~ /^[0-9][0-9][0-9][0-9]-/ {next}
    /terminating connection due to|the database system is (starting up|shutting down|not yet accepting)/ {next}
    / PANIC: /{p++; next} / FATAL: /{f++; next} / ERROR: /{e++}
    END {print p+0, f+0, e+0}'); then
  read -r panic fatal error <<<"$logs"
  over "PANIC lines in log" "$panic" 0
  over "FATAL lines in log" "$fatal" 5
  over "ERROR lines in log" "$error" 50
else
  problems+=("Postgres log: check failed")
fi

# 4. A pending reboot that has waited for more than a monthly cycle
up_days=$(awk '{print int($1/86400)}' "$PROC/uptime")
info+=("days since reboot: $up_days")
if [[ -e $REBOOT_FILE ]] && (( up_days > 35 )); then problems+=("reboot pending, last one was $up_days days ago"); fi

# 5. Is autovacuum keeping up? It normally starts at 50 rows + 20% of the table.
if pg_isready -q -t 5; then
  if lag=$(q "SELECT coalesce(string_agg(format('%s (%s dead, %s live)', relname, n_dead_tup, n_live_tup), ', '), '')
              FROM pg_stat_user_tables WHERE n_dead_tup > 1000 + 0.5 * n_live_tup"); then
    if [[ -n $lag ]]; then problems+=("cleanup is behind on: $lag"); fi
  else
    problems+=("autovacuum: check failed")
  fi
  info+=("database size: $(q "SELECT pg_size_pretty(pg_database_size(current_database()))")")
  info+=("largest tables: $(q "SELECT string_agg(relname || ' ' || size, ', ') FROM (SELECT relname, pg_size_pretty(pg_total_relation_size(relid)) AS size FROM pg_stat_user_tables ORDER BY pg_total_relation_size(relid) DESC LIMIT 5) t")")
else
  problems+=("server not accepting connections")
fi

echo "$boot $swap $iowait $cpu ${data:-unknown} $now" > "$STATE/last"

rc=0
if ((${#problems[@]})); then rc=1; fi
report=$(
  if ((rc)); then printf 'PROBLEM: %s\n' "${problems[@]}"; else echo "OK: nothing needs attention"; fi
  printf '\nSince %s:\n' "$last_run"; printf '  %s\n' "${info[@]}"
)
printf '%s\n' "$report"
if [[ -n $HC_URL ]]; then
  curl -fsS -m 10 --retry 3 -o /dev/null --data-binary "$report" "$HC_URL/$rc" || echo "could not send the report" >&2
fi
exit "$rc"
SCRIPT
sudo chmod 755 /usr/local/bin/pg-weekly

echo 'HC_URL=https://hc-ping.com/your-pg-weekly-uuid' | sudo tee /etc/pg-weekly.env > /dev/null   # edit this
sudo chmod 600 /etc/pg-weekly.env

sudo tee /etc/systemd/system/pg-weekly.service > /dev/null <<'UNIT'
[Unit]
Description=Weekly PostgreSQL review

[Service]
Type=oneshot
User=postgres
Group=postgres
EnvironmentFile=/etc/pg-weekly.env
StateDirectory=pg-weekly
ExecStart=/usr/local/bin/pg-weekly
UNIT

sudo tee /etc/systemd/system/pg-weekly.timer > /dev/null <<'UNIT'
[Unit]
Description=Run the PostgreSQL review every Monday

[Timer]
OnCalendar=Mon *-*-* 10:00:00 UTC
Persistent=true

[Install]
WantedBy=timers.target
UNIT

sudo systemctl daemon-reload
sudo systemctl enable --now pg-weekly.timer
sudo systemctl start pg-weekly.service
journalctl -u pg-weekly -n 30 --no-pager
```

**Why:** `pg-health` catches emergencies. This looks for slow trends, such as growing disk use, swapping and repeated errors, so you do not have to remember to. It is a separate job because these need a week of history, and a minor trend should not hide a real outage.

**Check:** the log starts with `OK`, and the healthchecks.io check is green with the report in its Events list. Then test the email:

```bash
sudo systemd-run --wait -p User=postgres -p EnvironmentFile=/etc/pg-weekly.env -p StateDirectory=pg-weekly \
  -E DATA_DIR=/nonexistent /usr/local/bin/pg-weekly     # expected to fail
# wait for the email, then:
sudo systemctl start pg-weekly.service
```

The healthchecks.io docs do not say whether the email itself includes the report. If yours does not, open the check's Events list or read the log on the VM. The report contains counts and table names, never row data or log text, because it passes through an outside service.

The script was run on a local Postgres 14.5 with the Linux system files, `systemctl` and the ping faked. It has not run on Debian, and the limits are judgements. Change them in the script if they turn out too noisy.

## Routine checks

### Weekly (automatic)

`pg-weekly` runs every Monday and you hear from it only if something needs attention. It also alerts you if it does not run at all.

| The report says | What to do |
|---|---|
| `boot disk` or `data disk` over the limit | [The data disk is filling up](#the-data-disk-is-filling-up) |
| `MB moved to or from swap` | [Postgres was killed for memory](#postgres-was-killed-for-memory): the same fixes apply |
| `time waiting for disk` | [The app is slow](#the-app-is-slow) |
| `failed services` | `systemctl status NAME`, then `journalctl -u NAME -n 50` |
| `PANIC`, `FATAL` or `ERROR lines` | Read them with the command below. Repeated password failures that are not yours are a warning sign |
| `reboot pending` | [Updates, part B](5-updates.md#part-b-operating-system-updates-monthly) |
| `cleanup is behind` | Look for a [stuck transaction](#something-is-stuck), then run `VACUUM (ANALYZE) table_name;` |
| `check failed` | That test could not run. The reason is in `journalctl -u pg-weekly -n 50` |

```bash
journalctl -u pg-weekly -n 30 --no-pager      # the latest report
sudo sh -c 'grep -hE "FATAL|PANIC|ERROR" /var/log/postgresql/*.log | tail -20'
```

After fixing something, run `sudo systemctl start pg-weekly.service` to clear the alert. Each run covers the time since the previous one.

### Monthly (15 minutes)

1. **Install updates and reboot:** [5. Updates](5-updates.md). *Why: security fixes now arrive every two months.*
2. **Check the bill:** Billing > Reports should show $0. *Why: free-tier mistakes are small but permanent until noticed.*
3. **Look at the slowest queries:** *Why: one missing index can use up this VM's whole disk allowance.*

   ```bash
   sudo -u postgres psql -d postgres -c "SELECT calls, round(total_exec_time::numeric) AS total_ms, round(mean_exec_time::numeric,1) AS mean_ms, left(query,90) AS query FROM pg_stat_statements ORDER BY total_exec_time DESC LIMIT 10"
   ```

4. **Look for broken indexes, sort-order mismatches and settings waiting for a restart.** All three should return no rows. *Why: these fail silently.*

   ```bash
   sudo -u postgres psql -d appdb <<'SQL'
   SELECT indexrelid::regclass AS invalid_index FROM pg_index WHERE NOT indisvalid;
   SELECT datname AS collation_mismatch FROM pg_database
   WHERE datcollversion IS DISTINCT FROM pg_database_collation_actual_version(oid);
   SELECT name AS pending_restart FROM pg_settings WHERE pending_restart;
   SQL
   ```

   For a broken index, see [Migration](3-migration.md#troubleshooting-and-rollback). For a mismatch, see [Updates](5-updates.md#part-b-operating-system-updates-monthly).

### Quarterly (30 minutes)

1. **Do the [restore drill](4-backup.md#restore-drill-laptop-about-15-minutes).** *Why: it is the only proof that your backups work.*
2. **Repeat the alarm tests** from steps 5 and 6 above.
3. **Check the indexes for corruption.** This reads every index, so run it when you are not using the app. No errors means they are healthy.

   ```bash
   sudo -u postgres psql -d appdb <<'SQL'
   CREATE SCHEMA IF NOT EXISTS extras;
   CREATE EXTENSION IF NOT EXISTS amcheck SCHEMA extras;
   SELECT c.oid::regclass AS index, extras.bt_index_check(c.oid)
   FROM pg_index i JOIN pg_class c ON c.oid = i.indexrelid JOIN pg_am am ON am.oid = c.relam
   WHERE am.amname = 'btree' AND i.indisvalid AND c.relpersistence = 'p';
   SQL
   ```

4. **Skim the [free-tier page](https://docs.cloud.google.com/free/docs/free-cloud-features)** for changes.

## When something goes wrong

If the VM is off or unreachable, or Postgres does not start, see [6. Stop the VM, and recover](6-stop-and-recover.md).

### The data disk is filling up

**Never delete anything in `pg_wal`.** It looks like logs, but it is the record Postgres needs to recover. Removing files there can destroy the database.

1. Find what is growing:

   ```bash
   sudo du -xh --max-depth=3 /var/lib/postgresql | sort -h | tail -10
   sudo -u postgres psql -c "select slot_name, active from pg_replication_slots"
   ```

2. If it is ordinary data, delete rows you no longer need, or grow the disk. If `pg_wal` is large, look for an abandoned replication slot; this design uses none.
3. To grow the disk, take a backup if Postgres still runs, then:

   ```bash
   # Laptop. Irreversible: disks can grow but never shrink.
   gcloud compute disks resize pg-data --size=25GB --zone="$ZONE"
   ```

   ```bash
   # VM: this disk has no partitions, so only the filesystem needs to grow
   sudo resize2fs /dev/disk/by-id/google-pg-data
   df -h /var/lib/postgresql
   ```

   Every GB above the free 30 costs [about $0.04 a month](https://cloud.google.com/compute/disks-image-pricing), so 5 GB more is about $0.20.
4. Start Postgres if it stopped: `sudo systemctl start postgresql@18-main`. It recovers by itself.

If the **boot** disk is full instead, Postgres data is safe. Free space with `sudo apt-get clean` and `sudo journalctl --vacuum-size=100M`.

### Something is stuck

```bash
sudo -u postgres psql -c "SELECT pid, usename, state, now()-xact_start AS age, pg_blocking_pids(pid) AS blocked_by, left(query,80) AS query FROM pg_stat_activity WHERE backend_type='client backend' AND xact_start IS NOT NULL ORDER BY xact_start"
```

Ask a query to stop with `select pg_cancel_backend(PID);`. If that fails, close its session with `select pg_terminate_backend(PID);`. An open transaction blocks both migrations and cleanup.

### Postgres was killed for memory

```bash
journalctl -k | grep -iE "out of memory|killed process"
```

Postgres normally restarts itself. If it happens again, lower `shared_buffers` to `128MB` in `10-e2-micro.conf` and restart. Look for a large query in the slow-query list.

### The app is slow

The VM has a quarter of a CPU core for sustained work, plus bursts of about 30 seconds. At 30 GB the disks allow about 22 reads and 45 writes per second, so reading 1 GB can take five minutes. Look for a missing index before touching Postgres settings.

### After a large delete or import

Run `VACUUM (ANALYZE) my_table;`. Do not use `VACUUM FULL` as routine care: it locks the table and needs space for a second copy.

### A password may have leaked

Run `\password app_rw` in `sudo -u postgres psql` on the VM, then on the laptop:

```bash
read -rs PW && printf %s "$PW" | gcloud secrets versions add db-app-password --data-file=- ; unset PW
gcloud run services update backend --region="$REGION" --update-secrets=DB_PASSWORD=db-app-password:2
# once the app works:
gcloud secrets versions destroy 1 --secret=db-app-password
```

Use the version number that the first command prints. The app cannot open new connections between the two changes. Destroy old versions, because disabled ones still [count towards the free six](https://cloud.google.com/secret-manager/pricing).

## What to leave alone

- **Autovacuum:** keep it on, with default triggers.
- **Automatic service restarts:** Debian leaves systemd's `Restart=` off for Postgres [on purpose](https://salsa.debian.org/postgresql/postgresql-common/-/raw/master/systemd/system/postgresql@.service).
- **Google's Ops Agent:** published samples suggest 100-200 MB of memory, too much here. Basic CPU and memory graphs exist without it. Cloud Monitoring alerts also [become chargeable](https://cloud.google.com/products/observability/pricing) no sooner than 2027-09-01.

## Sources

[Routine vacuuming](https://www.postgresql.org/docs/18/routine-vacuuming.html) · [Autovacuum settings](https://www.postgresql.org/docs/current/runtime-config-autovacuum.html) · [Full disk](https://www.postgresql.org/docs/16/disk-full.html) · [What to do and not do when out of disk](https://www.crunchydata.com/blog/postgres-is-out-of-disk-and-how-to-recover-the-dos-and-donts) · [Memory and the OOM killer](https://www.postgresql.org/docs/18/kernel-resources.html) · [pg_stat_statements](https://www.postgresql.org/docs/current/pgstatstatements.html) · [amcheck](https://www.postgresql.org/docs/current/amcheck.html) · [Resize a disk](https://docs.cloud.google.com/compute/docs/disks/resize-persistent-disk) · [Disk performance](https://docs.cloud.google.com/compute/docs/disks/performance) · [e2-micro CPU](https://docs.cloud.google.com/compute/docs/general-purpose-machines) · [healthchecks.io](https://healthchecks.io/docs/signaling_failures/) · [journald limits](https://man7.org/linux/man-pages/man5/journald.conf.5.html) · [Log maintenance](https://www.postgresql.org/docs/current/logfile-maintenance.html)
