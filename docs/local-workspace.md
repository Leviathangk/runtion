# Local workspace

Choose **Use local workspace** on the welcome screen. You can start writing without a Notion account, integration secret or internet connection. If you already have a Notion workspace open, choose **Local workspace** from the workspace menu at the top of the sidebar.

![An empty local workspace](images/local-empty-light.png)

- **New page** in the sidebar creates a top-level page. With a page open, Ctrl N (⌘N on macOS) adds a child page.
- **New database** starts with a title, status and due date. Use the same records in Table, Board, Calendar, Gallery and List. [Working with databases](databases.md)
- **Add cover** opens the image picker. You can also paste images and drop files on a page. Each file can be up to 20 MiB. Produktive stores its own copy, so moving the original later is fine.
- **Move to trash** removes the page and its children. The notification offers **Undo** briefly. Local pages have no separate Notion trash or 30-day recovery period.
- **Close local workspace** returns to the welcome screen without erasing any pages. Reopening the workspace restores it. Connecting to Notion opens a separate workspace.

Produktive remembers the selected workspace on this computer. An explicit `NOTION_TOKEN` environment variable takes priority when the app launches.

## Sync with iCloud Drive

Sync is **off by default**. You can keep using the local workspace if iCloud Drive is unavailable.

1. Open the local workspace on the first Mac.
2. Open **Settings → Workspace** and turn on **iCloud sync**.
3. Choose a private folder inside iCloud Drive. Produktive creates a **Produktive** folder there for its sync files. Cancelling leaves sync off.
4. Let the folder appear on the second Mac. Open its local workspace, turn on **iCloud sync** and choose the same folder. Selecting the existing **Produktive** folder itself also works.

![Workspace settings with iCloud sync off](images/local-settings-light.png)

On Windows and Linux, **Sync folder** lets you select a folder managed by your own sync software. The desktop app does not sign in to a cloud account on your behalf.

**What travels between computers?** Pages, child pages, database records, posted comments, covers and attachments. Unsubmitted drafts, Notion credentials, downloaded Notion pages and interface preferences stay on their original computer. The folder merges existing local content from each connected computer. Use a private folder because anyone who can read the sync files can read their content.

**When does it sync?** Produktive checks when the local workspace opens, shortly after changes are committed, and about every 30 seconds while the workspace stays open. Choose **Sync now** in Settings for an immediate check. The status shows when Produktive checked the folder. iCloud Drive controls when files reach other Macs.

**What if a file is missing?** Keep working. The SQLite copy remains available. When the file finishes downloading, the next check can import the page with its attachment. If a folder moved or belongs to a different library, select the intended folder again.

**What if two people edit offline?** Changes to separate pages and rows merge independently. Two different edits to the same page can produce a page with **(conflict copy)** in its title. Review both before removing either one. If a page was deleted on one device and edited independently on another, the edit survives.

**How do I stop?** Turn off the switch on each device that should stop exchanging changes. Turning it off leaves the database and existing sync files in place. Keep a separate backup because deletions can reach every connected computer.

## Where the files live

Choose **Settings → Workspace → Show in Finder** on macOS, or **Show folder** on Windows and Linux, to locate `workspace.sqlite3`.

| System | Default database location |
| --- | --- |
| macOS | `~/Library/Application Support/dev.runtion/Local/workspace.sqlite3` |
| Windows | `%APPDATA%\dev.runtion\Local\workspace.sqlite3` |
| Linux | `$XDG_DATA_HOME/dev.runtion/Local/workspace.sqlite3` or `~/.local/share/dev.runtion/Local/workspace.sqlite3` |

The `dev.runtion` identifier keeps existing preferences, vault entries and pending Notion writes accessible after the rename to Produktive.

The app uses SQLx and SQLite transactions. Pages and attachments live in the database, which stays on the device. Quit Produktive before copying the entire **Local** folder for a backup. Keep SQLite’s companion files together with the database. The live database uses [SQLite write-ahead logging](https://www.sqlite.org/wal.html).

The sync folder contains a library marker, one versioned document per device, and separate media files. Produktive checks file integrity and uses [Apple file coordination](https://developer.apple.com/documentation/foundation/nsfilecoordinator) on macOS. A device document can contain up to 128 MiB of page data, excluding attachment bytes. Produktive does not add its own encryption. Keep the local database, sync folder and any backup private.
