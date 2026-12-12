//! Glorious Model I 2 Wireless (receptor 093A:821D).
//! Portado de krisgfx9/Wireless-Device-Battery-Monitor (GPL-3.0), glorious_model_i2.cpp
//! (protocolo de tvollstaedt/glorious-i2-battery).
//! O receptor manda o nivel sozinho a cada 20-40 s: input report 6 na colecao FF00:FF00
//! (interface 1), [06][FB][nivel][..]. Nao responde a pedidos, entao so escutamos: um handle de
//! leitura fica aberto entre as leituras e o Windows guarda os frames na fila. O cabo (821A) nao
//! manda nada; com ele presente o mouse esta carregando e fica o ultimo nivel do receptor.

use super::Ctx;
use super::Status;
use crate::device::Kind;
use crate::hid::HidDevice;
use std::collections::HashMap;
use std::ffi::CString;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const VID: u16 = 0x093A;
const RECEIVER: u16 = 0x821D;
const CABLE: u16 = 0x821A;
/// Frames a cada 20-40 s; mais velho que isto, o mouse esta desligado.
const FRESH: Duration = Duration::from_secs(90);

struct Listener {
    dev: HidDevice,
    percent: Option<u8>,
    last: Option<Instant>,
}

static LISTENERS: Mutex<Option<HashMap<CString, Listener>>> = Mutex::new(None);

pub fn parse(r: &[u8]) -> Option<u8> {
    (r.len() >= 3 && r[0] == 0x06 && r[1] == 0xFB && r[2] <= 100).then_some(r[2])
}

pub fn poll(ctx: &mut Ctx) {
    if ctx.is_claimed(VID, RECEIVER) {
        return;
    }
    let mut guard = LISTENERS.lock().unwrap();
    let listeners = guard.get_or_insert_with(HashMap::new);
    let colls = ctx.find(VID, RECEIVER, |c| c.interface_number() == 1 && c.usage_page() == 0xFF00 && c.usage() == 0xFF00 && c.input_len() == 8);
    let present: Vec<CString> = colls.iter().map(|c| c.path().to_owned()).collect();
    listeners.retain(|k, _| present.contains(k));
    for c in &colls {
        let key = c.path().to_owned();
        let fresh = !listeners.contains_key(&key);
        if fresh {
            let Some(dev) = ctx.open_read_only(c) else { continue };
            listeners.insert(key.clone(), Listener { dev, percent: None, last: None });
        }
        let l = listeners.get_mut(&key).unwrap();
        // Esvazia a fila; um ouvinte novo espera ate 5 s pelo primeiro frame.
        let until = Instant::now() + Duration::from_secs(if fresh { 5 } else { 0 });
        loop {
            let wait = if fresh {
                let left = until.saturating_duration_since(Instant::now()).as_millis() as u32;
                if left == 0 {
                    break;
                }
                left
            } else {
                30
            };
            let Some(r) = l.dev.read(wait) else { break };
            if let Some(p) = parse(&r) {
                l.percent = Some(p);
                l.last = Some(Instant::now());
            }
        }
        let Some(percent) = l.percent else { continue };
        let cable = !ctx.find(VID, CABLE, |_| true).is_empty();
        let mut s = Status::new("glorious:model-i-2", "Glorious Model I 2 Wireless", Kind::Mouse);
        if !cable && l.last.is_none_or(|t| t.elapsed() > FRESH) {
            s.asleep = true; // desligado: mantem o ultimo nivel
        } else {
            s.percent = percent as i32;
            s.charging = cable;
        }
        ctx.add(s, VID, RECEIVER);
        break;
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn parses_battery_frame() {
        assert_eq!(super::parse(&[0x06, 0xFB, 57, 1, 0, 0, 0, 0]), Some(57));
        assert_eq!(super::parse(&[0x06, 0xFA, 57]), None);
        assert_eq!(super::parse(&[0x06, 0xFB, 101]), None);
    }
}
