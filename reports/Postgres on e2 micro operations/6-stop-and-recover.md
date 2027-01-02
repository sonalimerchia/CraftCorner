# 6. Stop the VM, and recover

Part of [Postgres on e2 micro operations](../Postgres%20on%20e2%20micro%20operations.md). Needs [1. Setup](1-setup.md) and [4. Backup](4-backup.md).

## Overview

You will rarely stop this VM. Running it all month is free, so turning it off saves nothing. The usual interruption is the monthly [reboot for updates](5-updates.md#part-b-operating-system-updates-monthly).

| | When to use it | What happens |
|---|---|---|
| **Reboot** | Monthly updates | A few minutes offline. Postgres starts by itself |
| **Stop** | Changing the VM's machine type, service account or scopes | Disks, settings and the internal address are kept, and memory is cleared. It **stays off until you start it** |
| **Suspend** | Not useful here | Memory is saved to storage, [which is billed](https://docs.cloud.google.com/compute/docs/instances/suspend-stop-reset-instances-overview). After [60 days](https://docs.cloud.google.com/compute/docs/instances/suspend-resume-instance) Google discards it and the VM becomes stopped |

A planned stop has four parts: pause the app, back up, stop, then start and check. Allow about 15 minutes, plus the time for whatever you are changing.

Google can also interrupt the VM. For maintenance it normally [moves a running VM](https://docs.cloud.google.com/compute/docs/instances/host-maintenance-overview) to other hardware without shutting it down. If the hardware fails, it restarts the VM automatically, typically in about 3 minutes. It does **not** restart a VM that you stopped yourself.

None of this has been run on a real VM. The Google behaviour comes from its docs; recovery times are estimates.

### While the VM is off

- **The app does not work.** Requests that need the database fail. New backend instances cannot start if you use the startup probe from [the Go guide](../Postgres%20from%20Go%20gRPC%20backend.md#11-build-and-deploy).
- **Saved data is safe.** Anything Postgres confirmed as saved is on disk. A request in progress may be lost.
- **Backups do not run.** If the nightly one is missed, it runs after the next start.
- **You get an email** from the `pg-health` check after about 30 minutes, and from `pg-backup` if a nightly run is missed.
- **The disks still count** towards your free 30 GB.

## Prerequisites

- The last backup succeeded: the `pg-backup` check in healthchecks.io is green.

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

To log in to the VM: `gcloud compute ssh "$VM" --zone="$ZONE" --tunnel-through-iap`.

## Planned stop and start

### 1. Pause the app (Laptop)

```bash
gcloud run services update "$SERVICE" --region="$REGION" --scaling=0
```

**Why:** Nobody can be halfway through saving something when the database goes away, and the backup in the next step contains every change.

If the stop will be longer than 30 minutes, also pause the `pg-health` check in healthchecks.io. It resumes at the next ping.

### 2. Take a backup (VM)

```bash
sudo systemctl start pg-backup.service && echo "backup OK"
```

**Why:** A stopped VM is not guaranteed to start again straight away, because [its zone can be full](https://docs.cloud.google.com/compute/docs/instances/stop-start-instance). With this backup you can rebuild elsewhere and lose nothing. Continue only if it prints `backup OK`.

### 3. Stop the VM (Laptop)

```bash
gcloud compute instances stop "$VM" --zone="$ZONE"
gcloud compute instances describe "$VM" --zone="$ZONE" --format="value(status)"
```

**Why:** This asks Debian to shut down properly, so Postgres can close its files cleanly. Google [allows up to 120 seconds](https://docs.cloud.google.com/compute/docs/instances/suspend-stop-reset-instances-overview) before it cuts the power.

**Check:** the status is `TERMINATED`. That is Google's word for stopped; nothing has been deleted.

### 4. Make your change (Laptop)

Do whatever you stopped the VM for. For example, if 1 GB of memory is no longer enough:

```bash
gcloud compute instances set-machine-type "$VM" --zone="$ZONE" --machine-type=e2-small
```

**Why:** Some settings can only be changed while the VM is off. **Only `e2-micro` is free**, so any other machine type is billed by the hour. To go back, stop the VM and run the same command with `e2-micro`.

### 5. Start it (Laptop)

```bash
gcloud compute instances start "$VM" --zone="$ZONE"
```

**Why:** The disks, swap, Postgres and timers all come back by themselves, because setup enabled them at boot. The database keeps its address, `10.10.0.10`, so the backend needs no change.

If this fails with `ZONE_RESOURCE_POOL_EXHAUSTED`, see [The zone is full](#the-zone-is-full).

### 6. Check it (VM)

Wait about a minute, log in, then:

```bash
findmnt /var/lib/postgresql; swapon --show; pg_lsclusters; systemctl --failed
systemctl list-timers 'pg-*'
sudo systemctl start pg-health.service && echo healthy
```

**Why:** Check before the app starts writing again.

**Check:** the data disk is mounted, swap is on, version 18 is `online`, nothing has failed, both timers are listed, and the last line says `healthy`.

### 7. Turn the app back on (Laptop)

```bash
gcloud run services update "$SERVICE" --region="$REGION" --scaling=auto
```

**Why:** The app stays off until you do this.

**Check:** open the app, load a project and save a small change.

## Recovery when something goes wrong

Start here, on the laptop:

```bash
gcloud compute instances describe "$VM" --zone="$ZONE" --format="value(status)"
```

| Result | Go to |
|---|---|
| `TERMINATED` or `SUSPENDED` | [The VM stopped unexpectedly](#the-vm-stopped-unexpectedly) |
| `RUNNING`, and you can log in | [Postgres does not start](#postgres-does-not-start) |
| `RUNNING`, but you cannot log in | [The VM does not boot](#the-vm-does-not-boot) |
| Not found | [The VM is gone](#the-vm-is-gone) |

### The VM stopped unexpectedly

**1. Start it.** For `SUSPENDED`, use `resume` instead of `start`.

```bash
gcloud compute instances start "$VM" --zone="$ZONE"
```

**2. Let Postgres repair itself.** After a sudden stop it replays its change log, normally within seconds to a few minutes at this size. *Why: every confirmed change is written to that log first.* Do not delete anything in `pg_wal`; that is the log it needs.

```bash
# VM
sudo tail -n 30 /var/log/postgresql/postgresql-18-main.log
```

`database system was not properly shut down; automatic recovery in progress` is normal. Wait for `database system is ready to accept connections`.

**3. Run the checks** from [step 6](#6-check-it-vm), then take a backup.

**4. Find out why it stopped (Laptop).** *Why: if you do not know the cause, it may happen again.*

```bash
gcloud compute operations list --filter="targetLink~/instances/${VM}\$" \
  --sort-by=~insertTime --limit=10 --format="table(insertTime,operationType,user)"
```

`compute.instances.hostError` means Google's hardware failed. A `stop` lists the account that asked for it. Also check that billing is still active on the project.

### Postgres does not start

```bash
# VM
findmnt /var/lib/postgresql; df -h / /var/lib/postgresql
sudo journalctl -u postgresql@18-main -n 50 --no-pager
sudo tail -n 50 /var/log/postgresql/postgresql-18-main.log
```

| What you see | What to do |
|---|---|
| The data disk is not mounted | Run `sudo mount -a`, then `sudo systemctl start postgresql@18-main`. **Never run `mkfs` again:** it erases the database |
| A disk is 100% full | See [The data disk is filling up](2-maintenance.md#the-data-disk-is-filling-up) |
| An error that names a setting | Correct it in `/etc/postgresql/18/main/conf.d/` and start Postgres again |
| Errors about corrupt or missing files | Do not try repair commands. [Restore the backup](4-backup.md#restore-for-real) |

### The VM does not boot

```bash
# Laptop
gcloud compute instances get-serial-port-output "$VM" --zone="$ZONE" | tail -50
gcloud compute instances reset "$VM" --zone="$ZONE"
```

**Why:** The first command shows the boot messages even when you cannot log in, so read it before you reset. `reset` is like pressing the power button; Postgres then repairs itself as described above. If two resets do not help, build a new VM as in [The VM is gone](#the-vm-is-gone).

### The zone is full

`ZONE_RESOURCE_POOL_EXHAUSTED` means that Google has no free machines of this type in your zone. Your disks and data are fine.

1. **Try again** over the next few hours. *Why: this is often temporary, and waiting changes nothing else.*
2. **If you cannot wait, build a second VM in another zone.** Choose one that is not your current zone:

   ```bash
   export ZONE=us-central1-b
   ```

   Follow [Part B of the migration doc](3-migration.md#part-b-move-the-whole-database-to-another-vm), doing step 1 and then steps 4 to 8. Skip steps 2 and 3, because the old VM is off. *Why: the network covers the whole region, but disks belong to one zone, so the new VM starts from a backup.*
3. **Keep the old VM and its disks** until the new one has worked for a week or two. When you follow Part B step 9 to delete them, set `ZONE` back to the **old** zone first.

After a planned stop, you lose nothing, because of the backup in step 2. Otherwise you lose the changes since the last nightly backup. They are still on the old disk, so you can copy them across if the old VM starts later. Do not let the app use both databases.

### The VM is gone

Follow [Restore for real](4-backup.md#restore-for-real), in particular the paragraph that starts "If the whole VM is gone". Allow an hour or two.

Check first whether the data disk survived, and keep it if it did:

```bash
gcloud compute disks list --filter="name=pg-data"
```

**Why:** Setup turned on deletion protection for the VM and told Google not to delete `pg-data` with it. That disk may hold newer changes than the backup.

## Practise once

Do the planned stop and start once, right after setup and **before the database holds real data**. Skip step 4 and note how long it takes.

**Why:** You will find any mistake in the boot setup while it costs nothing, and you will know what normal looks like.

## Sources

[Stop and start](https://docs.cloud.google.com/compute/docs/instances/stop-start-instance) · [Suspend and resume](https://docs.cloud.google.com/compute/docs/instances/suspend-resume-instance) · [Suspend, stop and reset compared](https://docs.cloud.google.com/compute/docs/instances/suspend-stop-reset-instances-overview) · [Host maintenance and errors](https://docs.cloud.google.com/compute/docs/instances/host-maintenance-overview) · [Free tier](https://docs.cloud.google.com/free/docs/free-cloud-features) · [Cloud Run manual scaling](https://docs.cloud.google.com/run/docs/configuring/services/manual-scaling)
