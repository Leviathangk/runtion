# Troubleshooting

## Local workspace

**Can’t open the local workspace.** Close any other copy of Produktive using the same database. If the problem persists, keep the database and its companion files together and check write access to the [local folder](local-workspace.md#where-the-files-live).

**The sync folder is unavailable.** Local edits still work. Check **Settings → Workspace** for details. Once the folder and attachments have downloaded, choose **Sync now** or let the next check run. If you replaced or moved the folder, turn sync off and select the intended private folder again.

**The folder picker won’t open.** Use a build with native file dialogs enabled. If the error mentions Rune’s `native-file-dialog` feature, quit the older build and launch the updated app.

## Notion connections

**Connection expired.** Produktive keeps downloaded pages available for reading. Choose **Reconnect** and paste a valid secret for the same workspace. Without downloaded pages, Produktive returns to the sign-in screen. If authentication interrupted a save, choose **Retry** after reconnecting. Pending edits cannot be sent to a different workspace.

**Connected for this session.** The OS vault could not save the token. Produktive stays connected until you quit. On Linux, check that a Secret Service such as GNOME Keyring or KWallet is running.

**The sidebar is empty, or a page is missing.** The integration only sees pages shared with it. Open the page in Notion → **⋯** → **Connections** → add the integration. Then press Ctrl R (⌘R).

**"This page isn't shared with the integration."** Same as above, for a page you followed a link to.

## Saving changes

You can close, quit or restart Produktive with edits pending. Reopen the same workspace to resume. Temporary connection problems retry in order, even after another offline launch. Routine saves are silent. A failed change stays available for review until you retry or confirm that you want to discard it.

**Couldn’t save to Notion.** Check that the page is shared with the integration and that it has **Update content** and **Insert content**. The first rejected change pauses later edits. After correcting the problem choose **Retry**. If a move saved its new block but could not remove the original, Retry only attempts the removal.

**Save outcome unknown.** Check the page in Notion first. If you quit during a request or lose the reply, the new item may already exist. Produktive pauses to avoid creating a duplicate. Choose **Retry** only if the change is missing.

**Discard…** opens a confirmation. Copy any work you want to keep first. **Discard all** removes all unsent changes for this workspace and reloads it. Changes already accepted by Notion stay there.

**Local save failed.** Choose **Keep working**, check free space and write access to the [local state folder](connect-notion.md#what-stays-on-your-computer), then retry. Leaving without a local copy can lose edits.

**Can’t open local changes.** Close any other Produktive window using that workspace, then reopen it. If the error persists, keep the outbox folder intact. Produktive protects the existing copy and prevents new edits when the queue is unavailable.

**The comments pane asks for capabilities.** Turn on **Read comments** and **Insert comments** for the integration.

**Offline. Showing the saved copy.** Downloaded pages and pending edits are available locally. Press Ctrl R (⌘R on macOS) to refresh a page when you're back online.

**A row, nested section or image failed to load.** Choose **Retry** in the affected panel, or reload the page with Ctrl/⌘ R. If a saved view fails, check its filter and permissions in Notion.

## Display

**Emoji page icons show as boxes on Linux.** Install a colour emoji font, such as `fonts-noto-color-emoji`.

**The window isn't translucent.** It blurs only where the system does: macOS, Windows 11, and Wayland compositors with blur. On X11, or with *Reduce transparency* on, it's solid. You can also turn it off from the account menu at the bottom of the sidebar.
