# Running Postgres on a free VM

Run PostgreSQL 18 on Debian 13 on one e2-micro VM in `us-central1`, keep it off the public internet, and let only your Cloud Run backend reach it. By list prices this costs **about $0/month**, provided you avoid a public IPv4 address (about $3.65/month) and stay within 30 GB of standard disk and 5 GB of backups. Schema changes go through ent and Atlas over an SSH tunnel, a nightly dump goes to Cloud Storage, and three free heartbeat checks email you when something stops or looks wrong. In return you accept three limits: up to 24 hours of data loss, a few minutes of downtime for updates, and roughly an hour of your time a month. **None of this has been run on a real e2-micro.** Outbound IPv6 is the piece most likely to surprise you, so setup tests it early and includes a fallback.

## Six guides, in the order to use them

Each guide has an overview, prerequisites, numbered steps with a reason and usually a check, and a rollback or troubleshooting section. They all use the same names, which are listed at the top of the setup guide.

| Order | Guide | When |
|---|---|---|
| 1 | [Setup](Postgres%20on%20e2%20micro%20operations/1-setup.md) | Once |
| 2 | [Backup and restore](Postgres%20on%20e2%20micro%20operations/4-backup.md) | Straight after setup, before you store real data. Restore drill every quarter |
| 3 | [Maintenance](Postgres%20on%20e2%20micro%20operations/2-maintenance.md) | One-time setup next, then about 15 minutes a month. A weekly review runs by itself |
| 4 | [Migration](Postgres%20on%20e2%20micro%20operations/3-migration.md) | Every schema change. Part B covers moving the whole database |
| 5 | [Updates](Postgres%20on%20e2%20micro%20operations/5-updates.md) | Monthly for the system, every two months for Postgres, every few years for a major version |
| 6 | [Stop the VM, and recover](Postgres%20on%20e2%20micro%20operations/6-stop-and-recover.md) | Rarely. Practise once after setup, and use it when the VM is down |

To connect your backend, see [Use Postgres from the Go gRPC backend](Postgres%20from%20Go%20gRPC%20backend.md).

One habit links them all: **run a backup before every migration, update or manual fix**, and continue only if it succeeds.

## The design keeps the database private and disposable

The VM has an internal address for Cloud Run, a free IPv6 address for outbound traffic, and no public IPv4. The firewall admits only Google's SSH proxy and the Cloud Run subnet. **Inbound IPv6 stays blocked**, which is [Google's default](https://docs.cloud.google.com/compute/docs/ip-addresses/configure-ipv6-address). Postgres data sits on its own 20 GB disk, so a full system disk cannot stop the database from writing.

Permissions limit the damage from a break-in. The backend's role, `app_rw`, can change rows but not tables; only `app_owner`, used through your tunnel, can change the schema. The VM's service account can add backup files but [cannot read, overwrite or delete them](https://docs.cloud.google.com/storage/docs/access-control/iam-roles).

| Decision | Choice | Main reason |
|---|---|---|
| Postgres version | 18, not 19 | A year of fixes; [supported until November 2030](https://www.postgresql.org/support/versioning/) |
| Cloud Run connection | Direct VPC egress | [No compute charge](https://docs.cloud.google.com/run/docs/configuring/connecting-vpc), unlike a VPC connector |
| Backup method | Nightly full dump | Simple and portable. Postgres advises [full backups for small databases](https://www.postgresql.org/docs/current/continuous-archiving.html) |
| Migration tool | Standard Atlas binary, free features only | The Community binary [cannot read ent schemas](https://github.com/ariga/atlas/blob/master/cmd/atlas/internal/cmdext/cmdext.go) |
| Undoing a migration | Write a new one, or restore | `migrate lint` [became paid](https://atlasgo.io/blog/2025/10/28/v038-analyzers-pii-and-migration-hooks); treat `migrate down` as paid too |
| Major upgrade | `pg_upgradecluster`, dump method | Rebuilds indexes and [keeps the old copy](https://manpages.debian.org/trixie/postgresql-common/pg_upgradecluster.1.en.html) |

## Small mistakes are what break the $0 target

The [free tier](https://docs.cloud.google.com/free/docs/free-cloud-features) covers one e2-micro's hours, 30 GB of standard disk, 5 GB of regional storage and 1 GB of internet traffic a month. The design uses all 30 GB of disk, so anything extra is billed.

| Watch out for | Approximate cost |
|---|---|
| Public IPv4 address | [$3.65/month](https://cloud.google.com/vpc/network-pricing) |
| Cloud NAT, often suggested as a workaround | [$4.67/month](https://cloud.google.com/nat/pricing) before traffic |
| The Console's default "balanced" disk, 30 GB | [$3.00/month](https://cloud.google.com/compute/disks-image-pricing) |
| Disk beyond 30 GB | [$0.04 per GB-month](https://cloud.google.com/compute/disks-image-pricing) |
| A second VM during a move | About $0.24 a day |

A budget alert warns you but [does not stop spending](https://docs.cloud.google.com/billing/docs/how-to/budgets). Look at a real bill after a day or two; the $0 figure comes from price pages.

## What is proven and what is not

**Tested locally.** The backup script, full restore, health check, role permissions and nearly all of the SQL ran on Postgres 14.5 on macOS, with uploads and pings faked. The main `gcloud` commands for the network, VM, firewall, secret and bucket were accepted by the real CLI against a fake API. This confirmed that the VM request asks for IPv6 and no IPv4. Atlas's `migrate diff`, `validate`, `apply` and `status` ran without an account on a local Postgres 18.7. Earlier research also uploaded through the real CLI to a mock bucket that allowed only file creation.

**From documentation or source code only.** This covers everything on a real VM: the systemd units, the Postgres 18 packages, Cloud Run networking, all update and upgrade steps, and the Docker restore drill.

**Least certain, so check these first:**

- **Outbound traffic without IPv4.** The package servers, healthchecks.io and Google's APIs all publish IPv6 addresses, and Google APIs are also reachable through [Private Google Access](https://docs.cloud.google.com/vpc/docs/configure-private-google-access). No source shows the whole combination working. Setup step 5 tests it.
- **Memory.** The Postgres settings are estimates. Nobody measured gcloud uploads or a major upgrade, which runs two servers at once, on 1 GB of RAM.
- **Undoing a major upgrade.** That sequence was worked out from how the tools behave. Rehearse it if you would depend on it.

## Conclusion

The hard part of running this database is noticing when something silently stops: backups, security updates, the bill. That is why the heartbeats and the quarterly restore drill matter more than any Postgres setting. The quarter-core CPU and slow disk suit one user well, and a missing index will hurt long before the configuration does.

The design is also easy to leave. A nightly dump restores to any server running the same or a newer Postgres, so if the upkeep stops being worthwhile, moving to a managed service is an afternoon's work. Google's smallest starts at [about $7.70 a month](https://cloud.google.com/sql/pricing) before storage.
