# veilvoice-host

A small program that serves veilvoice.dev from your own computer, or from a VPS behind Cloudflare. It only ever serves a release I have signed.

## What it checks before it starts

1. The clone is on `main` with nothing uncommitted.
2. It asks to run `git fetch`, then moves `main` forward to match GitHub. It never merges, so a clone that has drifted is refused rather than changed.
3. It finds the newest `vX.Y.Z` tag and checks that the tag and the commit it serves are both signed by the VeilVoice key, matched by its full fingerprint, `8101 FB3B B28D 02FB 239E 0CDF 9CC1 C7E7 A9B5 833A`.
4. The release must match this build's version. If a newer release is out, it asks you to rebuild.

Then it copies that exact commit's `site/` out of git into a private temporary folder and serves only the copy. Files you add or edit in the clone afterwards never reach a visitor, so use `serve.py` to preview changes. The copy is removed when the site stops.

The key is built into the program and checked in a throwaway GnuPG folder, so your own keyring is never read or changed. git runs with hooks and the clone's other code-running settings switched off. You need git and GnuPG installed. On Windows, the GnuPG that comes with Git for Windows works, and so does Gpg4win.

## Building it

From the root of the clone:

```bash
cargo build --release --locked
```

That makes two programs in `target/release`:

| Program | What it is for |
| --- | --- |
| `veilvoice-host` | The terminal program. With no arguments it opens a menu in a terminal and the window anywhere else. |
| `veilvoice-host-window` | The same program for double-clicking on Windows. It opens the window without a console. |

## On your own computer

```bash
veilvoice-host start
```

It serves at <http://127.0.0.1:8720>, opens it in your browser, and stops when you press Ctrl+C or close the console. Nothing outside your computer can reach it.

| Option | What it does |
| --- | --- |
| `--port N` | Listen on another port. |
| `--lan` | Share the site with other devices on your network. On Windows this asks to add a firewall rule first (see below). |
| `--idle-hours N` | Turn off after N hours without a visit, from 1 to 168. The default is 4. |
| `--no-idle-stop` | Keep serving however long nobody visits. |
| `--no-browser` | Don't open the browser. |
| `--allow-network` | Approve the `git fetch` in advance. It is still printed. |
| `--repo PATH` | The clone to serve, if it can't be found from where the program runs. |

Other commands:

- `veilvoice-host check` runs the release checks without serving anything.
- `veilvoice-host palettes` lists the colour schemes.
- `veilvoice-host firewall close` removes a firewall rule that was left behind.
- `veilvoice-host window` opens the window.

The menu and the window remember your port, sharing, idle time, browser and colour choices in `%APPDATA%\veilvoice-host\settings` on Windows, or `~/.config/veilvoice-host/settings` elsewhere. That file holds nothing secret.

### Asking before anything goes online

Every network action asks first. It says what it will do, why, and what you get from it, and only a clear yes goes ahead. Today the only one is the `git fetch`, which GitHub sees like any other fetch.

### Sharing with your network on Windows

Windows Firewall blocks other devices by default. With `--lan`, the program asks before adding a rule named "VeilVoice site (temporary)". The rule lets in only this program, on this port, from devices on your own subnet, on private networks. Windows then asks for administrator approval. The rule is removed when the site stops, whether you stop it, close the window or it turns itself off. If the program is killed before it can tidy up, the next start offers to remove the old rule, or you can run `veilvoice-host firewall close`.

### Colours

The window and the terminal use the same 20 colour schemes as VeilVoice, with Dusk as the default. To add your own, put a `.palette` file in the `palettes` folder beside the settings file. Text that would be hard to read is refused, using the WCAG contrast ratios.

## On a VPS

VPS mode serves HTTPS on port 443 using a [Cloudflare origin certificate](https://developers.cloudflare.com/ssl/origin-configuration/origin-ca/). It speaks TLS 1.2 and 1.3 and prefers the post-quantum X25519MLKEM768 key exchange, which Cloudflare offers to origin servers. It keeps no access log and does not stop when idle.

```bash
veilvoice-host start --mode vps --cert /etc/ssl/cloudflare/origin.pem \
    --key /etc/ssl/cloudflare/origin.key --allow-network --no-browser
```

To run it as a service:

1. Install git and GnuPG, clone this repository to `/srv/veilvoice-website`, and copy the program to `/usr/local/bin/veilvoice-host`.
2. Create a user for it and give it the clone: `useradd --system --home-dir /nonexistent --shell /usr/sbin/nologin veilvoice-host`, then `chown -R veilvoice-host: /srv/veilvoice-website`.
3. Save the service: `veilvoice-host vps-unit > /etc/systemd/system/veilvoice-host.service`. Pass `--program`, `--repo`, `--cert` or `--key` if your paths differ.
4. Start it: `systemctl enable --now veilvoice-host`.

The service runs as its own user with no extra privileges beyond binding port 443. It sees the system read-only apart from the clone it updates, and it can't see home folders at all. systemd hands it the private key at start-up, so the key file itself can stay readable by root only. The unit file also shows how to accept connections from Cloudflare's addresses only.

[AUDIT.md](AUDIT.md) lists what the independent audit found and what I changed.

## Security headers

It sends the headers in [`hosting/nginx/veilvoice-headers.conf`](../nginx/veilvoice-headers.conf), the same file nginx and `serve.py` read, so all three always agree. Over plain HTTP it leaves out HSTS and the CSP's `upgrade-insecure-requests`, which only make sense over HTTPS. It answers GET and HEAD only, never lists a folder, never serves hidden files such as `.git`, and sends the site's own 404 page for anything missing.
