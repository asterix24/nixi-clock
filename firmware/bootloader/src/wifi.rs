//! Connessione WiFi con lista di credenziali.

use cyw43::{Control, JoinOptions};
use embassy_time::{Duration, with_timeout};
use log::{info, warn};

pub struct Credentials {
    pub ssid: &'static str,
    pub password: &'static str,
}

/// Lista in ordine di priorità, definita in fase di build.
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

/// Un giro sulla lista di credenziali. `true` alla prima connessione riuscita.
pub async fn connect_any(control: &mut Control<'static>) -> bool {
    for c in CREDENTIALS {
        info!("wifi: try connect to '{}'", c.ssid);
        match with_timeout(
            JOIN_TIMEOUT,
            control.join(c.ssid, JoinOptions::new(c.password.as_bytes())),
        )
        .await
        {
            Ok(Ok(())) => return true,
            Ok(Err(_)) => warn!("wifi: connection fail"),
            Err(_) => warn!("wifi: timeout"),
        }
    }
    warn!("wifi: no valid credential found");
    false
}
