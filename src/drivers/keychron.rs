//! Mouses Keychron (VID 3434) e o trackball Nape Pro.
//! Portado de krisgfx9/Wireless-Device-Battery-Monitor (GPL-3.0), keychron.cpp.
//!
//! Do Launcher web da Keychron: output report de 64 bytes sem id [01][00][81][01][0...][checksum],
//! checksum (byte 63) = 0xA1 - soma(bytes 0..62). A resposta classica traz o VID do mouse.
//! Mouses 8K (TurboLink): mesmo pedido com o bit 6 do primeiro byte (41 00 81 01).
//! Mouses 4K (4K Link, colecao FF0A:0001): protocolo "4k"; 40 00 81 00 devolve o PID do mouse.
//! Nape Pro: colecao raw HID FF60:0061 do receptor Link-KM (3434:D026) ou do cabo (0440);
//! B2 lista os slots e A7 31 e encaminhado ao trackball. Fontes: nvalis/nape_pro,
//! gtun/KeychronNapeBatteryWidget, ky0209/NapeBar.
//! Teclados QMK com o patch KC_GET_BATTERY (K5 Max, K8 Max), no receptor Link ou no cabo:
//! FF60:0061, B2 lista os slots e A4 devolve [A4][%][mV LE16][0 bateria / 1 carregando / 2 cheio].
//! Receptor 1K classico (D030/D031): feature 51 06 na colecao 8C; mouses no proprio cabo tambem.
//! Ultra-Link 8K (D028), Link-KM com mouse (D029), TurboLink 8K (D05A) e os cabos do M5 (D048) e do
//! G6 HE 8K (D09D): FFC1:0001, B5 03 lista os slots e B3 06 traz o byte de energia (bits 0-6 = %,
//! bit 7 = carregando). BM25 (D062) no cabo ou no Link-KM e o M6/M6S no Link-KM: o mesmo, com
//! respostas B6/B4.

use super::{hex4, Ctx, Deadline, Status};
use crate::device::Kind;
use crate::hid::HidDevice;

fn set_checksum(p: &mut [u8; 64]) {
    let sum = p[..63].iter().fold(0u8, |a, x| a.wrapping_add(*x));
    p[63] = 0xA1u8.wrapping_sub(sum);
}

fn clean_name(n: &str) -> String {
    if n.is_empty() || n.contains("Link") || n.contains("Receiver") {
        "Keychron mouse".into()
    } else {
        n.into()
    }
}

/// Envia [cmd][00][81][sub] e espera ate 600 ms uma resposta que comece com cmd e tenha sub no byte 3.
fn query(d: &HidDevice, cmd: u8, sub: u8) -> Option<Vec<u8>> {
    let mut p = [0u8; 64];
    p[0] = cmd;
    p[2] = 0x81;
    p[3] = sub;
    set_checksum(&mut p);
    let mut req = vec![0u8]; // report id 0
    req.extend_from_slice(&p);
    d.flush();
    d.write(&req).ok()?;
    let end = Deadline::in_ms(600);
    while !end.expired() {
        let r = d.read(end.left())?;
        if r.len() < 13 {
            return None;
        }
        if r[0] == cmd && r[3] == sub {
            return Some(r);
        }
    }
    None
}

const LINK_KM: u16 = 0xD026;
const NAPE_USB: u16 = 0x0440;
const NAPE_IN_SLOT: u16 = 0x4004;

fn raw_query(d: &HidDevice, cmd: &[u8]) -> Option<Vec<u8>> {
    let mut req = vec![0u8];
    req.extend_from_slice(cmd);
    req.resize(33, 0);
    d.flush();
    d.write(&req).ok()?;
    let end = Deadline::in_ms(600);
    while !end.expired() {
        let r = d.read(end.left())?;
        if r.len() >= cmd.len() + 2 && r.starts_with(cmd) {
            return Some(r);
        }
    }
    None
}

fn poll_nape(ctx: &mut Ctx) {
    for pid in [LINK_KM, NAPE_USB] {
        for c in ctx.find(0x3434, pid, |c| c.usage_page() == 0xFF60 && c.usage() == 0x61 && c.output_len() == 33) {
            let Some(d) = ctx.open(&c) else { continue };
            if pid == LINK_KM {
                // So pergunta quando um Nape Pro esta num slot e conectado.
                let Some(r) = raw_query(&d, &[0xB2]).filter(|r| r.len() >= 17) else { continue };
                let mut connected = false;
                for off in [2usize, 7, 12] {
                    if u16::from_be_bytes([r[off + 2], r[off + 3]]) == NAPE_IN_SLOT {
                        connected = r[off + 4] == 1;
                    }
                }
                if !connected {
                    continue;
                }
            }
            let Some(r) = raw_query(&d, &[0xA7, 0x31]).filter(|r| r[2] <= 100) else { continue };
            let mut s = Status::new("keychron:nape", "Keychron Nape Pro", Kind::Mouse);
            s.percent = r[2] as i32;
            s.charging = r[3] != 0;
            ctx.add(s, 0x3434, pid);
            return;
        }
    }
}

/// Envia [cmd] (32 bytes sem id) e espera uma resposta que comece com cmd.
fn link_query(d: &HidDevice, cmd: u8, ms: u64) -> Option<Vec<u8>> {
    let mut req = vec![0u8; 33];
    req[1] = cmd;
    d.flush();
    d.write(&req).ok()?;
    let end = Deadline::in_ms(ms);
    loop {
        if end.expired() {
            return None;
        }
        let r = d.read(end.left().max(1))?;
        if r.len() < 8 {
            return None;
        }
        if r[0] == cmd {
            return Some(r);
        }
    }
}

fn qmk_keyboard_name(pid: u16) -> &'static str {
    match pid {
        0x0A50..=0x0A58 => "Keychron K5 Max",
        0x0A80..=0x0A85 => "Keychron K8 Max",
        _ => "Keychron keyboard",
    }
}

/// Teclados QMK com o patch de bateria, atras de um receptor Link ou no cabo.
fn poll_link_keyboard(ctx: &mut Ctx, vid: u16, pid: u16) {
    if pid == LINK_KM || pid == NAPE_USB || ctx.is_claimed(vid, pid) {
        return;
    }
    for c in ctx.find(vid, pid, |c| c.usage_page() == 0xFF60 && c.usage() == 0x61 && c.output_len() == 33) {
        let Some(d) = ctx.open(&c) else { continue };
        let mut kb_pid = 0u16;
        let r = if let Some(r) = link_query(&d, 0xB2, 300) {
            let slots = (r[1] as usize).min(5);
            for i in 0..slots {
                let o = 2 + 5 * i;
                if o + 4 >= r.len() {
                    break;
                }
                if u16::from_le_bytes([r[o], r[o + 1]]) == 0x3434 && r[o + 4] != 0 {
                    kb_pid = u16::from_le_bytes([r[o + 2], r[o + 3]]);
                    break;
                }
            }
            if kb_pid == 0 {
                return; // teclado desligado, dormindo ou no cabo
            }
            // Depois de parado, o primeiro pedido se perde enquanto o link acorda.
            match link_query(&d, 0xA4, 400).or_else(|| link_query(&d, 0xA4, 400)) {
                Some(r) => r,
                None => return, // firmware original
            }
        } else {
            kb_pid = pid;
            match link_query(&d, 0xA4, 400) {
                Some(r) => r,
                None => continue,
            }
        };
        if r[1] > 100 {
            return;
        }
        let mut s = Status::new(format!("keychron-kb:{}", hex4(kb_pid)), qmk_keyboard_name(kb_pid), Kind::Keyboard);
        s.percent = r[1] as i32;
        s.charging = r[4] == 1;
        ctx.add(s, vid, pid);
        return;
    }
}

const LEGACY_A: u16 = 0xD030;
const LEGACY_C: u16 = 0xD031;

fn legacy_name(pid: u16) -> &'static str {
    match pid {
        0xD032 | 0xD033 => "Keychron M3",
        0xD035 => "Keychron M1",
        0xD036 | 0xD03E => "Keychron M3 mini",
        0xD03B => "Keychron M2",
        0xD03D => "Keychron M2 mini",
        0xD03F => "Keychron M6",
        0xD044 => "Keychron M7",
        _ => "Keychron mouse",
    }
}

fn poll_legacy_device(ctx: &mut Ctx, pid: u16, wired: bool) {
    for c in ctx.find(0x3434, pid, |c| c.usage_page() == 0x8C && c.feature_len() >= 16) {
        let Some(d) = ctx.open(&c).or_else(|| ctx.open_feature_only(&c)) else { continue };
        if d.send_feature_report(&[0x51, 0x06]).is_err() {
            continue;
        }
        let mut got = None;
        for _ in 0..5 {
            super::sleep_ms(40);
            got = d.get_feature(0x51).filter(|r| r.len() >= 13 && r[1] == 0x06);
            if got.is_some() {
                break;
            }
        }
        let Some(r) = got else { continue };
        if r[2] != 0x01 || u16::from_le_bytes([r[4], r[5]]) != 0x3434 || r[11] > 100 {
            continue;
        }
        let mpid = if wired { pid } else { u16::from_le_bytes([r[6], r[7]]) };
        let key = format!("keychron:{}", hex4(mpid));
        // O mouse foi para o cabo: a leitura do cabo vale.
        if ctx.out.iter().any(|o| o.id == key) {
            ctx.claim(0x3434, pid);
            return;
        }
        let mut s = Status::new(key, legacy_name(mpid), Kind::Mouse);
        s.percent = r[11] as i32;
        s.charging = r[12] == 0x01;
        ctx.add(s, 0x3434, pid);
        return;
    }
}

fn poll_legacy(ctx: &mut Ctx) {
    for mpid in [0xD032, 0xD033, 0xD035, 0xD036, 0xD03B, 0xD03D, 0xD03E, 0xD03F, 0xD044] {
        poll_legacy_device(ctx, mpid, true);
    }
    for rpid in [LEGACY_A, LEGACY_C] {
        poll_legacy_device(ctx, rpid, false);
    }
}

const ULTRA_LINK_8K: u16 = 0xD028;
const LINK_KM_MOUSE: u16 = 0xD029;
const M5_CABLE: u16 = 0xD048;
const TURBO_LINK_8K: u16 = 0xD05A;
const G6_HE_8K_CABLE: u16 = 0xD09D;
const BM25: u16 = 0xD062;
const M6_IN_SLOT: u16 = 0xD064;

/// Report `id` [cmd] na colecao FFC1 e espera ate 600 ms um input report com cmd no primeiro byte.
fn ultra_query(d: &HidDevice, id: u8, cmd: u8, reply_id: u8) -> Option<Vec<u8>> {
    d.flush();
    d.write(&[id, cmd]).ok()?;
    let end = Deadline::in_ms(600);
    while !end.expired() {
        let r = d.read(end.left().max(1))?;
        if r.len() >= 21 && r[1] == cmd && (reply_id == 0 || r[0] == reply_id) {
            return Some(r);
        }
    }
    None
}

fn poll_ultra_link(ctx: &mut Ctx) {
    for rpid in [ULTRA_LINK_8K, LINK_KM_MOUSE, TURBO_LINK_8K, M5_CABLE, G6_HE_8K_CABLE] {
        let colls = ctx.find(0x3434, rpid, |c| c.usage_page() == 0xFFC1 && c.usage() == 0x01 && c.output_len() >= 21 && c.input_len() >= 21);
        for c in colls {
            let Some(d) = ctx.open(&c) else { continue };
            let cable = rpid == M5_CABLE || rpid == G6_HE_8K_CABLE;
            let mut mouse_pid = 0u16;
            if !cable {
                let Some(r) = ultra_query(&d, 0xB5, 0x03, 0) else { continue };
                let mut connected = false;
                for off in [3usize, 8, 13] {
                    let slot_pid = u16::from_le_bytes([r[off + 2], r[off + 3]]);
                    let here = (r[off] | r[off + 1]) != 0 && r[off + 4] != 0;
                    if here && mouse_pid == 0 {
                        mouse_pid = slot_pid;
                    }
                    connected |= here;
                }
                if !connected {
                    continue;
                }
            }
            let Some(r) = ultra_query(&d, 0xB3, 0x06, 0) else { continue };
            let power = r[20];
            let percent = (power & 0x7F) as i32;
            if !(1..=100).contains(&percent) {
                continue;
            }
            let name = match rpid {
                LINK_KM_MOUSE if mouse_pid == M6_IN_SLOT => "Keychron M6".to_string(),
                LINK_KM_MOUSE => "Keychron mouse".to_string(),
                M5_CABLE => "Keychron M5".to_string(),
                G6_HE_8K_CABLE => "Keychron G6 HE 8K".to_string(),
                _ => clean_name(c.product_string().unwrap_or("")),
            };
            let mut s = Status::new(format!("keychron:{}", hex4(rpid)), name, Kind::Mouse);
            s.percent = percent;
            s.charging = power & 0x80 != 0;
            ctx.add(s, 0x3434, rpid);
            break;
        }
    }
}

/// BM25 no cabo ou no Link-KM (D026), ou um M6/M6S no Link-KM.
fn poll_bm25(ctx: &mut Ctx) {
    for pid in [BM25, LINK_KM] {
        let wired = pid == BM25;
        let colls = ctx.find(0x3434, pid, |c| c.usage_page() == 0xFFC1 && c.usage() == 1 && c.input_len() == 64 && c.output_len() == 64);
        for c in colls {
            let Some(d) = ctx.open(&c) else { continue };
            let mut mouse = BM25;
            if !wired {
                let Some(r) = ultra_query(&d, 0xB5, 0x03, 0xB6) else { continue };
                mouse = 0;
                for off in [3usize, 8, 13] {
                    let vid = u16::from_le_bytes([r[off], r[off + 1]]);
                    let model = u16::from_le_bytes([r[off + 2], r[off + 3]]);
                    if vid == 0x3434 && (model == BM25 || model == M6_IN_SLOT) && r[off + 4] == 1 && mouse == 0 {
                        mouse = model;
                    }
                }
                if mouse == 0 {
                    continue;
                }
            }
            let Some(r) = ultra_query(&d, 0xB3, 0x06, 0xB4) else { continue };
            let power = r[20];
            let percent = (power & 0x7F) as i32;
            if power == 0 || percent > 100 {
                continue;
            }
            let name = if mouse == BM25 { "Keychron BM25" } else { "Keychron M6" };
            let mut s = Status::new(format!("keychron:{}", hex4(mouse)), name, Kind::Mouse);
            s.percent = percent;
            s.charging = power & 0x80 != 0;
            ctx.add(s, 0x3434, pid);
            return;
        }
    }
}

fn name_4k(product_id: u16) -> Option<&'static str> {
    Some(match product_id {
        0x0620 | 0x0622 => "Keychron M3 mini 4K",
        0x0621 => "Keychron M4 4K",
        0x0624 => "Keychron M6 4K",
        0x07A0 => "Keychron M3 4K",
        _ => return None,
    })
}

pub fn poll(ctx: &mut Ctx) {
    poll_nape(ctx);
    poll_legacy(ctx);
    poll_ultra_link(ctx);
    poll_bm25(ctx);
    for (vid, pid) in ctx.products(0x3434) {
        for c in ctx.find(vid, pid, |c| c.usage_page() >= 0xFF00 && c.output_len() == 65 && c.input_len() == 65) {
            let Some(d) = ctx.open(&c) else { continue };
            let r1 = query(&d, 0x01, 0x01);
            let tag = r1.as_ref().map_or(0, |r| u16::from_le_bytes([r[6], r[7]]));
            if r1.is_some() && c.usage_page() == 0xFF0A && c.usage() == 0x01 && tag != 0x3434 && tag != 0x362D {
                // Mouse 4K no receptor 4K Link.
                let Some(r) = query(&d, 0x41, 0x01).filter(|r| (1..=100).contains(&r[6])) else { continue };
                let mut name = clean_name(c.product_string().unwrap_or(""));
                if let Some(st) = query(&d, 0x40, 0x00) {
                    if let Some(n) = name_4k(u16::from_le_bytes([st[4], st[5]])) {
                        name = n.into();
                    }
                }
                let mut s = Status::new(format!("keychron:{}", hex4(pid)), name, Kind::Mouse);
                s.percent = r[6] as i32;
                s.charging = r[5] != 0;
                ctx.add(s, vid, pid);
                break;
            }
            let mut found = None;
            if let Some(r1) = r1.as_ref().filter(|r| tag == 0x3434 && r[11] <= 100) {
                found = Some((r1[11], r1[10] != 0)); // protocolo classico (M4 etc.)
            } else if let Some(r) = query(&d, 0x41, 0x01).filter(|r| r[10] <= 3 && r[11] <= 100) {
                found = Some((r[11], r[10] == 1)); // mouse 8K no receptor
            } else if let Some(r1) = r1.as_ref().filter(|r| r[10] <= 3 && (1..=100).contains(&r[11]) && (1..=8).contains(&r[5])) {
                found = Some((r1[11], r1[10] == 1)); // mouse 8K no cabo
            }
            let Some((pct, chg)) = found else { continue };
            let mut s = Status::new(format!("keychron:{}", hex4(pid)), clean_name(c.product_string().unwrap_or("")), Kind::Mouse);
            s.percent = pct as i32;
            s.charging = chg;
            ctx.add(s, vid, pid);
            break;
        }
        poll_link_keyboard(ctx, vid, pid);
    }
}
