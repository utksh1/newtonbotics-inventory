# PostgreSQL backup and restore runbook

PostgreSQL contains inventory movements, member and loan records, audit data, authentication state, and component images. Redis contains expiring sessions and caches; it is not the source of durable inventory data. A restore must include PostgreSQL and must invalidate all sessions in Redis.

## Proposed pilot targets

| Control | Pilot target | Owner / status |
| --- | --- | --- |
| Backup frequency | Daily automated encrypted backup | Provider setup pending |
| Retention | 30 daily copies and 12 month-end copies | Confirm with club owner |
| Encryption | Provider-managed encryption at rest plus encrypted transfer; restrict restore keys to named operators | Provider setup pending |
| RPO | 24 hours | Proposed; owner acceptance pending |
| RTO | 4 hours | Proposed; owner acceptance pending |
| Restore owner | Named club operations owner | TBD |
| Failure alert | Page/email the restore owner when a scheduled backup or verification fails | Provider setup pending |

## Scheduled backup

Configure the selected provider to run `pg_dump` daily against the production PostgreSQL database using a credential injected by its secret manager. Write the custom-format archive to encrypted off-site object storage. Deny public access, restrict deletion to backup operators, and verify the provider's retention lock/versioning behavior. Do not store the dump, URL, or password in the repository.

Equivalent manual command for a protected operator environment:

```sh
umask 077
pg_dump --format=custom --no-owner --no-acl \
  --file="newtonbotics-$(date -u +%Y%m%dT%H%M%SZ).dump" \
  "$DATABASE_URL"
```

After upload, record the object identifier, size, checksum, encryption state, and backup completion time in the provider's protected operations log. A successful `pg_dump` exit code alone does not prove that a backup can be restored.

## Restore drill

Run this drill at initial launch and at least quarterly. Use an isolated, empty verification database with the same supported PostgreSQL major version. Keep it inaccessible to members and prevent its credentials from being used by the production service.

```sh
createdb "$RESTORE_DATABASE_NAME"
pg_restore --no-owner --no-acl \
  --dbname="$RESTORE_DATABASE_URL" \
  newtonbotics-verified-backup.dump
```

Supply the restore host, operator, and credential through the provider's protected `PGHOST`, `PGUSER`, and `PGPASSWORD` settings, and set `RESTORE_DATABASE_NAME` to the isolated database. If the provider requires its managed database interface to create the empty database, use that interface first, then run only `pg_restore`. Capture command output and elapsed time. Do not restore a backup over production during this verification.

Check the restored data:

```sql
SELECT count(*) AS members FROM members;
SELECT count(*) AS components FROM components;
SELECT count(*) AS movements FROM stock_movements;
SELECT count(*) AS images FROM component_images;
SELECT count(*) AS audit_rows FROM audit_logs;
```

Compare the restored counts with an operations snapshot from near the backup timestamp and record the timestamp difference; normal changes after the dump can change live counts. Open at least one restored component image through the API or verify its stored byte count and SHA-256 against a known source record. Run the application's reconciliation endpoint for representative components and confirm no invariant failures. Once the database check is done, delete the isolated restored database according to the provider's secure disposal process.

After restoring production data during an incident, clear Redis session keys or use a fresh Redis database so revoked/old sessions cannot become valid again. Restart the application only after the restored database and Redis are ready.

## Restore drill record

| Field | Record |
| --- | --- |
| Backup object ID and timestamp | Not run; production backup unavailable |
| PostgreSQL source / restore versions | TBD |
| Restore operator | TBD |
| Restore start/end and elapsed time | Not run |
| Members / components / movements / images / audit counts | Not run |
| Sample image hash check | Not run |
| Reconciliation check | Not run |
| Result and follow-up ticket owner | Pending provider setup |

Record every scheduled backup failure and restore drill result here or in the protected operations log. A failed backup alert remains open until a new backup is created and successfully restored.
