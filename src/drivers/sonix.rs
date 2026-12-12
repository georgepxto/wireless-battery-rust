//! Teclados SONiX no dongle 2.4 GHz: AJAZZ AK820 MAX e AULA F108 Pro (05AC:024F), AJAZZ AK980 V2
//! (0C45:FEFE), AJAZZ AK820 Pro (0C45:FDFD) e os receptores 342D / 388D / 36B0 / 362D / 19F5 /
//! 0DB0 de outras marcas (EPOMAKER P75, RK R75, Redragon K742B, Lofree Flow 2, NuPhy Air75 V2,
//! NUT65, WEIKAV MAX102, Lemokey Link...). Colecao FF60:0061, reports de 33 bytes (id 0 + 32);
//! os tres primeiros ficam na interface 3, os demais em qualquer interface.
//! Pedido [20 01 00 ... soma]; resposta [20 01 00 nivel ...], reconhecida pelo eco do comando
//! (sem conferir a soma, como as ferramentas do AK820 Pro). So no modo 2.4G. Os dongles 0C45 que
//! respondem nivel 0 sao lidos pelo GET_DEVICE_INFO do driver web da AJAZZ.
//! Portado de krisgfx9/Wireless-Device-Battery-Monitor (GPL-3.0), sonix.cpp;
//! fonte do protocolo: donglover69/sonix-keyboard-studio.

use super::{hex4, sum8, Ctx, Deadline, Status};
use crate::device::Kind;
use crate::hid::HidDevice;

/// (vid, pid, interface; -1 = qualquer). Os receptores de outras marcas vieram de pedidos no repo
/// do krisgfx9 e ainda nao foram testados em hardware.
const DONGLES: &[(u16, u16, i32)] = &[
    (0x05AC, 0x024F, 3),
    (0x0C45, 0xFEFE, 3),
    (0x0C45, 0xFDFD, 3),
    (0x342D, 0xE479, -1), // EPOMAKER P75
    (0x342D, 0xE411, 1), // RSQ_20055_2.4G
    (0x342D, 0xE489, 2), // EPOMAKER Galaxy100
    (0x342D, 0xE485, -1), // RK Royal Kludge R75
    (0x342D, 0xE4BC, -1), // Redragon Arlokks K742B
    (0x342D, 0xE4C2, -1), // M1 V5 VIA
    (0x342D, 0xE407, -1), // Lucky65V2
    (0x388D, 0x0003, -1), // Lofree Flow2
    (0x0DB0, 0x0CA0, -1), // MSI FORGE TKL W FRIEREN EDITION
    (0x36B0, 0x30BD, -1), // Essential75
    (0x342D, 0xE51A, -1), // NUT65
    (0x342D, 0xE487, -1), // RK 2.4G Dongle
    (0x342D, 0xE537, -1), // WEIKAV MAX102
    (0x19F5, 0x3245, -1), // NuPhy Air75V2
    (0x362D, 0xD028, -1), // SKN Qinglong
    (0x362D, 0xD030, -1), // Lemokey Link
    (0x362D, 0xD101, -1), // Wireless Link
    (0x342D, 0xE49F, -1), // Spade65-QMK-2.4GHz
    (0x0DB0, 0x8A8F, -1), // MSI FORGE GK600 TKL WIRELESS
    (0x373B, 0x111F, -1), // ATK A87Pro
    (0x55D4, 0x0664, -1), // W-SOFLE keyboard
    (0xFFFE, 0x003D, -1), // CM81 Zeno
    (0xFFFE, 0x0047, -1), // Vortex NS75
    (0x373B, 0x1053, -1), // MAD60
    (0x6D66, 0x8888, -1), // Zoom 75
    (0x373B, 0x1151, -1), // ATK A98 Pro
    (0x373B, 0x1193, -1), // REKT Hiro 60
    (0x373B, 0x11FF, -1), // ATK YOGO 75 PRO
    (0x6D66, 0x8572, -1), // Meletrix Zoom64
    (0x36B0, 0x3122, -1), // CIDOO QK104PRO
    (0x342D, 0xE4C5, -1), // M1 V5 VIA 2.4G KB
    (0x342D, 0xE471, -1), // EPOMAKER TIDE 75
    (0x19F5, 0x32F5, -1), // NuPhy Halo75 V2
    (0x36B0, 0x3035, -1), // CIDOO QK61
    (0x36B0, 0x3005, -1), // Linky87
    (0x342D, 0xEA80, -1), // IO Custom 68 2.4G
    (0x36B0, 0x2003, -1), // wireless 2.4G Dongle
    (0x362D, 0xD107, -1), // JZM5
];
const LEN: usize = 32;

fn query_level(d: &HidDevice) -> Option<u8> {
    let mut req = [0u8; 1 + LEN];
    req[1] = 0x20;
    req[2] = 0x01;
    req[LEN] = sum8(&req[1..LEN]);
    d.flush();
    d.write(&req).ok()?;
    let end = Deadline::in_ms(500);
    loop {
        if end.expired() {
            return None;
        }
        let r = d.read(end.left())?;
        if r.len() < 4 || r[0] != 0x20 || r[1] != 0x01 || r[2] != 0x00 {
            continue;
        }
        return Some(r[3]);
    }
}

/// Um pacote GET_DEVICE_INFO (comando 10) do driver web da AJAZZ: 24 bytes de dados a partir do 8.
fn read_info_packet(d: &HidDevice, addr: u16, last: bool) -> Option<[u8; 24]> {
    let mut req = [0u8; 1 + LEN];
    req[1] = 0xAA;
    req[2] = 0x10;
    req[3] = 24;
    req[4..6].copy_from_slice(&addr.to_le_bytes());
    req[7] = last as u8;
    d.flush();
    d.write(&req).ok()?;
    let end = Deadline::in_ms(500);
    loop {
        if end.expired() {
            return None;
        }
        let r = d.read(end.left().max(1))?;
        if r.len() >= 32 && r[0] == 0x55 && r[1] == 0x10 && r[2] == 24 && r[3] == req[4] && r[4] == req[5] {
            return r[8..32].try_into().ok();
        }
    }
}

/// AJAZZ AK820 Max Plus no 0C45:FEFE ecoa 20 01 com nivel 0: le pelo GET_DEVICE_INFO.
/// Nos 48 bytes: [16] modo (2 = 2.4 GHz), [17] %, [18] carregando. (krisgfx9 #2854)
fn query_device_info(d: &HidDevice) -> Option<(u8, bool)> {
    let a = read_info_packet(d, 0, false)?;
    let b = read_info_packet(d, 24, true)?;
    let info: Vec<u8> = a.iter().chain(b.iter()).copied().collect();
    (info[16] <= 3 && (1..=100).contains(&info[17])).then(|| (info[17], info[18] != 0))
}

pub fn poll(ctx: &mut Ctx) {
    for &(vid, pid, iface) in DONGLES {
        if ctx.is_claimed(vid, pid) {
            continue;
        }
        for c in ctx.find(vid, pid, |c| {
            (iface < 0 || c.interface_number() == iface) && c.usage_page() == 0xFF60 && c.usage() == 0x0061 && c.output_len() as usize == 1 + LEN && c.input_len() as usize == 1 + LEN
        }) {
            let Some(d) = ctx.open(&c) else { continue };
            // O primeiro pedido pode ficar sem resposta enquanto o link 2.4 GHz acorda.
            let Some(mut level) = query_level(&d).or_else(|| query_level(&d)) else { continue };
            let mut charging = false;
            if vid == 0x0C45 && level == 0 {
                if let Some((l, c)) = query_device_info(&d) {
                    level = l;
                    charging = c;
                }
            }
            let name = c.product_string().unwrap_or("").trim_end_matches(" 2.4G").to_string();
            let mut s = Status::new(format!("sonix:{}:{}", hex4(vid), hex4(pid)), if name.is_empty() { "Wireless keyboard".into() } else { name }, Kind::Keyboard);
            s.connected = (1..=100).contains(&level);
            if s.connected {
                s.percent = level as i32;
                s.charging = charging;
            }
            ctx.add(s, vid, pid);
            break;
        }
    }
}
