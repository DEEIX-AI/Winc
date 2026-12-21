# Winc AI and window tabs

This guide describes the Winc AI panel, encrypted local storage, and the
macOS window tab bar. It also records the integration boundaries and checks
needed when extending them.

## Using Winc AI

Open Winc AI with the sparkle button in the status bar or the **Winc AI: Open**
command. The panel participates in the same docking system as the other
auxiliary panels. Use its panel controls or drag its tab to move it between
the available docks. The right-panel shortcut opens or closes the right dock.
The panel can also be maximized using the usual panel controls.

Use **AI Settings** to choose the API protocol, service URL, and model. Enter
an API key when the service requires one. The same settings supply the
existing AI features and the Winc AI conversation panel. The initial version
uses one configured endpoint and model at a time. Codex and Claude command-line
harness integration is future work.

The empty panel gives the composer the available space. After the first
message, the conversation takes that space and the composer sits below it.
The conversation selector lists saved threads with their title, model,
message count, and update time. Use the plus button to start a new thread.
A draft is saved when the first message is sent. Requests can fail after the
user message has been saved, so the message remains available in history.

New windows inherit the previous editor window's Winc AI visibility, dock
position, and selected conversation when a previous window is available.
The saved application state can restore the panel on startup. Each window
retains its own in-memory view and concurrent writes are revision checked.

## Storage and credentials

The application places the database at `storage/vault.sqlite3` beside its
state file. Opening it initializes the schema and an authenticated key
verifier if needed. The application obtains the random 256-bit encryption key
from the operating system credential store. If an initialized database has
lost its key, opening it fails. Winc does not silently replace the key.

On macOS credentials use Keychain, on Windows Credential Manager, and on
other Unix platforms Secret Service. The operating system controls access
prompts and availability. On Unix the database is restricted to the owning
user and the containing directory must be owned by that user and not writable
by others. Windows access follows the directory's operating system permissions.

Values use AES-256-GCM with a fresh random nonce for each write. The namespace,
record ID, and revision are authenticated as associated data. Record values
include conversation content and metadata. Namespaces, IDs, and revisions are
visible in the database. Encryption does not protect data while the app is
running under a compromised user account. Back up the database and its system
credential together if recovery is required.

API keys and custom headers entered through AI Settings use the system
credential store. Credentials are scoped to the configured service address.
Changing that address requires entering the credentials again. Older
`ai.apiKey` and `ai.headers` values in configuration files remain supported
and are plaintext there. Re-enter them in AI Settings to migrate them.
Existing configuration backups may still contain the old values.

## Shared storage API

`winc-store` is independent of the panel. The caller supplies a key provider
to `Store::open`. It receives whether the database already has a verifier.
Return the existing key for an initialized database and fail if that key is
unavailable. Do not create a replacement key for existing data.

```rust
use std::path::Path;
use winc_store::{Error, Store};

fn save_example(
    path: &Path,
    key_provider: impl FnOnce(bool) -> Result<[u8; 32], Error>,
) -> Result<(), Error> {
    let store = Store::open(path, key_provider)?;
    let id = winc_store::random_id()?;
    let revision = store.put("example", &id, None, b"first value")?;
    store.put("example", &id, Some(revision), b"updated value")?;
    Ok(())
}
```

Use `get` or `list` to read records and `delete` with the current revision to
remove one. Writes with a stale revision fail. The decrypted record buffer is
zeroized when dropped. Callers remain responsible for other copies they make
of sensitive data. Keep sensitive metadata inside the encrypted value.

## Code ownership

- `winc-ai` owns conversation types, protocol request and response handling,
  encrypted thread serialization, and the reusable composer layout and paint
  code under `src/ui`.
- `winc-store` owns the SQLite schema, parameterized operations, authenticated
  encryption, and revision checks. The app supplies the system key provider
  through `secure_store`.
- `winc-app/src/app/winc_ai` owns panel state, focus, history selection,
  background requests, and window inheritance. The matching
  `winc-app/src/view/winc_ai` module integrates the panel with the app view.
- `winc-ui` owns reusable text field behavior. The AI composer uses it for
  text editing and selection.
- `winc-app/src/web/ai.rs` resolves credentials and runs cancellable HTTP
  requests. Existing AI features share the protocol code.
- `winc-app/src/winc/window_tabs.rs` manages macOS window groups and close
  sequences. The tab geometry and drawing live in the app and view modules.

## macOS window tabs

Enable **Window Tabs** in the appearance settings and restart Winc to apply
the setting. The bar is hidden when a group has one window. Creating another
window shows the Winc tab bar and its add button. File → New Window and the
Window menu use the same window management path.

Right-click a tab for Close Tab, Close Other Tabs, and Move Tab to New Window.
The Window menu also exposes tab navigation and Merge All Windows. Moving a
tab preserves its editor state. Closing tabs uses the normal save prompts.
A detached window can be merged back into the active group. The tab bar is
managed by Winc on macOS and uses the app's theme. System fullscreen remains
available independently.

## Validation

Run the relevant checks from the workspace root.

```sh
cargo fmt --all --check
cargo check -p winc-app
cargo test -p winc-app --lib
cargo test -p winc-ai -p winc-store -p winc-config -p winc-ui
cargo clippy --workspace --all-targets -- -D warnings
```

The app tests use an in-memory credential store. Test the real system
credential prompts, opening and resuming a conversation, moving tabs, merging
windows, and unsaved-file close prompts on macOS before release. Verify the
platform credential backends separately on Windows and Linux. Use a configured
service to verify live model responses.
