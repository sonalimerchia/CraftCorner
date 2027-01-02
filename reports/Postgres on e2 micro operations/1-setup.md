# 1. Set up Postgres on an e2-micro

Part of [Postgres on e2 micro operations](../Postgres%20on%20e2%20micro%20operations.md). Next: [4. Backup](4-backup.md), then [2. Maintenance](2-maintenance.md).

## Overview

You will create a private network, a small Debian VM with two disks, and a Postgres server that only your Cloud Run backend can reach. The VM has no public IPv4 address, because that costs about $3.65/month. It gets a free public IPv6 address instead, which it uses for outbound traffic only. You log in through Google's Identity-Aware Proxy (IAP), so no port is open to the internet.

```
laptop --- IAP SSH ---------------------> pg-vm (10.10.0.10)
Cloud Run --- run-subnet, TLS, 5432 ----> pg-vm
pg-vm --- outbound only ----------------> apt (IPv6), Cloud Storage, hc-ping.com (IPv6)
```

Nothing here has been run on a real e2-micro. The `gcloud` flags for the network, VM, firewall and secret were checked with the real CLI (596.0.2) against a fake API, and the SQL was run on a local Postgres 14.5. Use the **Check** in each step rather than assuming it worked.

## Names used in all the docs

| Thing | Name |
|---|---|
| Region / zone | `us-central1` / `us-central1-a` (`us-west1` and `us-east1` are also free-tier regions) |
| Network | `db-net` |
| VM subnet / Cloud Run subnet | `db-subnet` `10.10.0.0/28` / `run-subnet` `10.10.1.0/26` |
| VM, internal address | `pg-vm`, `10.10.0.10` (reserved as `pg-internal-ip`) |
| Disks | `pg-vm` (boot, 10 GB) and `pg-data` (20 GB, mounted at `/var/lib/postgresql`) |
| Service accounts | `pg-vm` (the VM) and `run-app` (Cloud Run) |
| Database / schema | `appdb` / `public` |
| Roles | `app_owner` (owns tables, runs migrations), `app_rw` (the backend), `postgres` (superuser) |
| Secret | `db-app-password` |
| Bucket | `PROJECT_ID-pg-backups` |
| Cloud Run service | `backend` |
| Scripts and timers on the VM | `/usr/local/bin/pg-backup`, `/usr/local/bin/pg-health`, `/usr/local/bin/pg-weekly`, with matching `.service` and `.timer` |
| Settings files for those scripts | `/etc/pg-backup.env`, `/etc/pg-health.env`, `/etc/pg-weekly.env` |

## Prerequisites

- A Google Cloud project where you are Owner, with billing active.
- The [gcloud CLI](https://docs.cloud.google.com/sdk/docs/install-sdk) on your laptop, logged in with `gcloud auth login`.
- A password manager.

**Laptop variables.** Paste this at the start of every session. Every doc repeats it.

```bash
setopt interactivecomments 2>/dev/null || true   # lets zsh accept pasted comments
export PROJECT_ID=your-project-id
export REGION=us-central1
export ZONE=us-central1-a
export VM=pg-vm
export SERVICE=backend
export BUCKET="${PROJECT_ID}-pg-backups"
gcloud config set project "$PROJECT_ID"
```

Each step says where to run it: **Laptop** or **VM**.

## Steps

### 1. Set a budget alert (browser)

In the Cloud Console, open **Billing > Budgets & alerts** and create a $1/month budget for the project with email alerts.

**Why:** It is your early warning if something is not free. It only alerts; [it does not stop spending](https://docs.cloud.google.com/billing/docs/how-to/budgets).

### 2. Create the network (Laptop)

```bash
gcloud services enable compute.googleapis.com run.googleapis.com \
  secretmanager.googleapis.com iap.googleapis.com storage.googleapis.com

gcloud compute networks create db-net --subnet-mode=custom

gcloud compute networks subnets create db-subnet --network=db-net --region="$REGION" \
  --range=10.10.0.0/28 --stack-type=IPV4_IPV6 --ipv6-access-type=EXTERNAL \
  --enable-private-ip-google-access

gcloud compute networks subnets create run-subnet --network=db-net --region="$REGION" \
  --range=10.10.1.0/26

gcloud compute addresses create pg-internal-ip --region="$REGION" \
  --subnet=db-subnet --addresses=10.10.0.10
```

**Why:** A custom network starts with no open ports. `db-subnet` gives the VM outbound IPv6, and Private Google Access lets it reach Google APIs over IPv4 without a public address. Cloud Run needs its own subnet of [/26 or larger](https://docs.cloud.google.com/run/docs/configuring/vpc-direct-vpc). The reserved address keeps the database's location stable.

### 3. Allow only two kinds of inbound traffic (Laptop)

```bash
gcloud compute firewall-rules create allow-iap-ssh --network=db-net --direction=INGRESS \
  --action=allow --rules=tcp:22 --source-ranges=35.235.240.0/20 --target-tags=postgres

gcloud compute firewall-rules create allow-run-postgres --network=db-net --direction=INGRESS \
  --action=allow --rules=tcp:5432 --source-ranges=10.10.1.0/26 --target-tags=postgres
```

**Why:** `35.235.240.0/20` is the range [IAP connects from](https://docs.cloud.google.com/iap/docs/using-tcp-forwarding). Everything else, including all inbound IPv6, is [blocked by default](https://docs.cloud.google.com/compute/docs/ip-addresses/configure-ipv6-address). Never add a rule with source `::/0` or `0.0.0.0/0`: the VM's IPv6 address is public and the firewall is what protects it.

**Check:** exactly two rules are listed.

```bash
gcloud compute firewall-rules list --filter="network:db-net" \
  --format="table(name,direction,sourceRanges.list(),allowed[].map().firewall_rule().list())"
```

### 4. Create the VM (Laptop)

```bash
gcloud iam service-accounts create pg-vm --display-name="Postgres VM"

gcloud compute instances create "$VM" --zone="$ZONE" --machine-type=e2-micro \
  --image-family=debian-13 --image-project=debian-cloud \
  --boot-disk-size=10GB --boot-disk-type=pd-standard \
  --create-disk=name=pg-data,size=20GB,type=pd-standard,device-name=pg-data,auto-delete=no \
  --subnet=db-subnet --private-network-ip=10.10.0.10 \
  --no-address --stack-type=IPV4_IPV6 --ipv6-network-tier=PREMIUM \
  --service-account="pg-vm@${PROJECT_ID}.iam.gserviceaccount.com" --scopes=cloud-platform \
  --shielded-secure-boot --shielded-vtpm --shielded-integrity-monitoring \
  --metadata=enable-oslogin=TRUE --tags=postgres --deletion-protection
```

**Why:**

- **Two `pd-standard` disks, 30 GB in total**, use exactly the [free allowance](https://docs.cloud.google.com/free/docs/free-cloud-features). The Console would default to a billed disk type. A separate data disk means a full system disk cannot stop Postgres from writing.
- **The service account has no permissions yet.** The backup doc gives it one: adding files to one bucket. The `cloud-platform` scope looks broad, but it only means that IAM decides. Setting it now matters because [changing it later needs a VM stop](https://docs.cloud.google.com/compute/docs/instances/change-service-account).

**Check:** two `pd-standard` disks of 10 and 20 GB, an `ipv6AccessConfigs` entry, and no `natIP` anywhere.

```bash
gcloud compute disks list --format="table(name,type.basename(),sizeGb,zone.basename())"
gcloud compute instances describe "$VM" --zone="$ZONE" --format="yaml(networkInterfaces)"
```

### 5. Log in and test outbound access (Laptop, then VM)

```bash
# Laptop
gcloud compute ssh "$VM" --zone="$ZONE" --tunnel-through-iap
```

```bash
# VM: each line should print an HTTP status such as 200, 301, 400 or 404. 000 means no connection.
code() { curl -s -o /dev/null -m 15 -w "%{http_code}  $*\n" "$@"; }
code -6 https://apt.postgresql.org
code -6 https://deb.debian.org
code -6 https://hc-ping.com
code    https://storage.googleapis.com
code -4 https://storage.googleapis.com
```

**Why:** This is the least proven part of the design. All the hosts publish IPv6 addresses (checked by DNS lookup on 2027-01-01), and Google documents both access paths, but nobody has shown this exact setup working end to end. Find out now, not during a backup.

**If the IPv6 lines print 000:** wait a minute and retry, then see [Troubleshooting](#troubleshooting).

### 6. Format and mount the data disk (VM)

> **Destructive:** `mkfs` erases the disk. Run it only on the new, empty data disk, and never again after Postgres is installed.

```bash
lsblk -f                                   # the 20G disk must show no FSTYPE
ls -l /dev/disk/by-id/google-pg-data       # must point at that same 20G disk

sudo mkfs.ext4 -m 0 -E lazy_itable_init=0,lazy_journal_init=0,discard /dev/disk/by-id/google-pg-data
sudo mkdir -p /var/lib/postgresql
echo "UUID=$(sudo blkid -s UUID -o value /dev/disk/by-id/google-pg-data) /var/lib/postgresql ext4 discard,defaults,nofail 0 2" | sudo tee -a /etc/fstab
sudo systemctl daemon-reload
sudo mount -a
```

**Why:** Mounting at `/var/lib/postgresql` **before** installing Postgres means Debian's default data location, `/var/lib/postgresql/18/main`, lands on the data disk with no extra configuration. Future major versions go there too. `nofail` lets the VM boot for repair if the disk is missing; Postgres itself [waits for the mount](https://salsa.debian.org/postgresql/postgresql-common/-/raw/master/systemd/system/postgresql@.service).

**Check:** `findmnt /var/lib/postgresql` shows an ext4 disk.

### 7. Add swap (VM)

```bash
sudo fallocate -l 2G /swapfile
sudo chmod 600 /swapfile
sudo mkswap /swapfile
sudo swapon /swapfile
echo '/swapfile none swap sw 0 0' | sudo tee -a /etc/fstab
echo 'vm.swappiness = 10' | sudo tee /etc/sysctl.d/90-postgres.conf
sudo sysctl --system > /dev/null
```

**Why:** With 1 GB of RAM, a short memory spike could make Linux kill Postgres. Swap is the cushion [the Postgres docs suggest](https://www.postgresql.org/docs/18/kernel-resources.html). It is for emergencies, because this disk is slow.

**Check:** `free -h` shows 2.0Gi of swap.

### 8. Install PostgreSQL 18 (VM)

```bash
sudo apt-get update
sudo apt-get install -y postgresql-common ca-certificates
sudo /usr/share/postgresql-common/pgdg/apt.postgresql.org.sh -y
sudo apt-get install -y postgresql-18
```

**Why:** The second command adds PGDG, the Postgres project's own package repository. Always name the version: the plain `postgresql` package [follows the newest major](https://wiki.postgresql.org/wiki/Apt), now 19. Version 18 has had a year of fixes and is [supported until November 2030](https://www.postgresql.org/support/versioning/).

**Check:** version 18 is `online`, its data directory is `/var/lib/postgresql/18/main`, and both settings are `on`.

```bash
pg_lsclusters
sudo -u postgres psql -c 'select version()' -c 'show data_checksums' -c 'show ssl'
```

### 9. Tune for 1 GB of RAM (VM)

```bash
sudo tee /etc/postgresql/18/main/conf.d/10-e2-micro.conf > /dev/null <<'CONF'
# Network: IPv4 only, so Postgres never listens on the public IPv6 address
listen_addresses = '0.0.0.0'
max_connections = 30

# Memory
shared_buffers = 192MB
effective_cache_size = 512MB
work_mem = 4MB
maintenance_work_mem = 64MB
autovacuum_work_mem = 32MB
autovacuum_max_workers = 2
max_parallel_workers_per_gather = 0
max_parallel_maintenance_workers = 0
huge_pages = off
jit = off

# Disk
max_wal_size = 1GB
wal_compression = lz4

# Safety net for forgotten sessions
idle_in_transaction_session_timeout = 10min
CONF
sudo systemctl restart postgresql@18-main
```

**Why:** The defaults allow 100 connections and parallel workers, which can exhaust 1 GB. These values are careful estimates from the docs, not benchmarks. They live in `conf.d/` so your changes stay separate from Debian's file. Remember that **major upgrades do not copy `conf.d/`**; the [updates doc](5-updates.md) handles it.

**Check:** the first query returns no rows; the second shows `192MB`.

```bash
sudo -u postgres psql -c "select name, error from pg_file_settings where error is not null" -c "show shared_buffers"
```

### 10. Create the database and roles (VM)

On your laptop, run `openssl rand -hex 24` twice. Save the results in your password manager as `app_owner` and `app_rw`. Then run `sudo -u postgres psql` on the VM and enter:

```sql
CREATE ROLE app_owner LOGIN;
CREATE ROLE app_rw LOGIN CONNECTION LIMIT 25;
\password app_owner
\password app_rw

CREATE DATABASE appdb OWNER app_owner;
REVOKE ALL ON DATABASE appdb FROM PUBLIC;
GRANT CONNECT ON DATABASE appdb TO app_rw;

ALTER ROLE app_owner SET lock_timeout = '2s';
ALTER ROLE app_rw SET statement_timeout = '30s';
ALTER ROLE app_rw SET lock_timeout = '5s';
ALTER ROLE app_rw SET idle_in_transaction_session_timeout = '60s';

\c appdb
ALTER DEFAULT PRIVILEGES FOR ROLE app_owner IN SCHEMA public
  GRANT SELECT, INSERT, UPDATE, DELETE ON TABLES TO app_rw;
ALTER DEFAULT PRIVILEGES FOR ROLE app_owner IN SCHEMA public
  GRANT USAGE, SELECT ON SEQUENCES TO app_rw;
\q
```

**Why:** The backend logs in as `app_rw`, which can read and change rows but cannot create, alter or drop tables. If the backend is compromised, your schema is still safe. The default privileges give `app_rw` access to every table that `app_owner` creates **later**, so create these before the first migration. The timeouts stop one stuck request from holding up everything else. `\password` keeps the plain password out of the server log.

**Check:** this must fail with `permission denied for schema public`.

```bash
sudo -u postgres psql -d appdb -c "SET ROLE app_rw" -c "CREATE TABLE should_fail (i int)"
```

### 11. Let only the backend in (VM)

Run this once; repeating it adds a duplicate line.

```bash
echo 'hostssl appdb app_rw 10.10.1.0/26 scram-sha-256' | sudo tee -a /etc/postgresql/18/main/pg_hba.conf
sudo systemctl reload postgresql@18-main
```

**Why:** This is a second lock behind the firewall: one role, one database, one subnet, encrypted only. `app_owner` is deliberately absent, so migrations work only through your SSH tunnel.

**Check:** no rows are returned.

```bash
sudo -u postgres psql -c "select line_number, error from pg_hba_file_rules where error is not null"
```

### 12. Store the password and connect Cloud Run (Laptop)

```bash
gcloud iam service-accounts create run-app --display-name="Cloud Run backend"

# Paste the app_rw password, then press Enter. Nothing is shown.
read -rs PW && printf %s "$PW" | gcloud secrets create db-app-password \
  --replication-policy=automatic --data-file=- ; unset PW

gcloud secrets add-iam-policy-binding db-app-password \
  --member="serviceAccount:run-app@${PROJECT_ID}.iam.gserviceaccount.com" \
  --role=roles/secretmanager.secretAccessor
```

When you have a container image, run [the first migration](3-migration.md) and then deploy. **For the real backend, use the fuller command in [the Go guide](../Postgres%20from%20Go%20gRPC%20backend.md#11-build-and-deploy).** The one below is the minimum that connects a service to the database:

```bash
export IMAGE=your-image-url
gcloud run deploy "$SERVICE" --image="$IMAGE" --region="$REGION" \
  --network=db-net --subnet=run-subnet --vpc-egress=private-ranges-only \
  --service-account="run-app@${PROJECT_ID}.iam.gserviceaccount.com" \
  --max-instances=3 \
  --set-env-vars=DB_HOST=10.10.0.10,DB_PORT=5432,DB_NAME=appdb,DB_USER=app_rw,DB_SSLMODE=require \
  --set-secrets=DB_PASSWORD=db-app-password:1
```

**Why:** Secret Manager keeps the password out of your code, and only the backend's account can read it. Direct VPC egress reaches the private address [with no compute charge](https://docs.cloud.google.com/run/docs/configuring/connecting-vpc); the older VPC connector always runs at least two billed instances. `private-ranges-only` leaves ordinary internet calls on their normal path.

**In the Go code:**

- Keep the pool small: 4 connections per instance (`DB_MAX_CONNS=4` in [the Go guide](../Postgres%20from%20Go%20gRPC%20backend.md#4-open-the-connection-pool)). Three instances with four connections is 12. That doubles to 24 while two revisions overlap in a deploy, which fits the role's limit of 25.
- Retry the first connection for about a minute. Google says it [can take that long](https://docs.cloud.google.com/run/docs/configuring/vpc-direct-vpc) when an instance starts.
- Do not call ent's `client.Schema.Create`; migrations do that job.

**Check:** the backend can query the database, and while it is connected this shows `ssl = t` for `app_rw`:

```bash
sudo -u postgres psql -c "select a.usename, a.client_addr, s.ssl from pg_stat_activity a join pg_stat_ssl s using (pid) where a.usename = 'app_rw'"
```

### 13. Reboot once (VM)

```bash
sudo reboot
```

Log in again after about a minute and run:

```bash
findmnt /var/lib/postgresql; swapon --show; pg_lsclusters; systemctl --failed
```

**Why:** A server that works only until its first reboot is not finished.

**Check:** the disk is mounted, swap is on, version 18 is `online` and no units have failed.

### 14. Set up backups and monitoring

Do [4. Backup](4-backup.md) **before storing anything you care about**, then [2. Maintenance](2-maintenance.md). A day later, check **Billing > Reports**. Expect $0. A line named "External IP Charge on a Standard VM" means a public IPv4 address is attached.

## Connecting from your laptop with psql

```bash
# Terminal 1: leave this running
gcloud compute ssh "$VM" --zone="$ZONE" --tunnel-through-iap -- -N -L 15432:127.0.0.1:5432

# Terminal 2
psql "host=127.0.0.1 port=15432 dbname=appdb user=app_owner"
```

All docs use local port 15432, so it does not clash with a Postgres on your laptop.

## Troubleshooting

| Problem | What to do |
|---|---|
| No IPv6 connection (step 5) | On the VM, `ip -6 addr show scope global` should list an address. If not, reboot once. Still nothing? Use the temporary IPv4 fallback below |
| `apt` hangs on IPv4 addresses | `echo 'Acquire::ForceIPv6 "true";' \| sudo tee /etc/apt/apt.conf.d/99force-ipv6` |
| Downloads from GitHub fail | Expected. `github.com` had no IPv6 address when checked. Download on the laptop and use `gcloud compute scp --tunnel-through-iap` |
| `show ssl` says `off` | `sudo apt-get install --reinstall ssl-cert`, then `sudo make-ssl-cert generate-default-snakeoil`. Set `ssl = on`, `ssl_cert_file = '/etc/ssl/certs/ssl-cert-snakeoil.pem'` and `ssl_key_file = '/etc/ssl/private/ssl-cert-snakeoil.key'` in a `conf.d` file, then restart |
| Cloud Run cannot connect | Check the two firewall rules, the `pg_hba.conf` line, `show listen_addresses`, and that the service uses `run-subnet` |
| Postgres does not start | `sudo journalctl -u postgresql@18-main -n 50` and `sudo tail -n 50 /var/log/postgresql/postgresql-18-main.log` |

**Temporary IPv4 fallback (Laptop).** It costs $0.005/hour while attached, so remove it straight after. Backups and heartbeats run every day, so if IPv6 never works you need a permanent answer: a public IPv4 is about $3.65/month, which is cheaper than Cloud NAT at about $4.67.

```bash
gcloud compute instances add-access-config "$VM" --zone="$ZONE" --access-config-name=temp-ipv4
# ... do the work, then:
gcloud compute instances delete-access-config "$VM" --zone="$ZONE" --access-config-name=temp-ipv4
```

Attaching an IPv4 address also turns off the Private Google Access path, but Google APIs are then reachable directly.

## Alternatives, briefly

- **PostgreSQL 19** postpones your first major upgrade by a year, but 19.0 is only six weeks old and has had no minor release.
- **PgBouncer** (a connection pooler) is unnecessary for one small client, and is one more thing to patch.
- **`sslmode=verify-full`** also proves the server's identity. It needs your own certificate, which [the Go guide](../Postgres%20from%20Go%20gRPC%20backend.md#certificate-once) sets up. `require`, used above, only encrypts.

## Sources

[Free tier](https://docs.cloud.google.com/free/docs/free-cloud-features) · [Network pricing](https://cloud.google.com/vpc/network-pricing) · [NAT pricing](https://cloud.google.com/nat/pricing) · [Disk pricing](https://cloud.google.com/compute/disks-image-pricing) · [VM create reference](https://docs.cloud.google.com/sdk/gcloud/reference/compute/instances/create) · [Private Google Access](https://docs.cloud.google.com/vpc/docs/configure-private-google-access) · [Format and mount a disk](https://docs.cloud.google.com/compute/docs/disks/format-mount-disk-linux) · [Direct VPC egress](https://docs.cloud.google.com/run/docs/configuring/vpc-direct-vpc) · [Cloud Run secrets](https://docs.cloud.google.com/run/docs/configuring/services/secrets) · [Debian 13 changes](https://www.debian.org/releases/trixie/release-notes/issues.en.html) · [PGDG apt](https://wiki.postgresql.org/wiki/Apt) · [Postgres memory settings](https://www.postgresql.org/docs/18/runtime-config-resource.html) · [Default privileges](https://www.postgresql.org/docs/18/sql-alterdefaultprivileges.html) · [Schemas](https://www.postgresql.org/docs/18/ddl-schemas.html)
