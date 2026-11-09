//! Minimal tftp server: WRQ only, octet mode, 512 byte blocks.
//! It answers from port 69 itself (no dedicated TID) and ignores options.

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

/// Events sent to the boot flow.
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

/// `true` if the WRQ payload (`filename\0mode\0...`) asks for octet mode.
fn is_octet(req: &[u8]) -> bool {
    let mut fields = req.split(|b| *b == 0);
    let _filename = fields.next();
    fields.next().is_some_and(|m| m.eq_ignore_ascii_case(b"octet"))
}

/// A transfer in progress.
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
        // During a transfer, silence longer than the timeout cancels it.
        let rx = if session.is_some() {
            match select(sock.recv_from(&mut pkt), Timer::after(TRANSFER_TIMEOUT)).await {
                Either::First(r) => r,
                Either::Second(_) => {
                    warn!("tftp: timeout, transfer cancelled");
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
                // A transfer can be restarted only by the client that owns it.
                if session.as_ref().is_some_and(|s| s.peer != peer) {
                    let l = error(&mut out, 0, "busy");
                    let _ = sock.send_to(&out[..l], peer).await;
                    continue;
                }
                if !is_octet(&pkt[2..n]) {
                    let l = error(&mut out, 0, "octet mode only");
                    let _ = sock.send_to(&out[..l], peer).await;
                    continue;
                }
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
                    // retransmission: ack again without rewriting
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
