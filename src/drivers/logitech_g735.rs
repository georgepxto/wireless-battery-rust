//! Logitech G735 no dongle LIGHTSPEED (046D:0AD8).
//! Portado de krisgfx9/Wireless-Device-Battery-Monitor (GPL-3.0), logitech_g735.cpp.
//! O dongle nao tem as colecoes HID++ classicas; o headset responde pela colecao FF03:0001,
//! report F2 (271 bytes), que embrulha mensagens HID++ 2.0 no estilo Centurion:
//!   pedido   F2 01 05 1E FA 82 40 CE 00 00 00 20 00 00 00 00 | idx  fn<<4|sw  parametros
//!   resposta F2 00 ... (16 bytes)                             | idx  fn<<4|sw  dados
//!   erro     ...                                              | FF   idx  fn<<4|sw  codigo
//! Root getFeature(0x0104 CenturionBatterySoc) da o indice; a funcao 0 dele devolve
//! [nivel %][proximo nivel][estado de carga], 1 ou 2 = carregando. Software id 0xB.

use super::{Ctx, Deadline, Status};
use crate::device::Kind;
use crate::hid::HidDevice;

const VID: u16 = 0x046D;
const PID: u16 = 0x0AD8;
const REPORT: u8 = 0xF2;
const SW_ID: u8 = 0x0B;
const PAYLOAD: usize = 16;
const HEADER: [u8; PAYLOAD] = [0xF2, 0x01, 0x05, 0x1E, 0xFA, 0x82, 0x40, 0xCE, 0x00, 0x00, 0x00, 0x20, 0x00, 0x00, 0x00, 0x00];

enum Answer {
    Data(Vec<u8>),
    Error,
    Silent,
}

fn call(d: &HidDevice, end: &Deadline, idx: u8, func: u8, params: &[u8]) -> Answer {
    let fnsw = (func << 4) | SW_ID;
    let mut req = HEADER.to_vec();
    req.push(idx);
    req.push(fnsw);
    req.extend_from_slice(params);
    d.flush();
    if d.write(&req).is_err() {
        return Answer::Silent;
    }
    loop {
        if end.expired() {
            return Answer::Silent;
        }
        let Some(r) = d.read(end.left().max(1)) else { return Answer::Silent };
        if r.len() < PAYLOAD + 4 || r[0] != REPORT || r[1] != 0x00 {
            continue;
        }
        let m = &r[PAYLOAD..];
        if m[0] == idx && m[1] == fnsw {
            return Answer::Data(m[2..].to_vec());
        }
        if m[0] == 0xFF && m[1] == idx && m[2] == fnsw {
            return Answer::Error;
        }
    }
}

pub fn poll(ctx: &mut Ctx) {
    if ctx.is_claimed(VID, PID) {
        return;
    }
    let colls = ctx.find(VID, PID, |c| c.usage_page() == 0xFF03 && c.usage() == 1 && c.input_len() == 271 && c.output_len() == 271);
    let Some(d) = colls.first().and_then(|c| ctx.open(c)) else { return };
    let mut s = Status::new("g735:0AD8", "Logitech G735", Kind::Headset);
    let end = Deadline::in_ms(1000);
    let idx = match call(&d, &end, 0x00, 0, &[0x01, 0x04]) {
        Answer::Data(p) if !p.is_empty() => p[0],
        _ => 0,
    };
    match if idx != 0 { call(&d, &end, idx, 0, &[]) } else { Answer::Silent } {
        Answer::Data(p) if !p.is_empty() && p[0] <= 100 => {
            s.percent = p[0] as i32;
            s.charging = p.len() >= 3 && matches!(p[2], 1 | 2);
        }
        _ => s.connected = false, // headset desligado ou fora de alcance
    }
    ctx.add(s, VID, PID);
}
