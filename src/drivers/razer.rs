//! Mouses, teclados e dongles Razer sem fio (VID 1532). Feature report de 90 bytes (id 0):
//! [0] status [1] transaction id [5] tamanho [6] classe [7] id [8..87] argumentos [88] crc (xor 2..87).
//! Bateria: classe 07 id 80 -> args[1] 0..255. Carregando: 07 84 -> args[1] = 1.
//! Portado de krisgfx9/Wireless-Device-Battery-Monitor (GPL-3.0), razer.cpp; protocolo do OpenRazer.

use super::{clamp100, hex4, sleep_ms, Ctx, Status};
use crate::device::{Kind, State};
use crate::hid::HidDevice;

fn keyboard_tid(pid: u16) -> u8 {
    match pid {
        0x025C | 0x0271 | 0x0290 | 0x0296 | 0x02BA | 0x02D2 | 0x02D5 => 0x9F,
        0x0258 | 0x0292 | 0x0298 | 0x02B9 | 0x02CD | 0x02D4 | 0x02D7 => 0x1F,
        0x025A => 0x3F,
        _ => 0,
    }
}

#[derive(PartialEq)]
enum Rz {
    Ok(Vec<u8>),
    Offline,
    Unsupported,
    NoReply,
}

fn command(d: &HidDevice, pid: u16, tid: u8, cls: u8, id: u8, size: u8) -> Rz {
    command_arg(d, pid, tid, cls, id, size, 0)
}

fn command_arg(d: &HidDevice, pid: u16, tid: u8, cls: u8, id: u8, size: u8, first_arg: u8) -> Rz {
    let slot_query = cls == 0x00 && id == 0xBF;
    let mut rep = [0u8; 91];
    {
        let r = &mut rep[1..];
        r[1] = tid;
        r[5] = size;
        r[6] = cls;
        r[7] = id;
        r[8] = first_arg;
        r[88] = r[2..88].iter().fold(0, |a, x| a ^ x);
    }
    let mut send = true;
    let mut res = Rz::NoReply;
    for attempt in 0..(if slot_query { 4 } else { 8 }) {
        if send && d.send_feature_report(&rep).is_err() {
            return Rz::NoReply;
        }
        // Teclados sem fio precisam de ~5 ms; esperar demais deixa o Synapse trocar a resposta.
        // A lista de slots e local ao receptor.
        sleep_ms(if slot_query || keyboard_tid(pid) != 0 { 5 } else if attempt == 0 { 15 } else { 40 });
        send = true;
        res = Rz::NoReply;
        let mut buf = [0u8; 91];
        let Ok(n) = d.get_feature_report(&mut buf) else { continue };
        if n < 91 {
            continue;
        }
        let a = &buf[1..];
        let crc = a[2..88].iter().fold(0, |x, y| x ^ y);
        if a[1] != tid || a[2] != 0 || a[3] != 0 || a[4] != 0 || a[5] != size || a[6] != cls || a[7] != id || a[88] != crc {
            continue; // o Synapse divide a caixa de feature reports
        }
        match a[0] {
            0x01 => send = false, // ocupado: espera este pedido terminar
            0x02 => return Rz::Ok(a[8..88].to_vec()),
            0x04 => res = Rz::Offline,
            0x03 | 0x05 => return Rz::Unsupported,
            _ => {}
        }
    }
    res
}

fn clean_name(n: &str) -> String {
    let mut n = n.to_string();
    for suffix in [" Dongle", " (Wired)", " (Wireless)", " Wireless Receiver", " Receiver", " HyperSpeed Dongle"] {
        if n.len() > suffix.len() && n.ends_with(suffix) {
            n.truncate(n.len() - suffix.len());
        }
    }
    if n.is_empty() {
        "Razer device".into()
    } else {
        n
    }
}

const KEYBOARD_PIDS: &[u16] = &[
    0x010D, 0x010E, 0x010F, 0x0111, 0x0113, 0x0118, 0x011A, 0x011B, 0x011C, 0x0201, 0x0202, 0x0203, 0x0204, 0x0205, 0x0207, 0x0208, 0x0209, 0x020F, 0x0210, 0x0211, 0x0214, 0x0216, 0x0217,
    0x021A, 0x021E, 0x021F, 0x0220, 0x0221, 0x0224, 0x0225, 0x0226, 0x0227, 0x0228, 0x022A, 0x022B, 0x022C, 0x022D, 0x022F, 0x0232, 0x0233, 0x0234, 0x0235, 0x0237, 0x0239, 0x023A, 0x023B,
    0x023F, 0x0240, 0x0241, 0x0243, 0x0244, 0x0245, 0x0246, 0x024A, 0x024B, 0x024C, 0x024D, 0x024E, 0x0252, 0x0253, 0x0255, 0x0256, 0x0257, 0x0258, 0x0259, 0x025A, 0x025C, 0x025D, 0x025E,
    0x0266, 0x0268, 0x0269, 0x026A, 0x026B, 0x026C, 0x026D, 0x026E, 0x026F, 0x0270, 0x0271, 0x0276, 0x0279, 0x027A, 0x0282, 0x0287, 0x028A, 0x028B, 0x028C, 0x028D, 0x028F, 0x0290, 0x0292,
    0x0293, 0x0294, 0x0295, 0x0296, 0x0298, 0x029D, 0x029E, 0x029F, 0x02A0, 0x02A1, 0x02A2, 0x02A3, 0x02A5, 0x02A6, 0x02A7, 0x02B0, 0x02B6, 0x02B8, 0x02B9, 0x02BA, 0x02C5, 0x02C6, 0x02C7,
    0x02CD, 0x02CF, 0x02D2, 0x02D4, 0x02D5, 0x02D7, 0x02E0, 0x02E1, 0x02EA, 0x0A24,
];

const MOUSE_PIDS: &[u16] = &[
    0x0013, 0x0015, 0x0016, 0x001F, 0x0020, 0x0024, 0x0025, 0x0029, 0x002E, 0x002F, 0x0032, 0x0034, 0x0036, 0x0037, 0x0038, 0x0039, 0x003E, 0x003F, 0x0040, 0x0041, 0x0042, 0x0043, 0x0044,
    0x0045, 0x0046, 0x0048, 0x004C, 0x004F, 0x0050, 0x0053, 0x0054, 0x0059, 0x005A, 0x005B, 0x005C, 0x005E, 0x005F, 0x0060, 0x0062, 0x0064, 0x0065, 0x0067, 0x006A, 0x006B, 0x006C, 0x006E,
    0x006F, 0x0070, 0x0071, 0x0072, 0x0073, 0x0077, 0x0078, 0x007A, 0x007B, 0x007C, 0x007D, 0x0080, 0x0083, 0x0084, 0x0085, 0x0086, 0x0088, 0x008A, 0x008C, 0x008D, 0x008F, 0x0090, 0x0091,
    0x0094, 0x0095, 0x0096, 0x0098, 0x0099, 0x009A, 0x009C, 0x009E, 0x009F, 0x00A1, 0x00A3, 0x00A5, 0x00A6, 0x00A7, 0x00A8, 0x00AA, 0x00AB, 0x00AF, 0x00B0, 0x00B2, 0x00B3, 0x00B4, 0x00B6,
    0x00B7, 0x00B8, 0x00B9, 0x00BE, 0x00BF, 0x00C0, 0x00C1, 0x00C2, 0x00C3, 0x00C4, 0x00C5, 0x00C7, 0x00C8, 0x00CB, 0x00CC, 0x00CD, 0x00D0, 0x00D1, 0x00D3, 0x00D4, 0x00D6, 0x00D7, 0x00DA,
    0x00DB, 0x00DE, 0x00DF, 0x00E0, 0x00E5, 0x00E6,
];

/// Slots do receptor HyperSpeed Multi-Device (OpenRazer #1892): [ativo, PID alto, PID baixo] x2;
/// o mouse usa o tid 1F e o teclado 9F. Slot vazio: segue o caminho normal de um aparelho.
fn receiver_slots(d: &HidDevice, pid: u16) -> Option<[(u16, u8, bool); 2]> {
    let Rz::Ok(a) = command_arg(d, pid, 0x1F, 0x00, 0xBF, 0x31, 0x10) else { return None };
    if a[0] != 2 || a[1] > 1 || a[4] > 1 {
        return None;
    }
    let m = u16::from_be_bytes([a[2], a[3]]);
    let k = u16::from_be_bytes([a[5], a[6]]);
    let valid = |p: u16| p != 0 && p != 0xFFFF;
    (valid(m) && valid(k) && m != k).then_some([(m, 0x1F, a[1] == 1), (k, 0x9F, a[4] == 1)])
}

fn slot_name(ctx: &Ctx, pid: u16, kind: Kind) -> String {
    if let Some(n) = ctx.find(0x1532, pid, |c| c.product_string().is_some_and(|n| !n.is_empty())).first().and_then(|c| c.product_string()) {
        return clean_name(n);
    }
    match pid {
        0x00A8 => "Razer Naga V2 Pro".into(),
        0x00DF => "Razer Viper V3 Pro SE".into(),
        0x0296 => "Razer DeathStalker V2 Pro Tenkeyless".into(),
        0x02D5 => "Razer BlackWidow V4 Tenkeyless HyperSpeed".into(),
        _ => format!("{} ({})", if kind == Kind::Mouse { "Razer Mouse" } else { "Razer Keyboard" }, hex4(pid)),
    }
}

fn reading(s: &mut Status, d: &HidDevice, pid: u16, tid: u8, res: &Rz) {
    match res {
        Rz::Ok(args) => {
            s.percent = clamp100((args[1] as i32 * 100 + 127) / 255);
            if let Rz::Ok(ch) = command(d, pid, tid, 0x07, 0x84, 0x02) {
                s.charging = ch[1] == 1;
            }
        }
        _ => s.connected = false,
    }
}

/// Cabo e receptor podem mostrar o mesmo aparelho: fica um so (mesma chave ou nome), e uma leitura
/// valida vence a do receptor sem o mouse (krisgfx9 db0e7cb).
fn add_reading(ctx: &mut Ctx, first: usize, s: Status, vid: u16, pid: u16) {
    let name = s.name.clone();
    let key = s.key.clone();
    let pos = ctx.out[first..].iter().position(|o| o.id == key || o.name.as_deref().is_some_and(|n| n == name));
    let Some(i) = pos.map(|i| i + first) else {
        ctx.add(s, vid, pid);
        return;
    };
    ctx.claim(vid, pid);
    let live = s.connected && s.percent >= 0;
    let obs = s.into_observation();
    let o = &mut ctx.out[i];
    match (&mut o.state, obs.state) {
        (State::Off | State::Unreachable, new) if live => o.state = new,
        (State::Battery { charging, .. }, State::Battery { charging: c, .. }) => *charging |= c,
        _ => {}
    }
}

pub fn poll(ctx: &mut Ctx) {
    let first = ctx.out.len();
    for (vid, pid) in ctx.products(0x1532) {
        for c in ctx.find(vid, pid, |c| c.feature_len() == 91) {
            let Some(d) = ctx.open_feature_only(&c) else { continue };
            let name = clean_name(c.product_string().unwrap_or(""));
            let kind = if KEYBOARD_PIDS.contains(&pid) {
                Kind::Keyboard
            } else if MOUSE_PIDS.contains(&pid) {
                Kind::Mouse
            } else {
                match ctx.kind_from_collections(vid, pid) {
                    Kind::Other => Kind::from_name(&name),
                    k => k,
                }
            };

            // Receptor com mouse e teclado ao mesmo tempo (krisgfx9 razer.cpp).
            if matches!(kind, Kind::Mouse | Kind::Keyboard) {
                if let Some(slots) = receiver_slots(&d, pid) {
                    for (spid, tid, active) in slots {
                        let res = if active { command(&d, pid, tid, 0x07, 0x80, 0x02) } else { Rz::Offline };
                        if !matches!(res, Rz::Ok(_) | Rz::Offline) {
                            continue;
                        }
                        let skind = if tid == 0x1F { Kind::Mouse } else { Kind::Keyboard };
                        let mut s = Status::new(format!("razer:{}", hex4(spid)), slot_name(ctx, spid, skind), skind);
                        reading(&mut s, &d, pid, tid, &res);
                        add_reading(ctx, first, s, vid, pid);
                    }
                    ctx.claim(vid, pid);
                    break;
                }
            }

            let kt = keyboard_tid(pid);
            let tids: &[u8] = if kt != 0 { &[kt] } else { &[0x1F, 0x3F, 0xFF, 0x08, 0x9F] };
            let mut found = None;
            let mut offline = false;
            for &t in tids {
                match command(&d, pid, t, 0x07, 0x80, 0x02) {
                    Rz::Ok(args) => {
                        found = Some((t, Rz::Ok(args)));
                        break;
                    }
                    Rz::Offline => offline = true, // pode ser "transaction id errado": continua
                    _ => {}
                }
            }
            if found.is_none() && !offline {
                continue;
            }
            // O Viper V2 Pro muda de PID entre o cabo (00A5) e o receptor (00A6): uma chave so.
            let key = if matches!(pid, 0x00A5 | 0x00A6) { "razer:00A6".to_string() } else { format!("razer:{}", hex4(pid)) };
            let mut s = Status::new(key, name, kind);
            match &found {
                None => s.connected = false,
                Some((tid, res)) => reading(&mut s, &d, pid, *tid, res),
            }
            add_reading(ctx, first, s, vid, pid);

            // Mouse pareado no receptor do teclado: so pergunta quando o mouse nao tem dongle proprio.
            if kt == 0x9F {
                let separate_mouse = ctx.api.device_list().any(|col| col.vendor_id() == 0x1532 && col.product_id() != pid && ctx.kind_from_collections(0x1532, col.product_id()) == Kind::Mouse);
                if !separate_mouse {
                    for mt in [0x1F, 0x3F] {
                        match command(&d, pid, mt, 0x07, 0x80, 0x02) {
                            Rz::Offline | Rz::NoReply => break,
                            res @ Rz::Ok(_) => {
                                let mut m = Status::new(format!("razer:{}:{:02X}", hex4(pid), mt), "Razer mouse", Kind::Mouse);
                                reading(&mut m, &d, pid, mt, &res);
                                add_reading(ctx, first, m, vid, pid);
                                break;
                            }
                            _ => continue,
                        }
                    }
                }
            }
            break;
        }
    }
}
