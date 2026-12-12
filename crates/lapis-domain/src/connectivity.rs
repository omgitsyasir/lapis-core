use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConnectivityMode {
    /// No server configured and no peers: a normal state.
    #[default]
    Local,
    /// No server configured, but paired peers are online.
    Peers,
    ServerConnected,
    ServerSignedOut,
    /// A configured server can't be reached.
    ServerOffline,
}

/// What can be reached right now.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectivityState {
    pub mode: ConnectivityMode,
    /// The active server's key (scheme, host and port, lowercase).
    pub server_key: Option<String>,
    pub peer_count: u32,
}

impl ConnectivityState {
    /// "Offline" is only ever said about a server the player configured.
    pub fn from_probe(
        server_key: Option<&str>,
        reachable: bool,
        signed_in: bool,
        peer_count: u32,
    ) -> Self {
        let server_key = server_key.filter(|k| !k.trim().is_empty());
        let mode = match server_key {
            None if peer_count > 0 => ConnectivityMode::Peers,
            None => ConnectivityMode::Local,
            Some(_) if !reachable => ConnectivityMode::ServerOffline,
            Some(_) if signed_in => ConnectivityMode::ServerConnected,
            Some(_) => ConnectivityMode::ServerSignedOut,
        };

        Self {
            mode,
            server_key: server_key.map(str::to_owned),
            peer_count,
        }
    }

    pub fn server_online(&self) -> bool {
        self.mode == ConnectivityMode::ServerConnected
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn derives_the_mode() {
        use ConnectivityMode::*;
        let mode = |key, reachable, signed_in, peers| {
            ConnectivityState::from_probe(key, reachable, signed_in, peers).mode
        };

        assert_eq!(mode(None, false, false, 0), Local);
        assert_eq!(mode(Some("  "), true, true, 2), Peers);
        assert_eq!(mode(Some("s"), false, true, 2), ServerOffline);
        assert_eq!(mode(Some("s"), true, false, 0), ServerSignedOut);
        assert_eq!(mode(Some("s"), true, true, 0), ServerConnected);
    }
}
