use core::str::FromStr;
use heapless::String;

use crate::led_colors::Color;

fn hex_to_u16(input: &str) -> Option<u16> {
    let clean = input.trim();
    let solo_hex = clean
        .strip_prefix("0x")
        .or_else(|| clean.strip_prefix("0X"))
        .unwrap_or(clean);
    u16::from_str_radix(solo_hex, 16).ok()
}

#[derive(Debug)]
pub enum Command {
    Ping { payload: String<16> },
    Led { index: usize, color: Color },
    Out { mask: u16 },
    Version,
    /// Reboot the board: the only way into the bootloader.
    Reset,
}

impl TryFrom<String<128>> for Command {
    type Error = &'static str;

    fn try_from(value: String<128>) -> Result<Self, Self::Error> {
        let mut tokens = value.split_whitespace();

        let cmd_str = tokens.next().ok_or("Empty command")?;

        match cmd_str {
            "ping" => {
                let arg = tokens.next().unwrap_or("");
                Ok(Command::Ping {
                    payload: String::try_from(arg).map_err(|_| "Arg too long")?,
                })
            }
            "led" => {
                let idx_arg = tokens.next().ok_or("Missing index")?;
                let idx = usize::from_str(idx_arg).map_err(|_| "Invalid index")?;

                let color_arg = tokens.next().ok_or("Missing color")?;
                let color_str: String<16> =
                    String::try_from(color_arg).map_err(|_| "Color too long")?;

                let color = match color_str.as_str() {
                    "red" => Ok(Color::RED),
                    "green" => Ok(Color::GREEN),
                    "blue" => Ok(Color::BLUE),
                    "yellow" => Ok(Color::YELLOW),
                    "cyan" => Ok(Color::CYAN),
                    "magenta" => Ok(Color::MAGENTA),
                    "white" => Ok(Color::WHITE),
                    _ => Err("Invalid Color"),
                };

                Ok(Command::Led {
                    index: idx,
                    color: color?,
                })
            }

            "out" => {
                let arg = tokens.next().ok_or("Missing out bit mask")?;
                if let Some(mask) = hex_to_u16(arg) {
                    Ok(Command::Out { mask })
                } else {
                    Err("Invalid input")
                }
            }
            "version" => Ok(Command::Version),
            "reset" => Ok(Command::Reset),
            _ => Err("Unknown command"),
        }
    }
}

pub fn reply(payload: &str, success: bool) -> String<64> {
    let mut ret = String::new();
    // A payload that does not fit is dropped: the status is always sent.
    let _ = ret.push_str(payload);
    if ret.push_str(if success { "\nOK\n" } else { "\nErr\n" }).is_err() {
        ret.clear();
        let _ = ret.push_str(if success { "\nOK\n" } else { "\nErr\n" });
    }
    ret
}
