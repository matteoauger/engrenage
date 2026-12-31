# Applying mods

Mod sets under `data/staging/<game-version>/` are preparation only. Review and
apply them from the Mods page to replace `data/server_data/Mods` and, when
needed, select the prepared runner. Changing the version selector on the Mods
page does not activate a runner. A last-applied inventory is recorded in
`data/mod-deployment.json`; it is not a copy of the archives.

**Current safety limits:** Stop the game server before applying. Applying
leaves it stopped; start it separately after reviewing the deployment.
World/config backups and post-start readiness/rollback are not implemented.
Version changes and mod removal/replacement may therefore affect existing
worlds. Unmanaged live files and changes made outside Engrenage are blocked,
not deleted or silently adopted.

ZIP upload, cross-version import and live-mod adoption validate each archive
independently. Valid archives are committed together; rejected files are listed
with their reason and remain unchanged in their source. A shared-state conflict
or failed commit still fails the whole operation, and partial live adoption does
not mark the live Mods directory as clean.

The apply operation copies and verifies a complete candidate Mods directory
before swapping it into place. An interrupted swap uses a journal and the
previous Mods directory to restore the prior deployment at next manager boot,
before autostart. If boot reports deployment recovery failure, leave the game
server stopped and retain `data/server_data/.Mods.previous`,
`data/server_data/.Mods.candidate` and
`data/.mod-deployment-journal.json` for manual diagnosis; do not delete these
paths to force a start.
