# 5. Update Postgres and the operating system

Part of [Postgres on e2 micro operations](../Postgres%20on%20e2%20micro%20operations.md). Needs [1. Setup](1-setup.md) and [4. Backup](4-backup.md).

## Overview

| Part | What | How often | Downtime |
|---|---|---|---|
| A | **Postgres minor update**, such as 18.7 to 18.8: bug and security fixes, same data format | Every two months | Probably under two minutes |
| B | **Operating system updates** and a reboot | Monthly | A few minutes |
| C | **Postgres major upgrade**, such as 18 to 19: new features, new data format | Every one to four years | Minutes; time the rehearsal |
| D | **New Debian release** | By about 2028 | Minutes, on a new VM |

Scheduled minor releases in 2027 are on **11 Feb, 8 Apr, 10 Jun, 12 Aug, 14 Oct and 9 Dec** ([roadmap](https://www.postgresql.org/developer/roadmap/)). Put them in your calendar and update within about a week: recent ones fixed serious security holes. Combine parts A and B in one sitting.

None of this was run on a real VM. The commands come from the official docs, manual pages and package source. Downtimes are estimates.

## Prerequisites

- A working backup and a recent [restore drill](4-backup.md#restore-drill-laptop-about-15-minutes).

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

Commands run on the **VM** unless marked otherwise.

---

# Part A: Postgres minor updates (every two months)

### 1. Read the release notes

Open the [18.x release notes](https://www.postgresql.org/docs/18/release.html) and read "Migration to Version 18.x" for every version since yours.

**Why:** Usually there is nothing to do, but 18.2, 18.6 and 18.7 each asked some users to rebuild certain indexes. Updating stops new damage; it does not repair old indexes. A fresh install of 18.7 or later has nothing to catch up on.

### 2. Back up first

```bash
sudo systemctl start pg-backup.service && echo "backup OK"
```

**Why:** It is the only way back if data is damaged. Stop here if it does not print `backup OK`.

### 3. Note the current version and preview the update

```bash
dpkg-query -W -f='${Package} ${Version}\n' postgresql-18 postgresql-client-18
sudo apt-get update
apt-get -s install --only-upgrade postgresql-18 postgresql-client-18
```

**Why:** `-s` only simulates. Save the version shown, because a rollback needs it. Stop if the preview wants to **remove** something or install `postgresql-19`.

### 4. Install it

```bash
sudo apt-get install --only-upgrade postgresql-18 postgresql-client-18 \
  postgresql-common postgresql-client-common libpq5
```

**Why:** The package stops Postgres, replaces it and starts it again. The backend's connections drop. Go's `database/sql` [retries on a new connection](https://pkg.go.dev/database/sql/driver) when the driver reports a dead one; if an error appears, reload the app.

### 5. Check it

```bash
pg_lsclusters
sudo -u postgres psql -c 'select version()'
sudo tail -n 30 /var/log/postgresql/postgresql-18-main.log
```

**Why:** The new version must be *running*, not only installed. Then open the app and load some data.

### 6. Do any follow-up from step 1

If the notes name an index type that you use, run `REINDEX INDEX CONCURRENTLY index_name;`. Then bring any extensions up to date. This lists the ones that are behind:

```bash
for db in postgres appdb; do
  sudo -u postgres psql -d "$db" -c "select name, installed_version, default_version from pg_available_extensions where installed_version <> default_version"
done
```

For each one, run `ALTER EXTENSION name UPDATE;` in that database.

**Why:** An extension has a part inside the database that the package does not update.

### Rollback

Minor versions share the same data format, so you can go back. Use the version you saved in step 3:

```bash
apt-cache madison postgresql-18        # versions still available
sudo apt-get install --allow-downgrades postgresql-18=OLD_VERSION postgresql-client-18=OLD_VERSION
sudo apt-mark hold postgresql-18 postgresql-client-18
```

Once a fixed release is out, run `sudo apt-mark unhold postgresql-18 postgresql-client-18`. A forgotten hold blocks security fixes. Versions no longer listed are kept in the [PGDG archive](https://apt-archive.postgresql.org/).

**Why not automate this?** Debian's automatic updates [skip third-party repositories](https://github.com/mvo5/unattended-upgrades/blob/master/README.md) such as PGDG. By hand, you choose the time and can do the follow-up. If you know that you will not keep up, automatic updates are safer than none; see that README.

---

# Part B: Operating system updates (monthly)

Google's Debian image [installs Debian security fixes daily](https://docs.cloud.google.com/compute/docs/images/os-details), but it never reboots by itself. You do the rest.

### 1. Check that automatic fixes are working

```bash
systemctl is-enabled unattended-upgrades
sudo tail -n 20 /var/log/unattended-upgrades/unattended-upgrades.log
```

**Why:** They can fail silently, for example if IPv6 stops working.

### 2. Back up, then install everything else

```bash
sudo systemctl start pg-backup.service && echo "backup OK"
sudo apt-get update && sudo apt-get upgrade
```

**Why:** This picks up fixes that are not security fixes. **It also updates Postgres**, so do part A first if a minor release is waiting.

### 3. Reboot

```bash
sudo reboot
```

**Why:** A new kernel, and new system libraries inside running programs, take effect only after a restart.

### 4. Check it

```bash
findmnt /var/lib/postgresql; swapon --show; pg_lsclusters; systemctl --failed
sudo systemctl start pg-health.service && echo healthy
```

Then check text sorting. No rows is the normal result:

```bash
sudo -u postgres psql -c "select datname from pg_database where datcollversion is distinct from pg_database_collation_actual_version(oid)"
```

**Why:** If a system library changes how text is sorted, text indexes can give wrong answers. If a database is listed, rebuild **first** and only then clear the warning, because the second command does not check your work:

```sql
-- connected to the listed database, as postgres
REINDEX DATABASE CONCURRENTLY appdb;
ALTER DATABASE appdb REFRESH COLLATION VERSION;
```

### Rollback

If the VM does not come back, read the boot log from the laptop:

```bash
gcloud compute instances get-serial-port-output "$VM" --zone="$ZONE" | tail -50
```

If you cannot repair it, build a new VM and restore: [Part B of the migration doc](3-migration.md#part-b-move-the-whole-database-to-another-vm).

---

# Part C: Postgres major upgrade (example: 18 to 19)

There is no hurry: 18 is supported until November 2030. Waiting for 19.1 or later is sensible, and you may skip versions. Replace `19` throughout if you go further.

Debian's `pg_upgradecluster` copies your data into a **new** cluster beside the old one, then gives the new one port 5432. The old one stays on disk, stopped, as your way back.

### 1. Read the notes and rehearse (Laptop)

Read the release notes of every major version that you cross. Then do the [restore drill](4-backup.md#restore-drill-laptop-about-15-minutes) with `postgres:19` in place of `postgres:18`, and run your app's tests against it.

**Why:** Incompatibilities turn up where they cost nothing. The drill does not test the upgrade tool, your config or the 1 GB memory limit.

### 2. Bring the VM up to date and check free space

Do part A, then:

```bash
df -h / /var/lib/postgresql
sudo -u postgres psql -c "select pg_size_pretty(sum(pg_database_size(oid))) as total from pg_database"
free -h
```

**Why:** Both copies live on the data disk, because `19/main` is created under the same `/var/lib/postgresql` mount. You need **free space of at least twice the total database size there**. Running out of disk or memory is the most likely failure, so check that swap is on too.

### 3. Install version 19 next to version 18

```bash
sudo apt-get install -y postgresql-19 tmux
pg_lsclusters
sudo pg_upgradecluster --check -v 19 18 main
```

**Why:** The two versions can be installed side by side. `--check` only confirms that matching extension packages exist; it is not a full test.

**Check:** normally only `18 main` is listed. If there is also a **new, empty** `19 main`, remove it:

> **Destructive, no undo:** `sudo pg_dropcluster --stop 19 main`. Read the version number twice. Typing 18 here deletes your database.

### 4. Stop the app and the timers

```bash
# Laptop
gcloud run services update "$SERVICE" --region="$REGION" --scaling=0
```

```bash
# VM
sudo systemctl stop pg-backup.timer pg-health.timer
sudo -u postgres psql -c "select usename, client_addr, state from pg_stat_activity where backend_type = 'client backend'"
```

**Why:** Nothing may write during the copy. Only your own session should be listed. The `pg-health` alert may fire during the upgrade; that is expected.

### 5. Back up first

```bash
sudo systemctl start pg-backup.service && echo "backup OK"
```

Confirm from the laptop that the files arrived: `gcloud storage ls -l "gs://${BUCKET}/daily-*"`.

**Why:** This copy does not depend on the VM at all. Do not continue without it.

Save the row counts for later:

```bash
cat > ~/rowcounts.sql <<'SQL'
SELECT table_name,
       (xpath('/row/c/text()', query_to_xml(format('SELECT count(*) AS c FROM %I.%I',
         table_schema, table_name), false, true, '')))[1]::text::bigint AS row_count
FROM information_schema.tables
WHERE table_schema = 'public' AND table_type = 'BASE TABLE'
ORDER BY table_name;
SQL
sudo -u postgres psql -X -d appdb < ~/rowcounts.sql > ~/rows-before.txt
```

### 6. Upgrade

```bash
tmux new -s upgrade
sudo pg_upgradecluster -v 19 18 main
```

**Why:** `tmux` keeps the job alive if your connection drops; reconnect with `tmux attach -t upgrade`. The default method dumps and reloads: slower, but it rebuilds every index and leaves version 18 untouched. Do not add `--link`, which removes your way back. If the upgrade fails, the tool is written to remove the new cluster and restart the old one.

### 7. Copy your tuning across

```bash
sudo cp -p /etc/postgresql/18/main/conf.d/*.conf /etc/postgresql/19/main/conf.d/
sudo systemctl restart postgresql@19-main
```

**Why:** `pg_upgradecluster` **does not copy `conf.d/`**. Without this step, version 19 ignores your memory limits and listens only on the VM itself, so the backend cannot connect. `pg_hba.conf` is copied for you.

If version 19 does not start, a setting was probably removed in it. The log names it: `sudo tail -n 20 /var/log/postgresql/postgresql-19-main.log`. Delete that line from the **19** copy and restart.

### 8. Check everything before anyone writes

```bash
pg_lsclusters                          # 19 online on 5432; 18 down on another port
sudo -u postgres psql -c 'select version()' -c 'show listen_addresses' -c 'show shared_buffers' -c 'show data_checksums'
sudo -u postgres psql -c "select name, error from pg_file_settings where error is not null"
sudo -u postgres psql -X -d appdb < ~/rowcounts.sql > ~/rows-after.txt
diff ~/rows-before.txt ~/rows-after.txt && echo "row counts match"
```

**Why:** From the moment the app writes, going back loses data. Expect version 19, `0.0.0.0`, `192MB`, `on`, no config errors and matching counts.

### 9. Restart the app and protect the new version

```bash
# Laptop
gcloud run services update "$SERVICE" --region="$REGION" --scaling=auto
```

```bash
# VM
sudo systemctl start pg-backup.timer pg-health.timer
sudo systemctl start pg-health.service && echo healthy
sudo systemctl start pg-backup.service && echo "backup OK"
```

**Why:** You need a backup made by the new version. The scripts need no changes: they follow [whichever cluster is on port 5432](https://salsa.debian.org/postgresql/postgresql-common/-/raw/master/pg_wrapper). Change `18` to `19` in `backend/atlas.hcl`, in your drill command, and wherever these docs name a version, path or service.

### 10. Remove version 18 after one to two weeks

> **Destructive, no undo:** this deletes your rollback copy. Check first that the app works and that a version 19 backup has passed a restore drill.

```bash
pg_lsclusters                          # 18 must be "down"
sudo pg_dropcluster 18 main
sudo apt-get purge postgresql-18 postgresql-client-18
```

**Why:** It frees disk space and leaves one less thing to patch.

### Rollback (before step 10)

This sequence was worked out from how the tools behave, not taken from a published procedure. **Anything written to version 19 is lost**, so stop the app first and save it with `sudo systemctl start pg-backup.service`.

```bash
sudo systemctl stop postgresql@19-main
sudo pg_conftool 19 main set port 5433
sudo pg_conftool 18 main set port 5432
echo manual | sudo tee /etc/postgresql/19/main/start.conf
echo auto   | sudo tee /etc/postgresql/18/main/start.conf
sudo systemctl daemon-reload
sudo systemctl start postgresql@18-main
pg_lsclusters                          # 18 online on 5432
```

---

# Part D: A new Debian release

Debian 13 has [full support until August 2028](https://www.debian.org/releases/trixie/). **Do not upgrade the system in place.** Build a new VM from the new image and restore into it, following [Part B of the migration doc](3-migration.md#part-b-move-the-whole-database-to-another-vm) with a different `--image-family`.

**Why:** A new release can change how text is sorted, which [silently corrupts text indexes](https://wiki.postgresql.org/wiki/Locale_data_changes) when the data files are kept. A dump and restore rebuilds them. The old VM stays as your way back, and you practise disaster recovery. You can change the Postgres major version in the same move.

## Sources

[Versioning policy](https://www.postgresql.org/support/versioning/) · [New minor release schedule](https://www.postgresql.org/about/news/changes-to-the-postgresql-minor-release-schedule-3482/) · [18.2](https://www.postgresql.org/docs/release/18.2/), [18.6](https://www.postgresql.org/docs/release/18.6/) and [18.7](https://www.postgresql.org/docs/release/18.7/) notes · [19.0 notes](https://www.postgresql.org/docs/release/19.0/) · [PGDG apt](https://wiki.postgresql.org/wiki/Apt) · [PGDG keeps three versions](https://www.postgresql.org/message-id/aeox-jKeYwkfHF05%40msg.df7cb.de) · [ALTER EXTENSION](https://www.postgresql.org/docs/18/sql-alterextension.html) · [Automatic updates on Debian](https://wiki.debian.org/UnattendedUpgrades) · [ALTER COLLATION](https://www.postgresql.org/docs/18/sql-altercollation.html) · [pg_upgradecluster manual](https://manpages.debian.org/trixie/postgresql-common/pg_upgradecluster.1.en.html) and [source](https://salsa.debian.org/postgresql/postgresql-common/-/raw/master/pg_upgradecluster) · [Manual scaling](https://docs.cloud.google.com/run/docs/configuring/services/manual-scaling)
