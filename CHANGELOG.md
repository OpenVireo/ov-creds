# Changelog

One section per part of the [tutorial](https://developer.openvireo.com/tutorials/ov-creds/).

## Part 2: a git credential helper (`part-2`)

- `ov-creds setup git [--vault <name>]`, and `ov-creds git-credential get|store|erase`, which git runs.
- Tokens are ordinary entries in a personal vault, in the group `Dev Credentials`.
- `Session::unlock`: three tries at the password.

## Part 1: signing in (`part-1`)

- `ov-creds login`, `status` and `logout [--forget]`, with two-step sign-in.
- The Host: HTTP with reqwest, secrets in the OS keychain, the offline cache in files.
