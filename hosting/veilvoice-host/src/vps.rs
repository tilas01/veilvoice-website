// SPDX-License-Identifier: GPL-3.0-or-later
//! The systemd service for VPS mode.
//!
//! `veilvoice-host vps-unit` prints a unit file for you to read and install
//! yourself. It runs the program as its own user with almost nothing else:
//! a read-only system, no home folder, no new privileges, and only the one
//! capability it needs to listen on port 443.
//!
//! The origin certificate's private key stays readable by root only. systemd
//! hands the service a private copy through `LoadCredential`, which only
//! this service can read, and which disappears when it stops.

use std::path::Path;

/// A path as unit-file text. Only absolute paths made of letters, digits and
/// `/._-+@` are accepted, so nothing in a path can be read by systemd as a
/// specifier (`%`), a second argument (a space) or quoting.
fn plain(path: &Path) -> Result<&str, String> {
    path.to_str()
        .filter(|p| {
            p.starts_with('/')
                && p.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"/._-+@".contains(&b))
        })
        .ok_or_else(|| {
            format!(
                "{} must be an absolute path of letters, digits and /._-+@ only",
                path.display()
            )
        })
}

/// The unit file text.
pub fn unit(program: &Path, repo: &Path, cert: &Path, key: &Path) -> Result<String, String> {
    let (program, repo, cert, key) = (plain(program)?, plain(repo)?, plain(cert)?, plain(key)?);
    Ok(format!(
        "\
# veilvoice-host in VPS mode. Install as /etc/systemd/system/veilvoice-host.service,
# then: systemctl daemon-reload && systemctl enable --now veilvoice-host
#
# The service user owns the clone so git can pull it:
#   useradd --system --home-dir /nonexistent --shell /usr/sbin/nologin veilvoice-host
#   chown -R veilvoice-host: {repo}

[Unit]
Description=veilvoice.dev website (veilvoice-host)
Wants=network-online.target
After=network-online.target

[Service]
User=veilvoice-host
Group=veilvoice-host
LoadCredential=origin.pem:{cert}
LoadCredential=origin.key:{key}
ExecStart={program} start --mode vps --allow-network --no-browser --repo {repo} --cert %d/origin.pem --key %d/origin.key
StateDirectory=veilvoice-host
Environment=HOME=%S/veilvoice-host
Restart=on-failure
RestartSec=30

AmbientCapabilities=CAP_NET_BIND_SERVICE
CapabilityBoundingSet=CAP_NET_BIND_SERVICE
NoNewPrivileges=yes
ProtectSystem=strict
ReadWritePaths={repo}
ProtectHome=yes
PrivateTmp=yes
PrivateDevices=yes
ProtectKernelTunables=yes
ProtectKernelModules=yes
ProtectKernelLogs=yes
ProtectControlGroups=yes
ProtectClock=yes
ProtectHostname=yes
ProtectProc=invisible
RestrictAddressFamilies=AF_INET AF_INET6 AF_UNIX
RestrictNamespaces=yes
RestrictRealtime=yes
RestrictSUIDSGID=yes
LockPersonality=yes
MemoryDenyWriteExecute=yes
SystemCallArchitectures=native
SystemCallFilter=@system-service
SystemCallFilter=~@privileged @resources
PrivateIPC=yes
RemoveIPC=yes
ProcSubset=pid
LimitNOFILE=4096
TasksMax=256
MemoryMax=512M
# To accept connections from Cloudflare only, list its ranges from
# https://www.cloudflare.com/ips/ here, for example:
#   IPAddressDeny=any
#   IPAddressAllow=173.245.48.0/20 103.21.244.0/22 ...
# Keep them up to date, and allow GitHub too so the pull still works.
UMask=0077

[Install]
WantedBy=multi-user.target
",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> String {
        unit(
            Path::new("/usr/local/bin/veilvoice-host"),
            Path::new("/srv/veilvoice-website"),
            Path::new("/etc/ssl/cloudflare/origin.pem"),
            Path::new("/etc/ssl/cloudflare/origin.key"),
        )
        .unwrap()
    }

    #[test]
    fn paths_systemd_would_read_differently_are_refused() {
        for bad in [
            "relative/bin",
            "/srv/my site",
            "/srv/100%d",
            "/srv/a\"b",
            "/srv/a\\b",
            "/srv/a\nb",
        ] {
            let path = Path::new(bad);
            assert!(
                unit(path, Path::new("/srv/x"), Path::new("/a"), Path::new("/b")).is_err(),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn the_extra_limits_are_set() {
        let unit = sample();
        for line in [
            "SystemCallFilter=~@privileged @resources",
            "PrivateIPC=yes",
            "LimitNOFILE=4096",
            "MemoryMax=512M",
        ] {
            assert!(unit.contains(line), "{line}");
        }
    }

    #[test]
    fn the_key_reaches_the_service_only_as_a_credential() {
        let unit = sample();
        assert!(unit.contains("LoadCredential=origin.key:/etc/ssl/cloudflare/origin.key"));
        assert!(unit.contains("--key %d/origin.key"));
    }

    #[test]
    fn the_service_is_locked_down() {
        let unit = sample();
        for line in [
            "NoNewPrivileges=yes",
            "ProtectSystem=strict",
            "CapabilityBoundingSet=CAP_NET_BIND_SERVICE",
            "User=veilvoice-host",
        ] {
            assert!(unit.contains(line), "{line}");
        }
        assert!(!unit.contains("User=root"));
    }

    #[test]
    fn vps_mode_never_opens_a_browser() {
        assert!(sample().contains("--mode vps --allow-network --no-browser"));
    }
}
