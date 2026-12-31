# Security

## Reporting a problem

Please report it in private through [GitHub's form](https://github.com/Dolhen-jms/obsidra/security/advisories/new), not as a public issue. Say which version you use, what somebody could do with the problem, and how to see it.

Fixes are made for the newest release only.

## What Obsidra does to stay safe

- **Administrator:** the app never runs as root. A small helper works on files after polkit has asked for a password, which polkit does not remember. The helper listens only to the window that started it, over a connection that has no name and that other programs can not open (a program that may debug yours can take it over, as it can everything else in it), and ends when the administrator view closes or after five minutes without work. It has a closed list of jobs and never runs commands, but whoever can write any file as root is root, so that password is worth as much as any other for `sudo`. What it protects against is written at the top of [its source](crates/obsidra-admin/src/main.rs).
- **Foreign files:** outside programs that make thumbnails or read documents run in a sandbox when `bubblewrap` is installed.
- **Letters and web pages:** nothing in them is loaded from the internet.
- **Films and playlists:** mpv’s library follows no addresses in them. GStreamer, which plays where mpv is missing and in the AppImage, may.
- **Git:** programs that a repository names in its own settings (hooks, filters, viewers) are not run when you look at its folder.
- **Archives:** nothing is written outside the folder you extract to, and links that lead out of it are left out.
- **Network:** Obsidra listens only while you share or receive something. The address of "Share by link" contains a random key, but the connection is plain HTTP: use it in networks you trust.
