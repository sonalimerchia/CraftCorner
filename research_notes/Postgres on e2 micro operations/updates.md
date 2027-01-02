# Incrementally updating self-hosted PostgreSQL on an e2-micro (Debian/Ubuntu + PGDG)

Research date: 2027-01-01. Sources were fetched live that day. **No command below was executed on a real VM** (local Docker was unavailable); commands come from official docs, manpages and package source. Examples use major 18 -> 19 on Debian 13 "trixie"; substitute your own versions. "Inferences" are the researcher's reasoning, not sourced facts.

**Headline changes that older guides get wrong**
1. PostgreSQL 19 was released 2026-11-19; PG 14 is now end-of-life.
2. Minor releases move from quarterly to **every two months** from February 2027.
3. Recent minors (18.2, 18.6, 18.7) **did** need post-update checks or REINDEX. "Minor = nothing to do" is no longer safe.
4. The PGDG `postgresql` metapackage now pulls in 19. Install `postgresql-18`, not `postgresql`, to stay on a major.
5. `pg_upgradecluster` does **not** copy files in `conf.d/`.

## 1. Versioning policy, support dates, 2027 schedule, and recent minors needing action

### Takeaway
Stay on the newest minor of a supported major, patch about every two months (from 11 Feb 2027), and do a major upgrade every one to four years. Always read the "Migration to Version X.Y" section first, because three of the last six PG 18 minors had follow-up work.

### Cited Findings
- A new major arrives about once a year; each is supported 5 years after initial release, then gets a final minor and is EOL. — [Versioning policy](https://www.postgresql.org/support/versioning/)
- From PG 10 on, the first number is the major (10 -> 11) and the second is the minor (10.0 -> 10.1). — [Versioning policy](https://www.postgresql.org/support/versioning/)
- Supported majors on 2027-01-01 — [Versioning policy](https://www.postgresql.org/support/versioning/):

| Major | Latest minor | First release | Final release (EOL) |
|---|---|---|---|
| 19 | 19.0 | 2026-11-19 | 2031-11-19 |
| 18 | 18.7 | 2025-09-25 | 2030-11-14 |
| 17 | 17.12 | 2024-09-26 | 2029-11-08 |
| 16 | 16.16 | 2023-09-14 | 2028-11-09 |
| 15 | 15.20 | 2022-10-13 | 2027-11-11 |
| 14 | 14.25 | 2021-09-30 | **Unsupported since 2026-11-12** |

- Scheduled 2027 minors (second Thursday of even months): **Feb 11, Apr 8, Jun 10, Aug 12, Oct 14, Dec 9**. Out-of-cycle releases can be added. PG 20 is planned for September 2027. — [Roadmap](https://www.postgresql.org/developer/roadmap/)
- The cadence change was announced 2026-12-11. Stated reason: a surge of reports; "In the past 6 months, the PostgreSQL project has fixed more security vulnerabilities than were fixed over the prior 10 years." — [Schedule announcement](https://www.postgresql.org/about/news/changes-to-the-postgresql-minor-release-schedule-3482/)
- Minors contain only bug, security and data-corruption fixes, and need no dump/restore: stop, install binaries, restart. The project considers applying them "less risky than continuing to run an old minor version", but says to always read the release notes first. — [Versioning policy](https://www.postgresql.org/support/versioning/)
- Updates are cumulative (you can jump straight to the newest minor), but if you skipped any, earlier releases' post-update steps may still apply. — [18.7 announcement](https://www.postgresql.org/about/news/postgresql-187-1712-1616-1520-1425-and-19-rc-2-released-3442/)
- The 2026-11-12 release fixed many CVEs, several rated CVSS 8.8 (arbitrary code execution). — [18.7 announcement](https://www.postgresql.org/about/news/postgresql-187-1712-1616-1520-1425-and-19-rc-2-released-3442/)

**Recent PG 18 minors with required or suggested follow-up**

| Minor (date) | Action |
|---|---|
| 18.2 (2026-02-12) | REINDEX indexes on `ltree` columns, unless the database uses libc collation with a single-byte encoding. [Notes](https://www.postgresql.org/docs/release/18.2/) |
| 18.3 (2026-02-26) | Out-of-cycle regression fix. Clusters created with 18.0-18.2 need an optional manual catalog update if `json_strip_nulls()`/`jsonb_strip_nulls()` is used in index expressions. [Notes](https://www.postgresql.org/docs/release/18.3/) |
| 18.4 (2026-05-14) | None beyond earlier releases' steps. [Notes](https://www.postgresql.org/docs/release/18.4/) |
| 18.5 | Never released (regression found after packaging). [18.6 notes](https://www.postgresql.org/docs/release/18.6/) |
| 18.6 (2026-08-13) | Third-party logical decoding plugins must be added to `output_plugin_libraries`; check `reltuples` on tables with GIN indexes and run `ANALYZE` if it is NaN/Infinity; REINDEX some `btree_gist`/`ltree` indexes; some old `pgcrypto` PGP data may need re-encrypting. [Notes](https://www.postgresql.org/docs/release/18.6/) |
| 18.7 (2026-11-12) | REINDEX: GiST indexes using `gist_trgm_ops` (pg_trgm); btree indexes on `bpchar` **without a length** (`char(n)` is not affected); GIN indexes if corruption is suspected; tables showing "missing chunk number" errors. Take a new **full** backup if you use incremental backups. [Notes](https://www.postgresql.org/docs/release/18.7/), [announcement](https://www.postgresql.org/about/news/postgresql-187-1712-1616-1520-1425-and-19-rc-2-released-3442/) |

- 17.12 carries the same index-corruption and incremental-backup warnings. — [17.12 notes](https://www.postgresql.org/docs/release/17.12/)

### Inferences
- Use PG 18 for a new or existing small server today, and consider 19 after 19.1 (due 11 Feb 2027). 19.0 is six weeks old and has had no minor release; 18 is supported to November 2030, so nothing is urgent.
- PG 15 users should plan to move in 2027. PG 14 users should move now.
- To find pg_trgm/GIN indexes worth checking:
  `SELECT schemaname, indexname, indexdef FROM pg_indexes WHERE indexdef ~* 'gist_trgm_ops|using gin';`

### Gaps
- No list of confirmed 19.0 defects was found; the 19.1 release notes do not exist yet.

## 2. Minor updates with apt

### Takeaway
Do PostgreSQL minors by hand in a short window: read notes, back up, `apt-get install --only-upgrade`, verify, do any REINDEX. The package stops the server and starts it again itself. Let unattended-upgrades handle only OS security fixes.

### Cited Findings
**What restarts, and when**
- On upgrade, the server package's `prerm` script stops every cluster of that major (`postgresql@18-*`). — [postgresql-18.prerm](https://salsa.debian.org/postgresql/postgresql/-/raw/18/debian/postgresql-18.prerm), [maintscripts-functions](https://salsa.debian.org/postgresql/postgresql-common/-/raw/master/debian/maintscripts-functions)
- Its `postinst` starts PostgreSQL again after configuration. So downtime spans unpack to configure. — [postgresql-18.postinst](https://salsa.debian.org/postgresql/postgresql/-/raw/18/debian/postgresql-18.postinst), [maintscripts-functions](https://salsa.debian.org/postgresql/postgresql-common/-/raw/master/debian/maintscripts-functions)
- Stops use "fast" mode via the systemd unit, which allows up to 1 hour to stop and sets `OOMScoreAdjust=-900` to protect the main process. — [postgresql@.service](https://salsa.debian.org/postgresql/postgresql-common/-/raw/master/systemd/system/postgresql@.service)
- Minors never change the on-disk format and are compatible with earlier and later minors of the same major. — [Upgrading docs](https://www.postgresql.org/docs/18/upgrading.html)

**Metapackage trap**
- The PGDG `postgresql` metapackage moves to each new major; PGDG advises installing e.g. `postgresql-15` to stay on one. — [PGDG apt wiki](https://wiki.postgresql.org/wiki/Apt)
- Confirmed: in trixie-pgdg, `postgresql` 19+297 depends on `postgresql-19`. — [trixie-pgdg Packages](https://apt.postgresql.org/pub/repos/apt/dists/trixie-pgdg/main/binary-amd64/Packages)

**unattended-upgrades and PGDG**
- Third-party repositories are generally not upgraded by default. — [unattended-upgrades README](https://github.com/mvo5/unattended-upgrades/blob/master/README.md)
- To opt in, patterns match fields from the repo's Release file. — [unattended-upgrades README](https://github.com/mvo5/unattended-upgrades/blob/master/README.md). PGDG's live values are `Origin: apt.postgresql.org`, `Suite`/`Codename: trixie-pgdg` (same form for Ubuntu, e.g. `resolute-pgdg`). — [trixie-pgdg InRelease](https://apt.postgresql.org/pub/repos/apt/dists/trixie-pgdg/InRelease), [resolute-pgdg InRelease](https://apt.postgresql.org/pub/repos/apt/dists/resolute-pgdg/InRelease)
- Exact opt-in, built from those values (a separate file avoids conflicts; without `#clear`, it adds to the default list) — [README](https://github.com/mvo5/unattended-upgrades/blob/master/README.md):
```
// /etc/apt/apt.conf.d/52unattended-upgrades-local   (OPTIONAL, not recommended here)
Unattended-Upgrade::Origins-Pattern {
        "origin=apt.postgresql.org,codename=${distro_codename}-pgdg";
};
```
  Check with `sudo unattended-upgrade --dry-run --debug` and `apt-cache policy`.

**needrestart**
- needrestart finds services still using replaced libraries. On Ubuntu server images it runs after every apt transaction. Since **24.04 it restarts affected services automatically**, including during unattended-upgrades. — [Ubuntu Foundations post](https://discourse.ubuntu.com/t/needrestart-changes-in-ubuntu-24-04-service-restarts/44671)
- One administrator found this restarted PostgreSQL unexpectedly even though its packages were held, and fixed it with the override below. — [madboa.com](https://madboa.com/blog/2025/03/19/needrestart/)
```
# /etc/needrestart/conf.d/postgresql.conf
$nrconf{override_rc}{qr(^postgresql.*\.service$)} = 0;
```
- Excluded services keep running the old files until restarted by hand, so plan a restart. — [Ubuntu Server docs](https://ubuntu.com/server/docs/how-to/software/automatic-updates/)
- Debian's needrestart, if in interactive mode but run non-interactively, falls back to list-only. — [needrestart(1)](https://manpages.debian.org/trixie/needrestart/needrestart.1.en.html)

**Old packages and rollback**
- Since April 2026 apt.postgresql.org keeps **up to 3 versions** of each package, and everything is also copied to apt-archive. — [PGDG announcement](https://www.postgresql.org/message-id/aeox-jKeYwkfHF05%40msg.df7cb.de). This contradicts the older [Apt FAQ](https://wiki.postgresql.org/wiki/Apt/FAQ), which says only the latest is kept; the announcement and live index are right.
- "3 versions" counts packaging rebuilds: for trixie the live index holds `18.7-1.pgdg13+5`, `18.7-1.pgdg13+2`, `18.6-1.pgdg13+2`. — [trixie-pgdg Packages](https://apt.postgresql.org/pub/repos/apt/dists/trixie-pgdg/main/binary-amd64/Packages)
- All older versions: `deb https://apt-archive.postgresql.org/pub/repos/apt trixie-pgdg-archive main`. — [apt-archive](https://apt-archive.postgresql.org/)
- `postgresql-18` needs exactly the matching `postgresql-client-18`, and the listed pgvector builds require `postgresql-18 (>> 18.7)`, so extensions may need downgrading too. — [trixie-pgdg Packages](https://apt.postgresql.org/pub/repos/apt/dists/trixie-pgdg/main/binary-amd64/Packages)

**Extensions**
- Updating the package does not update the extension inside the database. `ALTER EXTENSION name UPDATE;` runs the extension's update script, moving to the control file's default version unless you name one. — [ALTER EXTENSION](https://www.postgresql.org/docs/18/sql-alterextension.html)

### Draft steps: routine minor update

| # | Do | Why |
|---|---|---|
| 1 | Read the release notes "Migration to Version" section for every minor since yours | Some need REINDEX or config changes |
| 2 | `sudo -u postgres psql -c 'select version();'` and `pg_lsclusters` | Records the starting point for rollback |
| 3 | `sudo apt-get update && apt list --upgradable`, then `apt-get -s install --only-upgrade postgresql-18 postgresql-client-18` | Simulation shows if anything unexpected (a new major, removals) would happen |
| 4 | Take a fresh logical backup and copy it off the VM | The only recovery if data is damaged |
| 5 | `sudo apt-get install --download-only --only-upgrade postgresql-18 postgresql-client-18` | Downloads while the database is still up, shortening downtime |
| 6 | `sudo apt-get install --only-upgrade postgresql-18 postgresql-client-18 postgresql-common postgresql-client-common libpq5` plus installed `postgresql-18-*` extensions | Installs and restarts |
| 7 | `pg_lsclusters` (online), `select version();`, `sudo tail -n 50 /var/log/postgresql/postgresql-18-main.log`, test the app | The new binary must actually be running |
| 8 | `SELECT name, default_version, installed_version FROM pg_available_extensions WHERE installed_version IS DISTINCT FROM default_version AND installed_version IS NOT NULL;` then `ALTER EXTENSION x UPDATE;` in each database | Package and in-database versions are separate |
| 9 | Do any REINDEX/ANALYZE from step 1 | The update stops new corruption; it does not repair old indexes |

**Rollback:** `apt-cache madison postgresql-18`, then
`sudo apt-get install --allow-downgrades postgresql-18=18.6-1.pgdg13+2 postgresql-client-18=18.6-1.pgdg13+2` (example version), then `sudo apt-mark hold postgresql-18 postgresql-client-18` until fixed. Add the archive repo if the version is no longer listed.

### Inferences
- **Manual beats automatic for PGDG packages here.** Automatic updates restart at an unchosen time and cannot do REINDEX work. The trade-off is that you must actually do it: set calendar reminders for the six 2027 dates and patch within about a week. If you know you will not, enabling the PGDG pattern is safer than running unpatched.
- `apt-mark hold` is not needed to stop unattended-upgrades (PGDG is not in its origins). It only stops a plain `apt upgrade` from touching PostgreSQL. A forgotten hold blocks security fixes, so use it only during a rollback.
- Expected downtime is likely seconds to a minute or two on an e2-micro; no published measurement was found. Running `CHECKPOINT;` just before may shorten shutdown.
- `REINDEX INDEX CONCURRENTLY` avoids blocking writes but is slower and needs temporary disk space. A plain `REINDEX` is fine for a hobby app in a maintenance window.
- If you remove the `postgresql` metapackage, run `sudo apt-mark manual postgresql-18 postgresql-client-18` so autoremove leaves them alone.

### Gaps
- Downtime and downgrade commands were not tested.

## 3. OS patching, reboots, and OS release upgrades

### Takeaway
Leave unattended-upgrades on for OS security fixes, reboot monthly in a chosen window, and skip VM Manager. For a new OS release, build a fresh VM and restore a logical dump, which avoids glibc collation corruption.

### Cited Findings
**Security updates and reboots**
- Google's Debian images install Debian-security updates daily by default, do not cross major OS versions, and **do not reboot automatically**. — [GCE OS details](https://docs.cloud.google.com/compute/docs/images/os-details)
- `Unattended-Upgrade::Automatic-Reboot` defaults to "false". If true, it reboots when `/var/run/reboot-required` exists; `Automatic-Reboot-Time` sets the time in the system's timezone. — [Ubuntu Server docs](https://ubuntu.com/server/docs/how-to/software/automatic-updates/), [default config](https://github.com/mvo5/unattended-upgrades/blob/master/data/50unattended-upgrades.Debian)
- Timers are `apt-daily.timer` (download) and `apt-daily-upgrade.timer` (install); change with `systemctl edit`. Logs are in `/var/log/unattended-upgrades/`. — [Debian wiki](https://wiki.debian.org/UnattendedUpgrades)
- On boot, clusters whose `start.conf` is `auto` start automatically. — [pg_createcluster](https://manpages.debian.org/trixie/postgresql-common/pg_createcluster.1.en.html)

**Google VM Manager / Patch**
- Free for the first 100 VMs per billing account, then $0.003 per VM-hour. — [Pricing](https://cloud.google.com/compute/vm-manager/pricing)
- It runs the OS's own tool (`apt upgrade` on Debian/Ubuntu) through the OS Config agent. — [Patch docs](https://docs.cloud.google.com/compute/vm-manager/docs/patch)
- The agent is preinstalled on Debian/Ubuntu images but idle until enabled. Google's sample status output shows 102.7 MB memory. — [Setup docs](https://docs.cloud.google.com/compute/vm-manager/docs/setup)

**OS release upgrades and collation**
- Upgrading the distribution while keeping the data directory can corrupt btree indexes on text, varchar, char and citext, because glibc sort order may change. Using pg_upgrade does **not** avoid it. Dump/restore and logical replication are unaffected. — [Locale data changes](https://wiki.postgresql.org/wiki/Locale_data_changes)
- `C`/`POSIX` and ICU collations are not affected by glibc changes. — [Locale data changes](https://wiki.postgresql.org/wiki/Locale_data_changes). ICU has its own version changes, which need the same REINDEX + REFRESH treatment. — [ALTER COLLATION](https://www.postgresql.org/docs/18/sql-altercollation.html)
- If you upgraded in place: rebuild affected objects **first**, then refresh. Refresh only silences the warning; it "does not actually check whether all affected objects have been rebuilt correctly". — [ALTER COLLATION](https://www.postgresql.org/docs/18/sql-altercollation.html)
```
-- in every database
REINDEX DATABASE mydb;
ALTER DATABASE mydb REFRESH COLLATION VERSION;
```
  (`ALTER DATABASE ... REFRESH COLLATION VERSION` — [docs](https://www.postgresql.org/docs/18/sql-alterdatabase.html))
- After an OS upgrade, point the PGDG source at the new codename; package versions are designed to sort correctly. — [Apt FAQ](https://wiki.postgresql.org/wiki/Apt/FAQ)
- PGDG archives a distribution after it reaches EOL (Debian 11 was archived August 2026). — [PGDG apt wiki](https://wiki.postgresql.org/wiki/Apt)
- Debian 13 is current stable (regular support to 2028-08-09, LTS to 2030-06-30). Debian 12's regular support ended July 2026, LTS to 2028-06-30. Debian 14 has no release date. — [Debian releases](https://www.debian.org/releases/)

### Draft steps: monthly OS patching

| # | Do | Why |
|---|---|---|
| 1 | `systemctl status unattended-upgrades; sudo unattended-upgrade --dry-run --debug` | Confirms automatic fixes really work |
| 2 | `sudo apt-get update && sudo apt-get upgrade` | Picks up non-security fixes; **this also updates PGDG packages**, so follow section 2 first or hold them |
| 3 | `cat /var/run/reboot-required` (and `.pkgs`); check `uname -r` | A new kernel is inactive until reboot |
| 4 | Confirm a recent backup, then `sudo reboot` | Loads the kernel and makes PostgreSQL use patched OpenSSL/libc |
| 5 | `pg_lsclusters`, then load the app | Confirms the database auto-started |

### Inferences
- VM Manager is free here but not worth it: one VM, unattended-upgrades already does the job, and ~100 MB is about 10% of RAM. (Google's sample figure may not match an e2-micro.)
- Reboot downtime is brief and acceptable, so a monthly manual reboot is simplest. `Automatic-Reboot "true"` with a night-time `Automatic-Reboot-Time` is a reasonable hands-off option.
- A fresh VM beats an in-place OS upgrade: the old VM stays as the rollback and it rehearses disaster recovery. Cost is small (section 5). Combine it with a major PostgreSQL upgrade to do both once.

### Gaps
- Exact glibc collation differences between Debian 12/13 or Ubuntu 24.04/26.04 were not confirmed. Treat every OS release as potentially affected.
- Whether needrestart is preinstalled on Google's Debian image was not confirmed (`dpkg -l needrestart`).

## 4. Major-version upgrades

### Takeaway
For a small single-user database, use `pg_upgradecluster` with its **default dump method**. It is slower but rebuilds all indexes, turns on checksums, and leaves the old cluster untouched for rollback. Majors can be skipped. Use `-m upgrade` only if the dump takes too long, and avoid `--link`.

### Cited Findings
**Skipping majors**
- You can go directly from one major to another (e.g. 15 -> 19), but should read the release notes of every major between. — [Versioning policy](https://www.postgresql.org/support/versioning/)

**Method comparison**

| Method | Speed / disk | Rollback | Notes |
|---|---|---|---|
| `pg_upgradecluster` (dump, default) **recommended** | "Slow, but safe"; needs room for a second copy | Old cluster kept | Recreates indexes |
| `-m upgrade` (pg_upgrade copy) | Faster; second copy | Old cluster unmodified | Collation rebuild still on you if the OS changed |
| `-m upgrade --link` | Fastest; little extra disk | **None once the new cluster starts**; restore from backup | Shares data files |
| `-m upgrade --clone` | Fast; little extra disk | Old cluster stays usable | Only some file systems |
| Dump/restore to a new VM | Like dump | Old VM kept | Best with an OS change |
| Logical replication | Seconds of downtime | Old server kept | Most setup; overkill here |

  Sources: [pg_upgradecluster](https://manpages.debian.org/trixie/postgresql-common/pg_upgradecluster.1.en.html), [pg_upgrade](https://www.postgresql.org/docs/18/pgupgrade.html), [Upgrading docs](https://www.postgresql.org/docs/18/upgrading.html)
- Logical replication does not copy schema/DDL or sequence values, so both need manual work. — [Restrictions (PG 18)](https://www.postgresql.org/docs/18/logical-replication-restrictions.html)
- For manual dumps, use the **newer** version's `pg_dump`/`pg_dumpall`; they read servers back to 9.2. — [Upgrading docs](https://www.postgresql.org/docs/18/upgrading.html)

**What `pg_upgradecluster` does** (from [source](https://salsa.debian.org/postgresql/postgresql-common/-/raw/master/pg_upgradecluster) unless noted)
- Stops the old cluster, restarts it with a temporary restrictive `pg_hba.conf`, creates the new cluster on a spare port, and copies config. In dump mode **both servers run at once** while data is piped across.
- Then stops both, sets the old cluster to `manual` start, **swaps ports** so the new one takes the original, starts it, and runs the analyze hook.
- On failure it removes the new cluster and restarts the old one.
- Copies `postgresql.conf`, `postgresql.auto.conf`, `pg_hba.conf`, `pg_ident.conf`, `start.conf`, `pg_ctl.conf` and SSL files in the data directory, and comments out or renames removed settings (e.g. `io_workers` -> `io_max_workers` in 19).
- **It has no code to copy `/etc/postgresql/18/main/conf.d/`.** Settings kept there must be copied by hand.
- Checks that every installed `postgresql-18-*` package has a 19 equivalent. `--check` runs only this package check; it is **not** `pg_upgrade --check`.
- Dump mode uses `pg_dumpall` from postgresql-common 282 on, aborting on errors instead of "papering over problems". — [changelog](https://salsa.debian.org/postgresql/postgresql-common/-/raw/master/debian/changelog). PGDG ships 297. — [Packages](https://apt.postgresql.org/pub/repos/apt/dists/trixie-pgdg/main/binary-amd64/Packages)

**Auto-created cluster gotcha**
- Current packages create `NN/main` **only if no cluster exists yet**. — [pg_createcluster](https://manpages.debian.org/trixie/postgresql-common/pg_createcluster.1.en.html), [maintscripts-functions](https://salsa.debian.org/postgresql/postgresql-common/-/raw/master/debian/maintscripts-functions)
- So the common advice to run `pg_dropcluster 19 main --stop` first is usually unnecessary now. If one exists, `pg_upgradecluster` stops with "target cluster 19/main already exists". — [source](https://salsa.debian.org/postgresql/postgresql-common/-/raw/master/pg_upgradecluster)
- Auto-creation can be disabled with `create_main_cluster = false` in `/etc/postgresql-common/createcluster.conf`. — [pg_createcluster](https://manpages.debian.org/trixie/postgresql-common/pg_createcluster.1.en.html)

**Checksums (default changed in PG 18)**
- `initdb` enables data checksums by default from 18, and `pg_upgrade` requires old and new settings to match. — [PG 18 notes](https://www.postgresql.org/docs/release/18.0/)
- `pg_upgradecluster` handles it: dump mode turns checksums **on** when going to 18+; `-m upgrade` keeps the old setting. — [pg_upgradecluster](https://manpages.debian.org/trixie/postgresql-common/pg_upgradecluster.1.en.html)
- Check with `SHOW data_checksums;`. A stopped cluster can be converted with `pg_checksums --enable`; it can take long, and the server must stay down. — [pg_checksums](https://www.postgresql.org/docs/18/app-pgchecksums.html)

**Statistics**
- `pg_upgrade` to 18+ keeps most optimizer statistics, but not extended (`CREATE STATISTICS`) or cumulative ones. Afterwards run `vacuumdb --all --analyze-in-stages --missing-stats-only`, then `vacuumdb --all --analyze-only`. — [pg_upgrade](https://www.postgresql.org/docs/18/pgupgrade.html)
- `pg_upgradecluster` runs both commands automatically for 18+. — [analyze hook](https://salsa.debian.org/postgresql/postgresql-common/-/raw/master/pg_upgradecluster.d/analyze)

**PG 19-specific checks** — [PG 19 notes](https://www.postgresql.org/docs/release/19.0/)
- `standard_conforming_strings` is always on; dumps made by older tools with it off will not load properly.
- MD5 password logins now produce a warning; move to SCRAM.
- pg_upgrade refuses clusters with `btree_gist` inet/cidr indexes.
- With a non-libc locale provider, pg_upgrade users should reindex full-text and pg_trgm indexes and recompute stored tsvectors.
- JIT is off by default; `max_locks_per_transaction` default rose from 64 to 128 (double any custom value).
- A reported case: upgrade to 19 fails **after a clean `--check`** if the old cluster has stored `standard_conforming_strings = off` or `escape_string_warning` settings. — [pgsql-bugs thread](https://www.postgresql.org/message-id/726372.1797281615%40sss.pgh.pa.us)
- Extensions may lag a new major; a community page lists those not ready for 19. — [Extension bugs](https://wiki.postgresql.org/wiki/PostgreSQL_19_Extension_Bugs). pgvector packages for 19 are available. — [Packages](https://apt.postgresql.org/pub/repos/apt/dists/trixie-pgdg/main/binary-amd64/Packages)

### Draft steps: 18 -> 19 on the same VM

| # | Do | Why |
|---|---|---|
| 1 | Read the release notes for each major crossed; check extensions support the target | Finds incompatibilities before downtime |
| 2 | Update the old major to its latest minor (section 2) | Starts from a known-good, fixed state |
| 3 | Rehearse on a copy (section 5) | Failures happen where they cost nothing |
| 4 | `df -h /var/lib/postgresql`; `SELECT pg_size_pretty(sum(pg_database_size(oid))) FROM pg_database;`; `free -m` | A full disk or out-of-memory kill is the likeliest failure |
| 5 | `sudo apt-get update && sudo apt-get install postgresql-19` plus matching `postgresql-19-<extension>` packages | Both versions install side by side |
| 6 | `pg_lsclusters`. If an **empty** `19/main` exists: `sudo pg_dropcluster --stop 19 main` | The target name must be free. **Irreversible: check the version number twice** |
| 7 | `sudo pg_upgradecluster --check -v 19 18 main` | Confirms extension packages are present |
| 8 | Stop the app (section 6) | No writes are lost or half-done |
| 9 | `sudo -u postgres /usr/lib/postgresql/19/bin/pg_dumpall -p 5432 > /path/pre19.sql`; copy it off the VM; take a disk snapshot | Independent rollback path |
| 10 | `sudo pg_upgradecluster -v 19 18 main` (run in `tmux`) | Migrates data and swaps ports; `tmux` survives an SSH drop |
| 11 | `sudo ls /etc/postgresql/18/main/conf.d/`, copy needed files to `19/main/conf.d/`, then `sudo systemctl restart postgresql@19-main` | `conf.d` is not carried over, so low-memory tuning or `listen_addresses` may be lost |
| 12 | `pg_lsclusters` (19 on 5432, 18 down on another port); `select version();`; compare row counts; check `SHOW listen_addresses;` and `SHOW shared_buffers;` | Proves the right server, data and settings |
| 13 | Restart the app and test | End-to-end check |
| 14 | Update backup scripts that name a version or path; take a fresh full backup | Old physical backups cannot restore into the new major |
| 15 | After 1-2 weeks: `sudo pg_dropcluster 18 main`, then `sudo apt-get purge postgresql-18 postgresql-client-18` | Frees disk. **This deletes your rollback copy** |

**Rollback before step 15 (dump or copy mode):** stop the app; `sudo pg_ctlcluster 19 main stop`; set `port = 5432` in `/etc/postgresql/18/main/postgresql.conf` and another port in 19's; set `auto` in 18's `start.conf` and `manual` in 19's; `sudo systemctl daemon-reload`; `sudo systemctl start postgresql@18-main`. **Anything written to 19 since the upgrade is not in 18.**

**If using `-m upgrade`:** run `pg_upgrade --check` from the new version first (works with the old server running — [docs](https://www.postgresql.org/docs/18/pgupgrade.html)), and run any generated scripts, which `pg_upgradecluster` leaves under `/var/log/postgresql/` ([source](https://salsa.debian.org/postgresql/postgresql-common/-/raw/master/pg_upgradecluster)).

### Inferences
- **Why dump wins here:** a small database loads in minutes; rebuilt indexes also clear any damage from the bugs fixed in 18.6/18.7; and it converts to checksums. `-m upgrade` would carry existing index corruption across.
- **1 GB RAM:** dump mode runs two servers, and the new one inherits the old `shared_buffers`. If it is above ~128 MB, lower it temporarily; have swap on; do not use `-j`.
- **30 GB disk:** keep free space of at least 2x the database size (new copy plus WAL), plus the dump file. Above ~10 GB, use a new VM or temporary disk.
- Dump mode normally installs each extension at the new package's default version. After `-m upgrade`, run `ALTER EXTENSION ... UPDATE` yourself.
- `--clone` needs reflink support, which ext4 (the usual GCE Linux boot file system) lacks, so expect it to fail. Background knowledge, not verified here.
- Once a year at most is enough; every 2-3 majors is also fine within the support window.

### Gaps
- No benchmark exists for dump-mode upgrades on an e2-micro; time the rehearsal.
- `conf.d` behaviour comes from reading the source (master, ~v298), not from a test.
- The rollback sequence is assembled from tool behaviour, not from a published procedure. Rehearse it.

## 5. Rehearsing cheaply

### Takeaway
Restore a dump into a local Docker container of the new major (free). Before a big jump or OS change, rehearse the full procedure on a short-lived VM made from a snapshot, for roughly $0.06 per 4 hours.

### Cited Findings
- us-central1 prices: e2-micro **$0.008376428/hour**. — [E2 pricing](https://cloud.google.com/products/compute/pricing/general-purpose). Standard disk free for the first 30 GiB-months, then $0.000054795/GiB-hour; standard snapshots $0.000068493/GiB-hour (about $0.05/GiB-month), charged on compressed, incremental size, 1-hour minimum. — [Disk pricing](https://cloud.google.com/compute/disks-image-pricing)
- Free Tier covers one month's worth of e2-micro **hours in total** across all your e2-micros, plus 30 GB-months of standard disk. So a second VM is billable. — [Free Tier](https://docs.cloud.google.com/free/docs/free-cloud-features)
- An in-use external IPv4 costs $0.005/hour, with only one free hour per month per account. — [Network pricing](https://cloud.google.com/vpc/network-pricing)

### Draft rehearsal (Docker)
```
# on the VM, with the newest pg_dump available
pg_dump -Fc -d mydb -f mydb.dump
# on your laptop
docker run --name pg19test -e POSTGRES_PASSWORD=test -p 127.0.0.1:5433:5432 -d postgres:19
docker exec -i pg19test createdb -U postgres mydb
docker exec -i pg19test pg_restore -U postgres -d mydb --no-owner --no-acl --exit-on-error < mydb.dump
# run the app and its tests against port 5433, then
docker rm -f -v pg19test
```

### Inferences
- **4-hour temporary VM estimate:** VM $0.034 + IP $0.020 + 30 GB disk $0.007 = **about $0.06**, plus cents for the snapshot if it is deleted soon after. Delete the VM, its disk and the snapshot afterwards.
- Docker tests data, extensions and app compatibility. It does not test `pg_upgradecluster`, config carry-over, disk space or 1 GB memory limits; only the VM rehearsal does.
- On a cloned VM, block the app and disable scheduled jobs so it cannot overwrite real backups.
- Images with extensions such as pgvector need an image that includes them; the plain `postgres` image has only the bundled ones.

### Gaps
- The `postgres:19` tag exists on [Docker Hub](https://hub.docker.com/v2/repositories/library/postgres/tags/19); the rehearsal commands themselves were not run.
- **For the coordinator:** the external-IP price above implies about $3.65/month for an always-on VM with a public IPv4. A search result attributed to a Google Free Tier page said external IPs are not charged; that page could not be re-read (it redirected), and the current [Free Tier list](https://docs.cloud.google.com/free/docs/free-cloud-features) does not mention external IPs, so the conflict is unresolved. It affects the "$0/month" target.

## 6. Downtime handling with a Cloud Run client

### Takeaway
For minors, rely on the pool discarding dead connections plus a short retry. For majors, stop the app by setting the service's scaling to 0, then restore it.

### Cited Findings
- `gcloud run services update SERVICE --scaling=0` disables a service: in-flight requests finish and new ones get an error. `--scaling=auto` restores autoscaling. — [Manual scaling docs](https://docs.cloud.google.com/run/docs/configuring/services/manual-scaling)
- With default request-based billing, CPU is allocated only while handling requests. — [Billing settings](https://docs.cloud.google.com/run/docs/configuring/billing-settings)
- **SQLAlchemy:** `pool_pre_ping=True` tests each connection at checkout and replaces dead ones, also invalidating other older pooled connections. It does not save a transaction that was in progress. — [SQLAlchemy pooling](https://docs.sqlalchemy.org/en/20/core/pooling.html)
- **node-postgres:** when the backend goes down, idle clients emit errors on the pool and are removed automatically. Without a `pool.on('error', ...)` listener, the uncaught error can crash the Node process. — [node-postgres Pool](https://node-postgres.com/apis/pool)

### Draft steps (major upgrade)
1. Note the current scaling (`gcloud run services describe SERVICE`), including any minimum instances.
2. `gcloud run services update SERVICE --scaling=0`. Also pause scheduled jobs that write to the database.
3. Confirm nothing is connected: `SELECT pid, usename, application_name, state FROM pg_stat_activity WHERE backend_type = 'client backend';`
4. Upgrade and verify.
5. `gcloud run services update SERVICE --scaling=auto`, then load the app and watch its logs.

### Inferences
- A restart breaks every pooled connection. An idle Cloud Run instance may not notice until its next request because its CPU is throttled, so check-on-use (pre-ping or a retry) works better than background keepalives.
- Retry only connection failures, with 3-5 attempts and growing delays over ~30 seconds. Do not blindly retry writes that may already have committed.
- Keep the pool small (e.g. 2-5 per instance) and cap max instances, so reconnection does not flood a 1 GB server.

### Gaps
- No source directly describes Cloud Run pool behaviour across a PostgreSQL restart; the first inference combines the documents above.
- The app's language and driver were not part of this assignment, so both common examples are given.
