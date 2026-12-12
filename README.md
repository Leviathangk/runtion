<img src="packaging/icon.png" width="84" height="84" alt="">

# Produktive

Write notes, plan projects and organise databases in a native desktop app for macOS, Windows and Linux. Start with **Use local workspace** for a private SQLite library, or **Connect to Notion** to work on shared pages. Switch between them from the top of the sidebar.

The local workspace works without an account. On a Mac, you can turn on **Settings → Workspace → iCloud sync** and choose a private iCloud Drive folder. [Local workspace and sync](docs/local-workspace.md)

![A page in Produktive, dark](docs/images/page-dark.png)

| | |
| --- | --- |
| ![Search](docs/images/palette-query-dark.png) | ![A database](docs/images/database-light.png) |
| Search anything with Ctrl/⌘ K | Databases as a filterable, sortable table |
| ![Block menu](docs/images/block-menu-dark.png) | ![Comments](docs/images/comments-light.png) |
| Turn a block into another, or delete it | Comments beside the page |
| ![Board](docs/images/board-dark.png) | ![Properties](docs/images/row-status-light.png) |
| A database as a board, grouped by status | Edit a row's properties in place |

These screenshots use test data. Your local workspace starts empty.

## What it does

- **Local workspace.** Create top-level pages and databases from the sidebar, add child pages, write comments and attach files. A SQLx worker stores your data in SQLite. Sync starts turned off.
- **Notion workspaces.** Each connected workspace has its own token in the operating system's vault. Connecting to Notion leaves your local pages separate.
- **Tabs.** Each tab keeps its own page and back/forward history; the tab bar's + starts a new page in a new tab, Ctrl/⌘-click opens a page in one, and the tabs come back next launch.
- **Your workspace in a sidebar.** Every page and database the integration can see, nested as in Notion, with the page you're on opened down to. Favorites at the top, and a hover ⋯ on each page to move it into another page, rename it or trash it.
- **Pages as Notion draws them.** Headings, paragraphs with bold, italic, code, colours and links, bulleted, numbered and to-do lists, toggles and toggle headings, quotes, callouts, code blocks coloured by language (written in place, with a language picker and Copy), Mermaid diagrams, block equations as math, tables you write in and add rows to, columns, dividers, images and covers, synced blocks, tables of contents, breadcrumbs, links to sub-pages, databases and other pages, files, PDFs, videos and audio as cards (upload by dropping them on the page, `/image` or `/file`), and bookmarks and embeds as links.
- **Write in place, as in Notion.** Click anywhere in the text and type, with bold, italic, code, colours, links and mentions kept (Ctrl/⌘ B, I and U format the selection). Return splits a block, Backspace joins it to the one above, the arrows cross between blocks, Tab and Shift+Tab nest and un-nest, Ctrl/⌘ Return ticks a to-do, `/` opens the block menu, and `@` mentions a person, page or date. Paste Markdown and it becomes blocks; paste an image and it's uploaded. Ctrl/⌘ Z undoes across blocks. New lines take Notion's Markdown shortcuts: `# `, `## `, `### `, `- `, `1. `, `[] `, `> `, `---`.
- **Block handle.** Hover a block for Notion's **+** and **⋮⋮**: add a line with the / menu, drag to move, or open the menu to turn it into another type, duplicate it, copy a link to it, or delete it.
- **Pages.** New page or database row (Ctrl/⌘ N), rename by clicking the title, pick an emoji icon, add or change the cover from Notion's gallery, serif or mono font, small text, full width, lock, move to Notion's trash (with a confirm and Undo), copy link, open in Notion.
- **Databases.** The database's own saved views as tabs, each with its layout, columns, filter and sort from Notion. A table with coloured status and select pills and checkboxes you tick in place, a board grouped by the view's property, a month calendar by its date property, a gallery of cards, or a list. Filters by any property and condition and stacked sorts, as pills under the bar; drag board cards between lanes; add a row. Inline databases draw in their page.
- **Properties.** Rename, retype, add and delete a database's properties from its column menus, and create select options by typing them. Change a row's checkbox, select, status, multi-select, text, number, URL, email, phone and date values right in the table, or open the row in a side peek beside the database (or as a full page) and change them there.
- **Comments.** A side pane to read a page's comments, add one, and edit or delete your own (Ctrl/⌘ Shift M). Comment on a single block from its menu; blocks with comments show a count in the margin.
- **Search.** Ctrl/⌘ K or P finds any page or database by title, and words on the pages opened this session, with a snippet of where. Before you type, it lists your recent pages.
- **Back and forward** (Ctrl/⌘ [ and ]), **reload** (Ctrl/⌘ R), **sidebar** (Ctrl/⌘ Shift B).
- **Settings** (Ctrl/⌘ ,) lets you choose a theme, icon style and window translucency, set page defaults, choose what opens at launch and manage updates. The window remembers its size.
- **Live.** The open page checks every 30 seconds whether it changed in Notion and reloads if so (never while you're typing or saving), and the sidebar resyncs every 5 minutes.
- **Offline.** Read and edit downloaded pages, then close Produktive when you're done. Reopen the same workspace to resume syncing. Unfinished lines and comment drafts stay with their page or discussion.
- **Translucent window** over the desktop where the platform blurs (macOS, Windows 11, Wayland), solid elsewhere. Turn it off from the account menu.
- Light and dark follow the system.

In a Notion workspace, Produktive stores pending changes and uploads locally and sends them to Notion in order. Routine saves are silent. If a change fails, a notification offers recovery actions. If the result is unknown, check Notion before retrying to avoid a duplicate. [Recovering unsaved changes](docs/troubleshooting.md#saving-changes) · [Notion cache and pending changes](docs/connect-notion.md#what-stays-on-your-computer)

## Download

Grab the build for your computer from the [latest release](https://github.com/lassejlv/produktive/releases/latest):

| Platform | File |
| --- | --- |
| macOS, Apple silicon | `Produktive-<version>-aarch64-apple-darwin.dmg` (or `.zip`) |
| macOS, Intel | `Produktive-<version>-x86_64-apple-darwin.dmg` (or `.zip`) |
| Windows, x64 | `Produktive-<version>-x86_64-pc-windows-msvc.zip` |
| Windows, Arm | `Produktive-<version>-aarch64-pc-windows-msvc.zip` |
| Linux, x64 | `produktive-<version>-x86_64-unknown-linux-gnu.tar.gz` |
| Linux, Arm | `produktive-<version>-aarch64-unknown-linux-gnu.tar.gz` |

On macOS, open the DMG (or unzip) and drag Produktive to Applications: the app is signed with Developer ID and notarized by Apple. The Windows builds aren't signed yet, so choose **More info** → **Run anyway** if SmartScreen asks.

**Updates.** Release builds check at startup and every six hours. **Install updates automatically** controls whether a scheduled check can install a release. **Check now** in Settings only checks. Choose **Install** in the notification or Settings to download and verify the release, then **Restart**. The new session resumes pending changes.

## Connect a Notion workspace

1. Make an internal connection in the [Notion Developer portal](https://app.notion.com/developers/connections). Enable Read, Update and Insert content, plus Read and Insert comments for the comments pane.
2. Share the pages you want with the connection in Notion.
3. Paste the API token into **Integration secret** on Produktive's sign-in screen and choose **Connect to Notion**. Produktive checks the token with Notion and stores it in the OS vault when available. [The full guide](docs/connect-notion.md).

`NOTION_TOKEN=ntn_… produktive` works too, and wins over a saved secret.

Use **How to get a secret** for setup help. Once connected, choose **Add a workspace…** in the sidebar's workspace menu to connect another account.

Rust 1.100.0 or newer (pinned in `rust-toolchain.toml`). On Linux you need the usual window libraries: `libxkbcommon-dev libxkbcommon-x11-0 libwayland-dev libx11-dev libvulkan-dev libfontconfig-dev libdbus-1-dev`.

## Guides

- [Local workspace, SQLite storage and iCloud sync](docs/local-workspace.md)
- [Connect your Notion workspace](docs/connect-notion.md)
- [Writing and editing](docs/writing.md)
- [Databases](docs/databases.md)
- [Keyboard shortcuts](docs/shortcuts.md)
- [Building from source](docs/building.md)
- [Troubleshooting](docs/troubleshooting.md)

## Releasing

Publish a release on GitHub with a tag like `v0.2.0`. The [Release workflow](.github/workflows/release.yml) builds macOS (arm64, x64), Windows (x64, arm64) and Linux (x64, arm64) with the tag's version, and attaches the downloads above plus the bare binaries and `.sha256` files the updater reads. Apps already out there pick it up within six hours. To rebuild an existing release, run the workflow by hand from the Actions tab with its tag.

## Develop

```sh
cargo test --locked                           # UI, save recovery and local HTTP fixtures
cargo build --locked
python3 scripts/check-scenes.py --all        # checks login, layout, search and tooltips
cargo run -- --list-scenes
cargo run -- --snap out/page.png --scene page --theme dark --scale 2
cargo run -- --script scripts/search-open.json --snap out/after.png --at mark:end
```

Rune is pre-release: every Rune crate and the `[patch.crates-io]` table pin `dev` at `7415d79` (2026-12-11), the commit Notra UI is built against. The controls (buttons, menus, dialogs, inputs, switches, segmented controls, tooltips, the emoji picker) are [Notra UI](https://ui.usenotra.com)'s, through [notra-ui-rune](https://github.com/lassejlv/notra-ui-rune), in Produktive's own colours (`notra_theme` in `src/view.rs`); `src/ui.rs` draws Notra's popup card and rows for the pickers Notra has no component for. The sidebar, the window's layout and the page itself are Produktive's.

### Interface icons

Choose **Settings → Appearance → Icon style** to switch between **Outline**, **Two-tone** (default) and **Solid**. The preview updates immediately and the choice stays on this computer. All three [Lunicons](https://lunicons.app) sets are bundled. Page emoji and custom images keep their original appearance.

When adding a control, fetch the same icon in each style and regenerate the index. Replace `calendar` with the icon name.

```sh
lunicons add calendar --style two-tone --format svg --dir assets/icons --size 16 --color currentColor
lunicons add calendar --style outline --format svg --dir assets/icons/outline --size 16 --color currentColor
lunicons add calendar --style solid --format svg --dir assets/icons/solid --size 16 --color currentColor
python3 scripts/icons.py
python3 scripts/icons.py --check
```

### Source guide


| File | What's in it |
| --- | --- |
| `src/main.rs` | State, actions, sync, shortcuts and scenes |
| `src/local/` | Local workspaces, SQLx transactions, attachments, version conflicts and optional folder sync |
| `src/notion.rs` | The Notion API: reading blocks and databases, every write |
| `src/worker.rs`, `src/worker/` | Background reads, stale responses, persistent write queue and retries |
| `src/session.rs`, `src/saves.rs` | Drafts, ID changes, cache acknowledgments and save recovery |
| `src/icons.rs` | Generated index of the three bundled icon styles |
| `src/notifications.rs` | Notra toasts for errors, updates and actions such as Undo |
| `src/tests.rs`, `src/tests/` | Behavior tests and local HTTP fixtures |
| `src/cache.rs` | The offline copy on disk, and images |
| `src/ui.rs` | Notra's popup card and rows for pickers with a search or a form |
| `src/updater.rs` | Finding, checking and installing a newer release |
| `src/secret.rs` | The token in the OS vault |
| `src/login.rs`, `src/settings.rs` | Sign-in, adding workspaces and searchable settings |
| `packaging/` | macOS signing, notarization and DMG scripts, app icon, Info.plist |
| `src/view.rs` | Shell, sidebar, toolbar, menus, search, comments, dialogs |
| `src/blocks.rs` | A page and its blocks |
| `src/editing.rs` | Writing across blocks: Return, Backspace, arrows, Tab |
| `src/editor.rs` | Notion rich text in the editor and back |
| `src/database.rs` | Database views, tables, boards, galleries, lists and calendars |
| `src/demo.rs` | Test and rendering fixtures, excluded from standard release builds |
