# Prefix backup and recovery

The project backs up both Wine prefixes together and requires the exact Wine
package version `10.0~repack-6`. Backups and checksum sidecars are stored under
`${XDG_DATA_HOME:-$HOME/.local/share}/parrot-wine32/backups/` with mode `0600`
inside an owner-only directory.

## Create a backup

Close Wine applications first. The scripts also acquire the project lock and
refuse to proceed while any labeled parrot-wine32 container is running.

```bash
./scripts/backup-prefixes.sh
```

The archive contains both `prefix32` and `prefix64`, architecture metadata,
the exact Wine version, and current uid/gid. It has a companion `.sha256` file.
Keep both files together. Move or copy them only to a private destination.

## Restore

Keep the archive and its `.sha256` companion together, then run:

```bash
./scripts/restore-prefixes.sh /absolute/path/to/parrot-wine32-prefixes.tar.gz
```

The restore verifies the checksum, metadata, Wine version, both architecture
headers, ownership, archive member types, and paths before extraction. It
rejects links, special files, traversal paths, duplicate entries, foreign
owners, world-writable modes, and archives larger than the configured safety
limits. Extraction occurs in a private staging directory.

If both active prefixes exist, the script displays a replacement warning and
requires the exact response `RESTORE PREFIXES`. A one-prefix partial
installation is refused. For a replacement it creates a recovery
backup of both existing prefixes before swapping. Declining the prompt leaves
the current prefixes unchanged. The script never terminates Wine processes.

Restore activation writes a private transaction journal before moving either
prefix. If interrupted, the next launcher, setup, backup, restore, or purge
operation takes the project lock and attempts to restore the pre-restore
prefixes from the journal's staging directory. A damaged journal or recovery
directory causes an explicit refusal; it is not silently discarded.

## Limitations

- Backups are tied to the current uid/gid and exact Wine version; they are not
  portable across arbitrary users or Wine upgrades.
- The checksum detects accidental modification, not malicious replacement by
  someone who can also replace the archive and checksum.
- The backup includes Wine prefixes only, not apps or exchange files.
- Keep an additional copy outside the project data root for protection against
  storage loss. `rollback.sh --purge-data` removes the project backup directory
  too, but requires the separate `PURGE DATA` confirmation.
