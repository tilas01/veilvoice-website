# veilvoice-host audit

Before the first commit I had veilvoice-host audited in full by a separate reviewer who had not seen it being written. This file lists every finding and what I did about it. A test covers each fix unless it says otherwise.

## Round 1, December 2026

| # | Severity | Finding | What I did |
| --- | --- | --- | --- |
| 1 | High | The release was checked, but the live folder was served, so untracked files, edits made after the check and changes hidden from `git status` would reach visitors. | The gate now resolves the commit once, checks that exact commit, and copies its `site/` and header file out of git into a private folder (`git ls-tree` and `git cat-file`, no checkout). Only that copy is served. Symbolic links and submodules are left out of the copy. |
| 2 | Medium | git settings and the environment could defeat the check: a `gpg.program` in the clone's config could fake a good signature, and hooks, the file monitor, replacement objects and variables such as `GIT_DIR` could run code or change what is checked. | GnuPG is never read from git's settings. Every git call runs with `--no-replace-objects`, an empty hooks folder, the file monitor off, the `ext` transport off and no credential helper. git and GnuPG get a short list of environment variables and nothing else. |
| 3 | Medium | The firewall command pasted the program path into a PowerShell string, and PowerShell treats curly quote marks as quotes, so a folder name could end the string. | The PowerShell command is now fixed text. The path and arguments reach it through environment variables. |
| 4 | Medium | On Windows, starting `gpg`, `git`, `netsh`, `powershell` or `explorer` by bare name looks in the program's own folder first, so a file planted beside it would run. | Windows tools come from the Windows folder by full path. git and GnuPG are found on PATH by full path, skipping the program's folder, the current folder and relative entries. |
| 5 | Medium | No header timeout or connection limit, and a stop waited forever for a client that stopped reading. | The server now drives hyper directly: 10 seconds to send headers, at most 512 connections, and 3 seconds for requests in progress after a stop. |
| 6 | Medium | Closing the window during a start could hang, because the worker could wait on a question the closed window would never answer. | The window drops its end of the channel before waiting for the worker, so any later question counts as no. A fetch that slows below 1 KB/s for 30 seconds now gives up. Not covered by an automated test, because it needs a real window. |
| 7 | Medium | `Cargo.lock` was ignored, so builds were not reproducible. | Not the case: `.gitignore` only ignores `/target/`. `Cargo.lock` is committed with the program, and CI builds with `--locked`. |
| 8 | Low | TLS handshakes could be exhausted by about 26 slow clients a second. | Handshakes now get 5 seconds and 512 slots. The unit file explains how to accept connections from Cloudflare only. Authenticated Origin Pulls is planned as an option. |
| 9 | Low | On Windows, short names such as `GIT~1`, device names such as `CON`, and stream names such as `a.html::$DATA` could get past the hidden-file rule. | Any path part with a `~`, a device name, a colon or another character Windows reads differently, or a trailing dot or space, is refused. The served copy never contains symbolic links. |
| 10 | Low | The exit status of `verify-tag` and `verify-commit` was ignored, and a signed tag could be put back under a newer tag name. | Both must exit cleanly as well as print a good signature, and the tag object must name itself as the tag being served. |
| 11 | Low | The firewall rule allowed any address on a private network, and closing the console window skipped the tidy stop. | The rule is limited to your own subnet. Closing the console, logging off and shutting down now go through the same stop as Ctrl+C, and so does systemd's stop signal on Linux. If the program is killed outright, the next start still offers to remove the rule. |
| 12 | Low | The unit file did not escape paths, and lacked some limits. | Paths with anything but letters, digits and `/._-+@` are refused. Added `~@privileged @resources`, `PrivateIPC`, `RemoveIPC`, `ProcSubset=pid`, `LimitNOFILE`, `TasksMax` and `MemoryMax`. |
| 13 | Low | Writing GnuPG's input before reading its output could deadlock. | Input is written from its own thread. |
| 14 | Info | The window has no screen-reader support, because eframe's `accesskit` feature is off. | Still open. Turning it on adds about 60 crates on Linux (the D-Bus stack), which needs my approval as a new dependency. |
| 15 | Info | Test gaps. | Added tests for the copied release, safe names, git guards, the tag name check, failed verifies, silent and stalled clients and the unit paths. |

## What I left as it is, and why

- **System git config is still read.** On Windows, Git for Windows keeps its certificate settings there, and HTTPS fetches fail without them. The file is writable only by an administrator.
- **The VPS service can still write to the clone**, because it pulls. The served copy is separate and read-only to visitors, and the guards above stop the clone's settings from changing the check. Moving the pull into its own short-lived service is a possible next step.
- **No per-address connection limit.** Behind Cloudflare every visitor arrives from Cloudflare's addresses, so a per-address limit would mostly limit Cloudflare.
