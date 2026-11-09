//! WiFi connection using a list of credentials.

use cyw43::{Control, JoinOptions};
use embassy_net::Stack;
use embassy_time::{Duration, with_timeout};
use log::{info, warn};

pub struct Credentials {
    pub ssid: &'static str,
    pub password: &'static str,
}

/// Credentials in priority order, defined at build time.
pub const CREDENTIALS: &[Credentials] = &[
    Credentials {
        ssid: env!("SSID"),
        password: env!("PASSWORD"),
    },
    Credentials {
        ssid: env!("SSID_FOLDBACK"),
        password: env!("PASSWORD_FOLDBACK"),
    },
];

const JOIN_TIMEOUT: Duration = Duration::from_secs(10);
const DHCP_TIMEOUT: Duration = Duration::from_secs(15);

/// One pass over the credentials list. Returns `true` as soon as a network
/// is joined and an address is obtained: only then the board is reachable.
pub async fn connect_any(control: &mut Control<'static>, stack: Stack<'static>) -> bool {
    for c in CREDENTIALS {
        info!("wifi: try connect to '{}'", c.ssid);
        match with_timeout(
            JOIN_TIMEOUT,
            control.join(c.ssid, JoinOptions::new(c.password.as_bytes())),
        )
        .await
        {
            Ok(Ok(())) => {}
            Ok(Err(_)) => {
                warn!("wifi: connection fail");
                continue;
            }
            Err(_) => {
                warn!("wifi: timeout");
                continue;
            }
        }
        if with_timeout(DHCP_TIMEOUT, stack.wait_config_up()).await.is_ok() {
            if let Some(config) = stack.config_v4() {
                info!("wifi: connected, IP {}", config.address);
            }
            return true;
        }
        warn!("wifi: no address from DHCP");
        control.leave().await;
    }
    warn!("wifi: no valid credential found");
    false
}
