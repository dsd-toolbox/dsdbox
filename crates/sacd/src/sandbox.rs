//! Whether the app runs in a Flatpak that has no network access, so that a failed connection can say so instead of
//! "Network is unreachable".

use std::sync::OnceLock;

/// What a network function says when the sandbox is the reason it failed.
pub const NO_NETWORK: &str = "this Flatpak has no network access. To allow it: flatpak override --user --share=network io.github.dsd_toolbox.dsdbox, then start the app again";

/// Whether this process is in a Flatpak without network access. Loopback connections still work there.
pub fn network_blocked() -> bool {
    static BLOCKED: OnceLock<bool> = OnceLock::new();
    *BLOCKED.get_or_init(|| cfg!(target_os = "linux") && std::fs::read_to_string("/.flatpak-info").is_ok_and(|info| !shares_network(&info)))
}

/// Whether the `[Context]` group of a `.flatpak-info` file (a key file) shares the network.
fn shares_network(info: &str) -> bool {
    let mut group = "";
    for line in info.lines().map(str::trim) {
        if line.starts_with('[') {
            group = line;
        } else if let (true, Some((key, value))) = (group == "[Context]", line.split_once('=')) {
            if key.trim() == "shared" {
                return value.split(';').any(|v| v.trim() == "network");
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::shares_network;

    #[test]
    fn the_network_permission_is_read_from_the_context_group() {
        let app = "[Application]\nname=io.github.dsd_toolbox.dsdbox\n";
        assert!(shares_network(&format!("{app}\n[Context]\nshared=network;ipc;\nsockets=x11;\n")));
        assert!(!shares_network(&format!("{app}\n[Context]\nshared=ipc;\nsockets=x11;\n")));
        assert!(!shares_network(&format!("{app}\n[Context]\nsockets=network;\n")));
        assert!(!shares_network(&format!(
            "{app}shared=network;\n[Context]\nsockets=x11;\n[Other]\nshared=network;\n"
        )));
        assert!(!shares_network(""));
    }
}
