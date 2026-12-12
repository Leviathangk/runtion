# Connect your Notion workspace

Produktive uses a Notion **internal connection**. A workspace owner can create one in the Developer portal. [Notion's authorization guide](https://developers.notion.com/guides/authorization/overview) explains the required permissions.

## 1. Make the integration

1. Open [Notion connections](https://app.notion.com/developers/connections) and create an internal connection.
2. Name it Produktive and pick the workspace.
3. Under **Capabilities**, turn on:
   - **Read content**, **Update content** and **Insert content**: needed to show pages, tick to-dos, edit text, add lines and pages, and move pages to the trash.
   - **Read comments** and **Insert comments**: needed for the comments pane. Without them the pane says so and the rest of the app works.
   - **User information without email**: lets the account row show your first name.
4. Save, then copy the API token from **Configuration**. This is the integration secret Produktive asks for.

## 2. Share pages with it

An integration starts with access to nothing. For each top-level page you want in Produktive:

1. Open the page in Notion.
2. Choose **⋯** in the top right, then **Add connections**. Select the connection you created.

Sharing a page also shares every page and database inside it, so sharing a few top-level pages usually covers the whole workspace.

## 3. Paste the secret into Produktive

Open Produktive, paste the token into **Integration secret** and choose **Connect to Notion**. You can also press Return. Choose **How to get a secret** to open setup help. Produktive checks the token with Notion and asks the operating system to save it in the appropriate vault.

- **macOS**: the login Keychain, as an item named `dev.runtion`
- **Windows**: Credential Manager
- **Linux**: the Secret Service (GNOME Keyring or KWallet)

![Connecting Notion](images/connect-light.png)

## More than one workspace

Click the workspace name at the top of the sidebar to switch workspaces or choose **Add a workspace…**. Each connected workspace has its own tabs and vault entry. You can quit with pending changes. To switch or disconnect, first let that workspace sync or [resolve a failed change](troubleshooting.md#saving-changes).

Choose **Disconnect** to remove a saved token. You can also select **Remove downloaded pages and images** in the confirmation dialog. That choice keeps unfinished lines and comment drafts. After disconnecting, Produktive opens another available workspace or returns to sign-in. If the vault refuses removal, the current workspace stays open.

### Or use an environment variable

`NOTION_TOKEN` still works and wins over a saved secret, which is handy for scripts and development:

```sh
NOTION_TOKEN=ntn_your_secret produktive
```

On Windows (PowerShell): `$env:NOTION_TOKEN = "ntn_your_secret"`, then start `produktive.exe`.

## What stays on your computer

Produktive keeps pending edits, copies of queued attachments and the pages needed for recovery in an outbox. The files are **unencrypted** and the integration secret is excluded. Treat them as private workspace content. Produktive removes the queued data after the changes are acknowledged or you confirm **Discard all**. Keep the outbox intact while changes are pending.

| Platform | Default outbox location |
| --- | --- |
| macOS | `~/Library/Application Support/dev.runtion/outbox` |
| Windows | `%LOCALAPPDATA%\dev.runtion\outbox` |
| Linux | `$XDG_STATE_HOME/dev.runtion/outbox` or `~/.local/state/dev.runtion/outbox` |

Reopen the same workspace to pick up pending changes. When using `NOTION_TOKEN`, use the same token again. If the vault could only connect for this session, sign back into the same workspace.

Produktive keeps downloaded pages, images and local drafts in a separate cache folder per token. The default locations are `~/Library/Caches/dev.runtion` on macOS, `%LOCALAPPDATA%\dev.runtion` on Windows and `~/.cache/dev.runtion` on Linux. Deleting a whole cache folder also deletes its drafts. Changing tokens can leave the previous token’s cache separate from the new session.

Produktive stores a saved secret in the OS vault. If the vault refuses to save it, the connection lasts for the current session. A token supplied through `NOTION_TOKEN` takes precedence on launch and leaves your saved workspace preference intact.
