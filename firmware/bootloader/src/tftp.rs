//! Server tftp minimale: solo WRQ in modalità octet, blocchi da 512 byte.
//! Risponde dalla stessa porta 69 (nessun TID dedicato) e ignora le opzioni.

use embassy_futures::select::{Either, select};
use embassy_net::udp::{PacketMetadata, UdpSocket};
use embassy_net::{IpEndpoint, Stack};
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::Channel;
use embassy_time::{Duration, Timer};
use log::{info, warn};

use crate::updater::Updater;

pub const PORT: u16 = 69;
const BLOCK: usize = 512;
const TRANSFER_TIMEOUT: Duration = Duration::from_secs(5);

const OP_WRQ: u16 = 2;
const OP_DATA: u16 = 3;
const OP_ACK: u16 = 4;
const OP_ERROR: u16 = 5;

/// Eventi verso il flusso di avvio.
#[derive(Clone, Copy)]
pub enum Event {
    Started,
    Finished(bool),
}
pub static EVENTS: Channel<CriticalSectionRawMutex, Event, 4> = Channel::new();

fn ack(buf: &mut [u8], block: u16) -> usize {
    buf[0..2].copy_from_slice(&OP_ACK.to_be_bytes());
    buf[2..4].copy_from_slice(&block.to_be_bytes());
    4
}

fn error(buf: &mut [u8], code: u16, msg: &str) -> usize {
    buf[0..2].copy_from_slice(&OP_ERROR.to_be_bytes());
    buf[2..4].copy_from_slice(&code.to_be_bytes());
    let m = msg.as_bytes();
    buf[4..4 + m.len()].copy_from_slice(m);
    buf[4 + m.len()] = 0;
    5 + m.len()
}

/// Un trasferimento in corso.
struct Session {
    peer: IpEndpoint,
    next_block: u16,
}

#[embassy_executor::task]
pub async fn tftp_task(stack: Stack<'static>, mut updater: Updater) -> ! {
    let mut rx_meta = [PacketMetadata::EMPTY; 4];
    let mut tx_meta = [PacketMetadata::EMPTY; 4];
    let mut rx_buf = [0u8; 2 * (BLOCK + 4)];
    let mut tx_buf = [0u8; 64];
    let mut sock = UdpSocket::new(stack, &mut rx_meta, &mut rx_buf, &mut tx_meta, &mut tx_buf);
    sock.bind(PORT).unwrap();
    info!("tftp server on {}", PORT);

    let mut pkt = [0u8; BLOCK + 4];
    let mut out = [0u8; 64];
    let mut session: Option<Session> = None;

    loop {
        // Con un trasferimento in corso, il silenzio oltre il timeout lo annulla.
        let rx = if session.is_some() {
            match select(sock.recv_from(&mut pkt), Timer::after(TRANSFER_TIMEOUT)).await {
                Either::First(r) => r,
                Either::Second(_) => {
                    warn!("tftp: timeout, tranfer cancel");
                    session = None;
                    EVENTS.send(Event::Finished(false)).await;
                    continue;
                }
            }
        } else {
            sock.recv_from(&mut pkt).await
        };
        let Ok((n, meta)) = rx else { continue };
        let peer = meta.endpoint;
        if n < 4 {
            continue;
        }
        let op = u16::from_be_bytes([pkt[0], pkt[1]]);

        match op {
            OP_WRQ => {
                info!("tftp: WRQ");
                updater.reset();
                session = Some(Session {
                    peer,
                    next_block: 1,
                });
                EVENTS.send(Event::Started).await;
                let l = ack(&mut out, 0);
                let _ = sock.send_to(&out[..l], peer).await;
            }
            OP_DATA => {
                let Some(s) = session.as_mut() else { continue };
                if peer != s.peer {
                    continue;
                }
                let block = u16::from_be_bytes([pkt[2], pkt[3]]);
                if block == s.next_block.wrapping_sub(1) {
                    // ritrasmissione: ri-ack senza riscrivere
                    let l = ack(&mut out, block);
                    let _ = sock.send_to(&out[..l], peer).await;
                    continue;
                }
                if block != s.next_block {
                    let l = error(&mut out, 4, "block");
                    let _ = sock.send_to(&out[..l], peer).await;
                    session = None;
                    EVENTS.send(Event::Finished(false)).await;
                    continue;
                }
                let data = &pkt[4..n];
                let last = data.len() < BLOCK;
                let res = updater
                    .push(data)
                    .and_then(|_| if last { updater.finish() } else { Ok(()) });
                match res {
                    Ok(()) => {
                        let l = ack(&mut out, block);
                        let _ = sock.send_to(&out[..l], peer).await;
                        s.next_block = s.next_block.wrapping_add(1);
                        if last {
                            defmt::info!("tftp: Fw written {}", data.len());
                            session = None;
                            EVENTS.send(Event::Finished(true)).await;
                        }
                    }
                    Err(e) => {
                        defmt::error!("tftp: update failed: {}", e);
                        let l = error(&mut out, 0, "update failed");
                        let _ = sock.send_to(&out[..l], peer).await;
                        session = None;
                        EVENTS.send(Event::Finished(false)).await;
                    }
                }
            }
            _ => {}
        }
    }
}
