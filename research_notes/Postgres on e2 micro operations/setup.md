# Setting up self-hosted PostgreSQL on a Google Cloud e2-micro (Always Free) for a Cloud Run client

Research date 2027-01-01. The commands below were assembled from documentation. **They were not run**: no cloud resources were created and `gcloud` is not installed on the research machine. The writer should keep the "verify" commands in the guide. `UPPERCASE` values are placeholders.

## 1. What does the Always Free tier cover, and what causes surprise charges?

### Takeaway
One e2-micro in us-west1, us-central1 or us-east1, 30 GB-months of **pd-standard** disk and 1 GB/month of egress are free. An external IPv4 address is **not** (about $3.65/month), nor are balanced disks or snapshots. Create the VM with no external IPv4 and state the disk type explicitly.

### Cited Findings
**Limits**
- Free: 1 non-preemptible `e2-micro` per month in Oregon `us-west1`, Iowa `us-central1` or South Carolina `us-east1`; 30 GB-months standard persistent disk; 1 GB outbound transfer from North America per month (excluding China and Australia). Page last updated 2026-12-22 — [Free Tier features](https://docs.cloud.google.com/free/docs/free-cloud-features)
- The VM limit is by hours, not by instance: all e2-micro use is summed across the three regions up to the hours in the month — [Free Tier features](https://docs.cloud.google.com/free/docs/free-cloud-features)
- Overage is billed at standard rates; the billing account must be active and in good standing — [Free Tier features](https://docs.cloud.google.com/free/docs/free-cloud-features)
- Cloud Run (request-based billing): 2M requests, 360,000 GB-seconds and 180,000 vCPU-seconds per month. Secret Manager: 6 active secret versions and 10,000 accesses per month — [Free Tier features](https://docs.cloud.google.com/free/docs/free-cloud-features)
- A Secret Manager version counts as active when Enabled *or Disabled*; destroyed versions are free — [Secret Manager pricing](https://cloud.google.com/secret-manager/pricing)

**Disk types**
- Only "Standard provisioned space" has a free band (0-30 GiB, per account); above that it is $0.000054795/GiB-hour. Balanced is $0.000136986/GiB-hour and SSD $0.000232877/GiB-hour with no free band — [Disk pricing](https://cloud.google.com/compute/disks-image-pricing)
- **Console default is `pd-balanced`; gcloud/API default is `pd-standard`** — [Disk performance](https://docs.cloud.google.com/compute/docs/disks/performance)

**External IPv4**
- In use on a standard VM, static or ephemeral: $0.005/hour. Reserved but unused static: $0.01/hour. The IP free tier is only *one hour per month per account* — [VPC network pricing](https://cloud.google.com/vpc/network-pricing)
- A static IP attached to a *stopped* VM still counts as in use; an ephemeral one is released on stop — [VPC network pricing](https://cloud.google.com/vpc/network-pricing)
- The $0.005 rate dates from 2024-02-01 (previously $0.004) — [Pricing announcement](https://cloud.google.com/vpc/pricing-announce-external-ips)
- The Free Tier page does not list external IPs among free items — [Free Tier features](https://docs.cloud.google.com/free/docs/free-cloud-features). A December 2026 third-party write-up reaches the same conclusion ($3.65/month IPv4, $3.00/month for a 30 GiB balanced disk) — [TabNews](https://www.tabnews.com.br/gonzalogjuka/a-vm-gratis-do-gcp-cobra-mesmo-assim-usd-3-65-por-mes-de-ipv4-usd-3-00-de-disco-balanced-e-a-regiao-errada)
- **External IPv6 addresses on VMs, and external IPv6 ranges on subnets, are not charged. Internal IPs, static or ephemeral, are not charged** — [VPC network pricing](https://cloud.google.com/vpc/network-pricing)

**Snapshots and traffic**
- Snapshots are not in the current Compute Engine free list — [Free Tier features](https://docs.cloud.google.com/free/docs/free-cloud-features). Regional standard snapshots are $0.05/GB-month in us-central1, billed on compressed incremental size — [Disk pricing](https://cloud.google.com/compute/disks-image-pricing)
- Inbound transfer is free. Same-zone VM traffic over internal IPv4 is free; cross-zone in the same region is $0.01/GiB — [VPC network pricing](https://cloud.google.com/vpc/network-pricing)
- "Always Free usage limits do not apply to Standard Tier" networking; Standard Tier has its own 200 GiB/month free band — [VPC network pricing](https://cloud.google.com/vpc/network-pricing)

**Machine**
- e2-micro: 2 vCPUs, 0.25 fractional vCPU, 1 GB memory, egress up to 1 Gbps. Each vCPU sustains 12.5% of CPU time (25% total), can burst to 100%, and at full use the burst lasts about 30 s (token bucket). Bursting is not charged extra — [General-purpose machines](https://docs.cloud.google.com/compute/docs/general-purpose-machines)
- pd-standard maximums are 0.75 read IOPS, 1.5 write IOPS and 0.12 MiB/s per GiB, computed on the *combined* size of the pd-standard volumes on the VM — [Disk performance](https://docs.cloud.google.com/compute/docs/disks/performance)

**Budgets**
- An alerts-only budget does not cap spending — [Budgets](https://docs.cloud.google.com/billing/docs/how-to/budgets)
- Recent change: "spend cap budgets" appeared in 2026 for a limited set of API-type services; they do not pause fixed usage from persistent compute or storage — [Spend cap budgets](https://docs.cloud.google.com/billing/docs/how-to/budgets-spend-caps). InfoQ reports Compute Engine, Cloud Storage and networking are not eligible — [InfoQ](https://infoq.com/news/2026/11/google-cloud-spend-caps) (both read through search summaries, not in full)

### Inferences
- 30 GiB of pd-standard gives at most about 22 read IOPS, 45 write IOPS and 3.6 MiB/s (0.75x, 1.5x, 0.12x). Disk is the tightest constraint after RAM: keep the working set cached and avoid swapping.
- Surprise-charge checklist: external IPv4; console-default balanced disk; wrong region; more than 30 GB of *provisioned* disk, including a temporary restore disk; a second e2-micro running during a rebuild or upgrade; snapshots; Cloud NAT; a Serverless VPC Access connector; internet egress over 1 GB.
- Set a $1 alerts-only budget before creating anything, and do not rely on a spend cap to stop VM charges.

### Gaps
- A web-search summary said an older Google free-tier page states there is no external IP charge. I searched the current text of that page and the free-tier page and found no such statement. Older blog posts may still repeat it. A real bill was not checked: look for the SKU "External IP Charge on a Standard VM" after a day.
- Older guides mention free snapshot storage; it is absent from the current page, and I did not find when it was removed.

## 2. What are the exact VM creation commands?

### Takeaway
Use Debian 13, a 10 GB boot disk plus a 20 GB data disk (both pd-standard), a custom VPC, a static internal IPv4, no external IPv4, a dedicated service account with no roles, Shielded VM and deletion protection.

### Cited Findings
- Debian 13 has full support until 2028-08-09 and LTS until 2030-06-30 — [Debian trixie](https://www.debian.org/releases/trixie/)
- Compute Engine offers image families `debian-12`, `debian-13` and Ubuntu 24.04 and 26.04 LTS — [OS details](https://docs.cloud.google.com/compute/docs/images/os-details)
- Debian 13 changes that matter here: `/tmp` is a tmpfs that may take up to 50% of RAM, and `/etc/sysctl.conf` is no longer read, so use `/etc/sysctl.d/` — [trixie release notes](https://www.debian.org/releases/trixie/release-notes/issues.en.html)
- `--no-address` creates no external IP; `--stack-type` defaults to `IPV4_ONLY`; `--private-network-ip` sets the internal IPv4; maintenance policy defaults to `MIGRATE`; `--create-disk` type defaults to pd-standard — [gcloud instances create](https://docs.cloud.google.com/sdk/gcloud/reference/compute/instances/create)
- Secure Boot is **not** on by default — [gcloud instances create](https://docs.cloud.google.com/sdk/gcloud/reference/compute/instances/create); vTPM and integrity monitoring are — [Shielded VM](https://docs.cloud.google.com/compute/shielded-vm/docs/shielded-vm)
- `--deletion-protection` blocks deletion but not stop, restart or modification — [gcloud instances create](https://docs.cloud.google.com/sdk/gcloud/reference/compute/instances/create); it can be added later with `gcloud compute instances update` — [Deletion protection](https://docs.cloud.google.com/compute/docs/instances/preventing-accidental-vm-deletion)
- Subnets with IPv6 ranges need a custom-mode VPC; flags are `--stack-type=IPV4_IPV6 --ipv6-access-type=EXTERNAL --ipv6-network-tier=PREMIUM` — [Create VPC networks](https://docs.cloud.google.com/vpc/docs/create-modify-vpc-networks)
- Google's recommended format command is `mkfs.ext4 -m 0 -E lazy_itable_init=0,lazy_journal_init=0,discard`, with a UUID entry in `/etc/fstab` — [Format and mount](https://docs.cloud.google.com/compute/docs/disks/format-mount-disk-linux)

**Proposed commands** (assembled from the references above)
```bash
export PROJECT_ID=... REGION=us-central1 ZONE=us-central1-a
gcloud config set project $PROJECT_ID
gcloud services enable compute.googleapis.com run.googleapis.com \
  secretmanager.googleapis.com iap.googleapis.com

gcloud compute networks create db-net --subnet-mode=custom
# VM subnet: dual-stack so the VM gets a free external IPv6 for package downloads
gcloud compute networks subnets create db-subnet --network=db-net --region=$REGION \
  --range=10.10.0.0/28 --stack-type=IPV4_IPV6 --ipv6-access-type=EXTERNAL \
  --ipv6-network-tier=PREMIUM --enable-private-ip-google-access
# Cloud Run subnet: IPv4 only, /26 minimum
gcloud compute networks subnets create run-subnet --network=db-net --region=$REGION \
  --range=10.10.1.0/26

gcloud compute addresses create pg-internal-ip --region=$REGION \
  --subnet=db-subnet --addresses=10.10.0.10

gcloud iam service-accounts create pg-vm --display-name="Postgres VM"

gcloud compute instances create pg-vm --zone=$ZONE --machine-type=e2-micro \
  --image-family=debian-13 --image-project=debian-cloud \
  --boot-disk-size=10GB --boot-disk-type=pd-standard \
  --create-disk=name=pg-data,size=20GB,type=pd-standard,device-name=pg-data,auto-delete=no \
  --subnet=db-subnet --private-network-ip=10.10.0.10 \
  --no-address --stack-type=IPV4_IPV6 --ipv6-network-tier=PREMIUM \
  --service-account=pg-vm@$PROJECT_ID.iam.gserviceaccount.com --scopes=cloud-platform \
  --shielded-secure-boot --shielded-vtpm --shielded-integrity-monitoring \
  --metadata=enable-oslogin=TRUE --tags=postgres --deletion-protection

# SSH only through IAP; Postgres only from the Cloud Run subnet
gcloud compute firewall-rules create allow-iap-ssh --network=db-net --direction=INGRESS \
  --action=allow --rules=tcp:22 --source-ranges=35.235.240.0/20 --target-tags=postgres
gcloud compute firewall-rules create allow-run-postgres --network=db-net --direction=INGRESS \
  --action=allow --rules=tcp:5432 --source-ranges=10.10.1.0/26 --target-tags=postgres

# Verify: type pd-standard, sizes total 30, no natIP
gcloud compute disks list --format="table(name,type.basename(),sizeGb,zone.basename())"
gcloud compute instances describe pg-vm --zone=$ZONE --format="yaml(networkInterfaces)"
```
Mount the data disk **before installing Postgres**:
```bash
sudo mkfs.ext4 -m 0 -E lazy_itable_init=0,lazy_journal_init=0,discard /dev/disk/by-id/google-pg-data
sudo mkdir -p /var/lib/postgresql
echo "UUID=$(sudo blkid -s UUID -o value /dev/disk/by-id/google-pg-data) /var/lib/postgresql ext4 discard,defaults,nofail 0 2" | sudo tee -a /etc/fstab
sudo systemctl daemon-reload && sudo mount -a && findmnt /var/lib/postgresql
```

### Inferences
- **Debian 13 recommended**: longest remaining runway, a PGDG-supported release, and lean. Debian 12 is older; Ubuntu LTS would also work.
- **Separate data disk recommended**: the OS can be rebuilt, or the disk reattached, without touching data, and a full root filesystem does not stop Postgres writing. Since IOPS follow the combined size, splitting loses no performance. Trade-off: the 30 GB allowance is fully used. A single 30 GB boot disk is the simpler alternative.
- Static internal IP: Cloud Run is configured with this address, so it must survive a VM rebuild.
- A dedicated service account with **no roles** avoids handing the VM whatever the default account can do; `cloud-platform` scope lets IAM be the only control, so the backup guide can later grant one bucket. `--no-service-account --no-scopes` is stricter if the VM never calls Google APIs.
- Put the VM and Cloud Run in the same free-tier region.

### Gaps
- Commands not executed. In particular, confirm the combination `--no-address` with external IPv6, and that the address shows up on first boot.

## 3. How do I reach the VM with no external IPv4, and how does the VM reach apt?

### Takeaway
Use IAP TCP forwarding for SSH, and carry psql inside that SSH session. For packages, give the VM a free external **IPv6** address (ingress is denied by default); keep a temporary external IPv4 as the fallback. Cloud NAT costs about $4.67/month.

### Cited Findings
**IAP**
- Allow ingress from `35.235.240.0/20`. Roles: `roles/iap.tunnelResourceAccessor`, `roles/compute.instanceAdmin.v1`, plus `roles/iam.serviceAccountUser` where a service account is attached; project Owners can already use IAP forwarding — [IAP TCP forwarding](https://docs.cloud.google.com/iap/docs/using-tcp-forwarding)
- Commands: `gcloud compute ssh VM --tunnel-through-iap --zone ZONE` and `gcloud compute start-iap-tunnel VM PORT --local-host-port=localhost:LOCAL_PORT --zone=ZONE` — [IAP TCP forwarding](https://docs.cloud.google.com/iap/docs/using-tcp-forwarding)
- IAP is not meant for bulk transfer and disconnects after 1 hour of inactivity — [IAP TCP forwarding](https://docs.cloud.google.com/iap/docs/using-tcp-forwarding)
- IAP features that protect Google Cloud resources are offered at no charge (load balancing, if needed, is billed) — [IAP pricing](https://cloud.google.com/iap/pricing)

**Outbound options**

| Option | Cost | Notes |
|---|---|---|
| External IPv6 (dual-stack) | $0 for the address | [VPC pricing](https://cloud.google.com/vpc/network-pricing) |
| Temporary external IPv4 | $0.005/hour while attached; first hour per month free | [VPC pricing](https://cloud.google.com/vpc/network-pricing) |
| Permanent external IPv4 | about $3.65/month | [VPC pricing](https://cloud.google.com/vpc/network-pricing) |
| Cloud NAT, 1 VM | $0.0014/hour + $0.005/hour for its IP + $0.045/GiB | [NAT pricing](https://cloud.google.com/nat/pricing) |
| Private Google Access | No charge found | Google APIs and services only, not apt.postgresql.org — [Private Google Access](https://docs.cloud.google.com/vpc/docs/private-google-access) |

- An implied deny-ingress rule blocks incoming IPv6 connections unless a rule allows them — [Configure IPv6](https://docs.cloud.google.com/compute/docs/ip-addresses/configure-ipv6-address)
- A subnet's IPv6 access type cannot be changed once set — [gcloud subnets create](https://docs.cloud.google.com/sdk/gcloud/reference/compute/networks/subnets/create)

**Commands**
```bash
gcloud compute ssh pg-vm --zone=$ZONE --tunnel-through-iap
# psql from a laptop: local port 5433 -> the VM's localhost:5432, via SSH over IAP
gcloud compute ssh pg-vm --zone=$ZONE --tunnel-through-iap -- -N -L 5433:localhost:5432

# On the VM: is IPv6 outbound working?
ip -6 addr show scope global; curl -6 -sI https://apt.postgresql.org | head -1

# Fallback if not: attach an IPv4 briefly, then REMOVE it
gcloud compute instances add-access-config pg-vm --zone=$ZONE
gcloud compute instances describe pg-vm --zone=$ZONE --format="value(networkInterfaces[0].accessConfigs[0].name)"
gcloud compute instances delete-access-config pg-vm --zone=$ZONE --access-config-name="NAME_FROM_ABOVE"
```

### Inferences
- NAT arithmetic: (0.0014 + 0.005) x 730 = about $4.67/month before data, more than a plain external IPv4.
- DNS lookups on 2027-01-01 returned IPv6 (AAAA) records for apt.postgresql.org, deb.debian.org, security.debian.org, www.postgresql.org and packages.cloud.google.com, so all the repositories needed should be reachable over IPv6. Hosts without IPv6 will not be reachable.
- Package downloads are inbound traffic, hence free; only tiny requests count towards the 1 GB egress.
- SSH port-forwarding is better than an IAP tunnel straight to 5432: it needs no firewall rule or `pg_hba.conf` entry for the IAP range.
- Never add an ingress rule with source `::/0`; the IPv6 address is public, and the firewall is what protects it.

### Gaps
- No source demonstrates this exact pattern (free-tier Debian 13, IPv6-only internet, apt) end to end. It is inferred from the docs and DNS, so the guide must include the `curl -6` check and the fallback.

## 4. How should Cloud Run connect privately?

### Takeaway
Use Direct VPC egress with `--vpc-egress=private-ranges-only` and a dedicated /26 subnet. It has no compute charge; a Serverless VPC Access connector always runs at least two billed instances.

### Cited Findings
- With Direct VPC egress you pay only network egress and no compute charges; it has lower latency and higher throughput than connectors, is GA, and is available in all regions — [Compare Direct VPC and connectors](https://docs.cloud.google.com/run/docs/configuring/connecting-vpc)
- Connectors: minimum 2 instances, no scale-in, a /28 range; Google recommends Direct VPC egress instead — [Serverless VPC Access](https://docs.cloud.google.com/vpc/docs/serverless-vpc-access). Instances bill as Compute Engine VMs — [VPC pricing](https://cloud.google.com/vpc/network-pricing)
- The subnet must be `/26` or larger. Cloud Run reserves IPs in blocks of 16, uses 2x the instance count at steady state, and holds IPs up to 20 minutes after scale-down — [Direct VPC egress](https://docs.cloud.google.com/run/docs/configuring/vpc-direct-vpc)
- Instance IPs are ephemeral; **ingress rules to the VM must use the whole subnet range. Network tags on Cloud Run work for egress rules only** — [Direct VPC egress](https://docs.cloud.google.com/run/docs/configuring/vpc-direct-vpc)
- Limitations: connections may take a minute or more to establish at instance startup (Google suggests an HTTP startup probe that tests egress); connections may break during network maintenance; 30 s+ cold-start delays when combined with Cloud NAT; deleting the subnet requires a 1-2 hour wait — [Direct VPC egress](https://docs.cloud.google.com/run/docs/configuring/vpc-direct-vpc)
- The pricing page says transfer to VPC networks is billed like transfer from a VM, and also that transfer to Google Cloud resources in the same region is free — [Cloud Run pricing](https://cloud.google.com/run/pricing)
- Max instances can limit connections to a database but "can be exceeded for a brief period"; service-level maximum is recommended — [Maximum instances](https://docs.cloud.google.com/run/docs/configuring/max-instances)

**Command**
```bash
gcloud run deploy SERVICE --image=IMAGE --region=$REGION \
  --network=db-net --subnet=run-subnet --vpc-egress=private-ranges-only \
  --service-account=run-app@$PROJECT_ID.iam.gserviceaccount.com \
  --max-instances=3 \
  --set-env-vars=DB_HOST=10.10.0.10,DB_PORT=5432,DB_NAME=appdb,DB_USER=app_rw,DB_SSLMODE=require \
  --set-secrets=DB_PASSWORD=db-app-password:1
```

### Inferences
- `private-ranges-only` sends just internal addresses through the VPC, so ordinary internet calls do not need NAT. `all-traffic` would break them without NAT.
- At hobby scale the transfer charge is effectively $0 even if the $0.01/GiB cross-zone rate applies.
- The app must retry its first connection and discard broken pooled ones.

### Gaps
- The pricing page's two statements are not fully reconciled for Cloud Run to VM traffic; the amount is negligible here.

## 5. Which PostgreSQL version, and how is it installed?

### Takeaway
PostgreSQL 19 is the newest major (19.0, 2026-11-19), but I recommend **18 (18.7)**: it has had a year of fixes and is supported to November 2030. Install `postgresql-18` by name from PGDG.

### Cited Findings
| Major | Minor on 2027-01-01 | First release | End of life |
|---|---|---|---|
| 19 | 19.0 | 2026-11-19 | 2031-11-19 |
| 18 | 18.7 | 2025-09-25 | 2030-11-14 |
| 17 | 17.12 | 2024-09-26 | 2029-11-08 |
| 16 | 16.16 | 2023-09-14 | 2028-11-09 |
| 15 | 15.20 | 2022-10-13 | 2027-11-11 |

Source: [Versioning policy](https://www.postgresql.org/support/versioning/)
- 14.25 was the last PostgreSQL 14 release; 14 is end-of-life — [November 2026 update](https://www.postgresql.org/message-id/attachment/208544/20261112updaterelease.md)
- Next minors: **2027-02-11**, then April, June, August, October and December. Version 20 is planned for September 2027 — [Roadmap](https://www.postgresql.org/developer/roadmap/)
- PGDG supports Debian 12 and 13, and Ubuntu 22.04, 24.04, 26.04 and 26.10. The plain `postgresql` meta-package follows the newest major, so name the version to stay on it — [PostgreSQL apt wiki](https://wiki.postgresql.org/wiki/Apt)
- Differences in 19 for anyone choosing it: JIT off by default; `io_workers` removed (replaced by `io_min_workers` and others); `max_locks_per_transaction` default 128; lz4 TOAST by default; parallel autovacuum; `REPACK` — [PostgreSQL 19 release notes](https://www.postgresql.org/docs/19/release-19.html)
- From version 18's `initdb`, data checksums are enabled by default — [initdb](https://www.postgresql.org/docs/18/app-initdb.html)

**Commands** (first two from the [apt wiki](https://wiki.postgresql.org/wiki/Apt))
```bash
sudo apt update && sudo apt install -y postgresql-common ca-certificates
sudo /usr/share/postgresql-common/pgdg/apt.postgresql.org.sh
sudo apt install -y postgresql-18
pg_lsclusters                                            # 18 main 5432 online, data under /var/lib/postgresql/18/main
sudo -u postgres psql -c 'select version()' -c 'show data_checksums'   # expect 18.x, on
```

### Inferences
- 19 is a reasonable alternative for a new database: it postpones the next major upgrade by a year. The case against is that it has had no minor release yet; 19.1 would be expected on 2027-02-11.
- Checksums matter because there is no replica: they reveal silent disk corruption before it ages into every backup.

### Gaps
- Package availability was read from the wiki, not by querying the repository.

## 6. Swap and postgresql.conf for 1 GB RAM; is PgBouncer needed?

### Takeaway
Add 2 GB of swap as an out-of-memory cushion, keep memory settings small, and cap connections. **Skip PgBouncer**: a small app pool with a Cloud Run instance cap does the job for one client.

### Cited Findings
**Memory and OOM**
- The kernel may kill Postgres, even the postmaster, when memory runs out. If memory is tight, more swap helps because the OOM killer acts only once RAM *and* swap are exhausted; the docs also suggest lowering `shared_buffers`, `work_mem`, `hash_mem_multiplier` or `max_connections` — [Linux memory overcommit](https://www.postgresql.org/docs/18/kernel-resources.html)
- `shared_buffers`: default 128MB; 25% of RAM is a reasonable start on a dedicated server with 1GB or more, and a smaller percentage below 1GB; above 40% is unlikely to help — [Resource settings](https://www.postgresql.org/docs/18/runtime-config-resource.html)
- `work_mem` (default 4MB) is *per operation*, so a query can use several multiples; hash operations get `hash_mem_multiplier` (2.0) times that — [Resource settings](https://www.postgresql.org/docs/18/runtime-config-resource.html)
- `maintenance_work_mem` defaults to 64MB, and autovacuum can allocate it up to `autovacuum_max_workers` times unless `autovacuum_work_mem` is set — [Resource settings](https://www.postgresql.org/docs/18/runtime-config-resource.html)
- Each parallel worker is a separate process with its own `work_mem`; setting `max_parallel_workers_per_gather` to 0 disables parallel query — [Resource settings](https://www.postgresql.org/docs/18/runtime-config-resource.html)
- `huge_pages` defaults to `try` and falls back silently; its benefit is mainly with large `shared_buffers` — [Resource settings](https://www.postgresql.org/docs/18/runtime-config-resource.html), [Kernel resources](https://www.postgresql.org/docs/18/kernel-resources.html)
- In 18 the default `io_method` is `worker` with 3 `io_workers` — [Resource settings](https://www.postgresql.org/docs/18/runtime-config-resource.html)

**Connections, planner, WAL**
- `max_connections` defaults to 100, and resources are sized from it — [Connection settings](https://www.postgresql.org/docs/18/runtime-config-connection.html)
- `effective_cache_size` is a planner assumption covering shared buffers plus kernel cache. `random_page_cost` defaults to 4.0, and magnetic disks may justify more. `jit` is on by default in 18 — [Query planning](https://www.postgresql.org/docs/18/runtime-config-query.html)
- JIT became off by default in 19 because its costing was "determined to be unreliable" — [PostgreSQL 19 release notes](https://www.postgresql.org/docs/19/release-19.html)
- `max_wal_size` defaults to 1GB (a soft limit; larger means longer crash recovery), `min_wal_size` to 80MB, and `checkpoint_completion_target` to 0.9. `wal_compression` trades CPU for less WAL — [WAL settings](https://www.postgresql.org/docs/18/runtime-config-wal.html)
- `autovacuum_max_workers` defaults to 3 — [Vacuum settings](https://www.postgresql.org/docs/18/runtime-config-vacuum.html)

**PgBouncer**
- It uses about 2 kB per connection — [PgBouncer features](https://www.pgbouncer.org/features.html)
- It is another service to patch: 1.26.2 (2026-12-15) fixed several CVEs, including authentication bypasses — [PgBouncer changelog](https://www.pgbouncer.org/changelog.html)

**Commands** (values are recommendations; see Inferences)
```bash
sudo fallocate -l 2G /swapfile && sudo chmod 600 /swapfile
sudo mkswap /swapfile && sudo swapon /swapfile
echo '/swapfile none swap sw 0 0' | sudo tee -a /etc/fstab
echo 'vm.swappiness = 10' | sudo tee /etc/sysctl.d/90-postgres.conf
sudo sysctl --system && free -h

sudo tee /etc/postgresql/18/main/conf.d/10-e2-micro.conf <<'CONF'
listen_addresses = '0.0.0.0'          # IPv4 only; firewall + pg_hba restrict it
max_connections = 30
shared_buffers = 192MB
effective_cache_size = 512MB
work_mem = 4MB
maintenance_work_mem = 64MB
autovacuum_work_mem = 32MB
autovacuum_max_workers = 2
max_parallel_workers_per_gather = 0
max_parallel_maintenance_workers = 0
io_workers = 2                        # 18 only: this name was removed in 19
jit = off
huge_pages = off
max_wal_size = 1GB
wal_compression = lz4
idle_in_transaction_session_timeout = 60s
CONF
sudo systemctl restart postgresql@18-main
sudo -u postgres psql -c "select name, error from pg_file_settings where error is not null"
```

### Inferences

| Setting | Why this value |
|---|---|
| `shared_buffers` 192MB | Between the 128MB default and 25% (256MB). Usable RAM is under 1 GB once the OS and agents load, where the docs advise a smaller share. 128MB is equally defensible. |
| `work_mem` 4MB | The default. 20 busy sessions each running one hash could already need 160MB. |
| `maintenance_work_mem` 64MB, `autovacuum_work_mem` 32MB, 2 workers | Caps background vacuuming at 64MB while manual index builds keep the default. |
| Parallelism 0 | The VM sustains a quarter of one core; workers only multiply memory. |
| `jit` off | Costs CPU, rarely helps small queries, and matches the newer default. |
| `random_page_cost` left at 4.0 | pd-standard is HDD-backed; the common SSD advice (1.1) does not apply. |
| `wal_compression` lz4 | Write IOPS are scarcer than the small CPU cost. |
| `max_wal_size` 1GB | The default; modest against a 20 GB disk. Do not raise it. |
| Checkpoint settings, `synchronous_commit` | Leave at defaults; do not disable durability for speed. |

- **Connection budget**: 3 instances x pool of 4 = 12. Old and new revisions may overlap during a deploy, giving 24. With `max_connections = 30` less the 3 default superuser slots ([Connection settings](https://www.postgresql.org/docs/18/runtime-config-connection.html)), 27 remain, leaving room for one migration or psql session.
- PgBouncer becomes worthwhile only if instances x pool size cannot be kept under about 25, for example with many services.
- Swap is a safety net: at about 22 read IOPS, routine swapping would be very slow. Sustained `si`/`so` in `vmstat 1` means settings must come down. Blog advice conflicts, some saying to disable swap; the PostgreSQL docs support having it on a memory-tight host.
- Because `/tmp` is in RAM on Debian 13, write dumps and large files to disk, or run `sudo systemctl mask tmp.mount` and reboot.

### Gaps
- No benchmark of these values on an e2-micro was found. They are derived from the official docs plus arithmetic.
- PGTune's source could not be retrieved, so these values were not compared with its output.
- Whether the Debian service unit already protects the postmaster from the OOM killer was not confirmed. Check with `systemctl show postgresql@18-main -p OOMScoreAdjust`.

## 7. Network listening, authentication, TLS, roles and secrets

### Takeaway
Three layers: the firewall admits only the Cloud Run subnet, `pg_hba.conf` admits only one role to one database over TLS with SCRAM, and that role cannot change the schema. The password lives in Secret Manager.

### Cited Findings
- `listen_addresses` controls which interfaces accept connections; `0.0.0.0` means all IPv4 and `::` all IPv6. The server starts if it can listen on *at least one* listed address — [Connection settings](https://www.postgresql.org/docs/18/runtime-config-connection.html)
- `password_encryption` defaults to `scram-sha-256`; MD5 is deprecated. Minimum TLS defaults to 1.2 — [Connection settings](https://www.postgresql.org/docs/18/runtime-config-connection.html)
- `pg_hba.conf` is read top to bottom and the first matching record decides — [pg_hba.conf](https://www.postgresql.org/docs/18/auth-pg-hba-conf.html)
- On Debian, `pg_createcluster` enables SSL with the self-signed "snakeoil" certificate if it exists and `postgres` is in the `ssl-cert` group — [pg_createcluster](https://manpages.debian.org/trixie/postgresql-common/pg_createcluster.1.en.html)
- `sslmode=require` encrypts but does not verify the server. `verify-ca` often gives enough protection with a local CA or self-signed certificate. The default, `prefer`, is not recommended for secure deployments — [libpq SSL](https://www.postgresql.org/docs/18/libpq-ssl.html)
- From PostgreSQL 15, ordinary users cannot create objects in `public` by default — [Schemas](https://www.postgresql.org/docs/18/ddl-schemas.html)
- `ALTER DEFAULT PRIVILEGES` affects only objects created later, by the named role — [ALTER DEFAULT PRIVILEGES](https://www.postgresql.org/docs/18/sql-alterdefaultprivileges.html)
- Cloud Run's identity needs `roles/secretmanager.secretAccessor`. Environment-variable secrets resolve at instance startup, so Google recommends pinning a version rather than `latest`; volume-mounted secrets are fetched when read — [Cloud Run secrets](https://docs.cloud.google.com/run/docs/configuring/services/secrets)

**Commands**
```bash
# pg_hba: only the app role, only its database, only the Cloud Run subnet, only TLS
echo 'hostssl appdb app_rw 10.10.1.0/26 scram-sha-256' | sudo tee -a /etc/postgresql/18/main/pg_hba.conf
sudo systemctl reload postgresql@18-main
sudo -u postgres psql -c 'show ssl' -c 'select line_number, error from pg_hba_file_rules where error is not null'
```
```sql
-- sudo -u postgres psql
CREATE ROLE app_owner LOGIN;             -- owns the schema, runs migrations
CREATE ROLE app_rw LOGIN CONNECTION LIMIT 25;  -- used by Cloud Run
\password app_owner
\password app_rw
CREATE DATABASE appdb OWNER app_owner;
REVOKE ALL ON DATABASE appdb FROM PUBLIC;
GRANT CONNECT ON DATABASE appdb TO app_rw;
\c appdb
CREATE SCHEMA app AUTHORIZATION app_owner;
GRANT USAGE ON SCHEMA app TO app_rw;
ALTER DEFAULT PRIVILEGES FOR ROLE app_owner IN SCHEMA app
  GRANT SELECT, INSERT, UPDATE, DELETE ON TABLES TO app_rw;
ALTER DEFAULT PRIVILEGES FOR ROLE app_owner IN SCHEMA app
  GRANT USAGE, SELECT ON SEQUENCES TO app_rw;
ALTER ROLE app_owner IN DATABASE appdb SET search_path = app;
ALTER ROLE app_rw IN DATABASE appdb SET search_path = app;
```
```bash
# From the laptop. Do this before the first deploy. Generate the password, paste it at the \password app_rw prompt, then store it
openssl rand -hex 24
read -rs PW && printf %s "$PW" | gcloud secrets create db-app-password --replication-policy=automatic --data-file=- ; unset PW
gcloud iam service-accounts create run-app
gcloud secrets add-iam-policy-binding db-app-password \
  --member=serviceAccount:run-app@$PROJECT_ID.iam.gserviceaccount.com --role=roles/secretmanager.secretAccessor
```
**Acceptance checks**
- `app_rw` connects from Cloud Run, and `select ssl, version from pg_stat_ssl where pid = pg_backend_pid()` returns `t`.
- As `app_rw`, `CREATE TABLE app.x(i int)` fails with permission denied.
- Reboot the VM: the data disk mounts, swap is on, and Postgres is online.

### Inferences
- Prefer `listen_addresses = '0.0.0.0'` to `'localhost,10.10.0.10'`. Since Postgres starts if *any* address binds, a boot where the network comes up late could leave it on localhost only. `0.0.0.0` avoids that and stays off the public IPv6 address, which `*` would include.
- `app_owner` connects only through the SSH tunnel (the VM's localhost), so leaked Cloud Run credentials cannot alter or drop tables. If migrations later run as a Cloud Run job, add a second `hostssl` line for `app_owner`.
- `\password` hashes on the client, so the plaintext stays out of the server log, unlike `CREATE ROLE ... PASSWORD '...'`.
- TLS level: `require` is a reasonable start inside a private VPC. For server verification, create a certificate for the VM, ship its public part with the app, and use `verify-ca`. Driver option names vary.
- Rotated secrets: destroy old versions, since disabled ones still count towards the free 6.

### Gaps
- That the snakeoil certificate is present on a Google Debian 13 image is unconfirmed; `show ssl` settles it. If off, run `sudo apt install ssl-cert` and set `ssl_cert_file` and `ssl_key_file`.
- The app's database driver is unknown, so pool and TLS option names are left generic.

## 8. Recently changed items to flag in the final report

### Takeaway
Several facts here are newer than most tutorials; older guides will conflict with them.

### Cited Findings
- PostgreSQL 19 was released 2026-11-19 — [Release notes](https://www.postgresql.org/docs/19/release-19.html); PostgreSQL 14 reached end-of-life in November 2026 — [Update announcement](https://www.postgresql.org/message-id/attachment/208544/20261112updaterelease.md)
- The roadmap lists minor releases every two months in 2027 (February, April, June, August, October, December) — [Roadmap](https://www.postgresql.org/developer/roadmap/)
- Data checksums are on by default in 18 — [initdb](https://www.postgresql.org/docs/18/app-initdb.html)
- Debian 13 ignores `/etc/sysctl.conf` and keeps `/tmp` in RAM — [trixie release notes](https://www.debian.org/releases/trixie/release-notes/issues.en.html)
- Spend cap budgets are new in 2026 but do not stop VM charges — [Spend cap budgets](https://docs.cloud.google.com/billing/docs/how-to/budgets-spend-caps)

### Inferences
- Setup order: budget, network, VM, data disk, swap, Postgres, config, roles, secret, Cloud Run, checks.
- Expected steady cost of the recommended design is $0/month before backups, within the free limits in section 1.

### Gaps
- Nothing was deployed, so the $0 figure is derived from price pages, not a bill.
