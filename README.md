# ov-creds

Keeps the credentials you use in a terminal (git tokens, Docker logins, SSH keys) in an
[OpenVireo](https://openvireo.com) vault instead of plaintext files in your home directory.

It is built one step at a time in the **[Build ov-creds](https://developer.openvireo.com/tutorials/ov-creds/)**
tutorial, on the OpenVireo Rust core ([openvireo-core](https://github.com/openvireo/openvireo-core)). Each part
has a git tag, so you can check out the code exactly as that part leaves it.

| Part | Tutorial | Tag | Adds |
| --- | --- | --- | --- |
| 0 | [What we're building](https://developer.openvireo.com/tutorials/ov-creds/) | | |
| 1 | [Signing in from Rust](https://developer.openvireo.com/tutorials/ov-creds/part-1-signing-in/) | `part-1` | `ov-creds login`, `status` and `logout`; the session in the OS keychain |
| 2 | [A git credential helper](https://developer.openvireo.com/tutorials/ov-creds/part-2-git-credential-helper/) | `part-2` | `ov-creds setup git`; git gets its tokens from your vault, and saves new ones there |
| 3 | Finding the right credential (coming soon) | | |
| 4 | Staying unlocked, and locking again (coming soon) | | |
| 5 | A Docker credential helper (coming soon) | | |
| 6 | Sharing tokens with a team (coming soon) | | |
| 7 | An SSH agent backed by the vault (coming soon) | | |
| 8 | Shipping it (coming soon) | | |

This is tutorial code: easy to read first, with few features. **So far it signs in and works
with git.** It asks for your OpenVireo password each time git needs a credential, until Part 4.

## Try it

You need [Rust](https://rustup.rs) 1.98 or later, on macOS or Linux, and an OpenVireo account (the free plan is
enough). On Linux the session goes in the Secret Service, so a keyring such as GNOME Keyring or KWallet has to
be running.

```console
$ git clone https://github.com/openvireo/ov-creds && cd ov-creds
$ cargo install --path . --locked
$ ov-creds login dev@example.com
Secret Key (K1-...):
Password:
Signed in as dev@example.com.
$ ov-creds status
Signed in as dev@example.com
  server   https://accounts.openvireo.com
  session  active
  device   trusted
$ ov-creds setup git
Git now asks ov-creds for credentials.
$ git push
OpenVireo password for dev@example.com:
Everything up-to-date
$ ov-creds logout
Signed out dev@example.com.
```

`ov-creds login --issuer <url>` signs in to another account server. `ov-creds logout --forget` also removes the
Secret Key from this device.

### Git

`ov-creds setup git` adds two lines to your global git configuration: an empty `credential.helper`, which makes git
skip the helpers above it, and `!ov-creds git-credential`. Remove those two lines to undo it. `ov-creds` has to be on
your `PATH`.

A new token is saved in your first personal vault, in the group `Dev Credentials`. `ov-creds setup git --vault Work`
uses another personal vault. Only entries with the custom field `ov-creds.kind` set to `git` are ever given to git.
When a server refuses a token, its entry moves to the Recycle Bin.

With git older than 2.46, a command that uses a saved token asks for your password twice.

## What it keeps, and where

| What | Where |
| --- | --- |
| The session's refresh token and your Secret Key | The OS keychain, under the service `ov-creds` |
| The offline cache (encrypted vaults, the server's public settings) | `~/Library/Application Support/ov-creds` on macOS, `~/.local/share/ov-creds` on Linux. `OV_CREDS_DATA_DIR` overrides it |
| Git tokens | Your vault |
| Your password | Nowhere |

`OV_CREDS_LOG=debug` prints the core's log lines on stderr.

## Tests

`cargo test` runs against the core's in-memory servers and needs no network or account.
`cargo test -- --ignored` also tries the real keychain.

## Licence

MIT or Apache-2.0, at your option. See [LICENSE-MIT](LICENSE-MIT) and [LICENSE-APACHE](LICENSE-APACHE).
