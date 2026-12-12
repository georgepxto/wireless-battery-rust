//! Headsets HyperX sem fio e mouses Pulsefire (VID 03F0 da HP e 0951 da Kingston).
//! Portado de krisgfx9/Wireless-Device-Battery-Monitor (GPL-3.0), hyperx.cpp; protocolos de
//! Medprj/HyperXWM, LennardKittner/HyperHeadset, davidsantanaalves/HyperBatteryMonitor (MIT)
//! e Sapd/HeadsetControl.

use super::{clamp100, hex4, interpolate, read_until, sleep_ms, Ctx, Status};
use crate::device::Kind;
use crate::hid::{DeviceInfo, HidDevice};

fn query(d: &HidDevice, req: &[u8], ms: u64, accept: impl Fn(&[u8]) -> bool) -> Option<Vec<u8>> {
    d.write(req).ok()?;
    read_until(d, ms, |r| accept(r).then(|| r.to_vec()))
}

fn base(pid: u16, name: &str) -> Status {
    Status::new(format!("hyperx:{}", hex4(pid)), name, Kind::Headset)
}

/// Cloud III Wireless: 66 <cmd>; 82 -> [2] conectado, 8A -> [2] carregando, 89 -> [4] %.
fn cloud3(d: &HidDevice, pid: u16) -> Option<Status> {
    let q = |cmd: u8| query(d, &[0x66, cmd], 800, |r| r.len() >= 5 && r[0] == 0x66 && r[1] == cmd);
    let r = q(0x82)?;
    // 0795 e o segundo id do Cloud II Core Wireless (por exemplo carregando): uma entrada so.
    let core = matches!(pid, 0x069F | 0x0995 | 0x0795);
    let mut s = base(if pid == 0x0795 { 0x0995 } else { pid }, if core { "HyperX Cloud II Core Wireless" } else { "HyperX Cloud III Wireless" });
    s.connected = r[2] != 0;
    if s.connected {
        if let Some(r) = q(0x8A) {
            s.charging = r[2] == 1;
        }
        if let Some(r) = q(0x89).filter(|r| r[4] <= 100) {
            s.percent = r[4] as i32;
        }
    }
    Some(s)
}

/// Cloud II Wireless (HP): 06 FF BB <cmd>; 02 -> [7] %, 03 -> [4] carregando.
fn cloud2(d: &HidDevice, pid: u16) -> Option<Status> {
    let q = |cmd: u8| query(d, &[0x06, 0xFF, 0xBB, cmd], 1000, |r| r.len() >= 8 && r[0] == 0x06 && r[1] == 0xFF && r[2] == 0xBB && r[3] == cmd);
    let r = q(0x02).filter(|r| r[7] <= 100)?;
    let mut s = base(pid, "HyperX Cloud II Wireless");
    s.percent = r[7] as i32;
    s.charging = q(0x03).is_some_and(|r| r[4] == 1);
    Some(s)
}

/// Cloud II Wireless (Kingston 0951:1718): frame fixo, resposta 0B 00 BB <cmd>.
fn cloud2_kingston(d: &HidDevice, pid: u16) -> Option<Status> {
    let q = |cmd: u8| {
        let req = [0x06, 0x00, 0x02, 0x00, 0x9A, 0x00, 0x00, 0x68, 0x4A, 0x8E, 0x0A, 0x00, 0x00, 0x00, 0xBB, cmd, 0x00];
        query(d, &req, 1000, |r| r.len() >= 8 && r[0] == 0x0B && r[2] == 0xBB && r[3] == cmd)
    };
    let r = q(0x02).filter(|r| r[7] <= 100)?;
    let mut s = base(pid, if pid == 0x16EA || pid == 0x16EB { "HyperX Cloud Flight S" } else { "HyperX Cloud II Wireless" });
    s.percent = r[7] as i32;
    s.charging = q(0x03).is_some_and(|r| r[4] == 1);
    Some(s)
}

/// Pulsefire Haste 2 (Core / Mini) Wireless: o mesmo par 52 01 / 50 02 do Cloud Alpha 2, na colecao do
/// fabricante do dongle. Depois de religar o dongle inunda o canal, entao sem resposta de link quem decide
/// e a consulta de bateria. Por uns 5 s depois de ligar o mouse informa 40% em vez do nivel real: uma
/// leitura nessa janela nao vale. (ngenuity-linux-cli; conferido no repo do krisgfx9)
fn haste_wireless(d: &HidDevice, pid: u16) -> Option<Status> {
    use std::sync::Mutex;
    use std::time::{Duration, Instant};
    static LINK_UP: Mutex<(Option<Instant>, bool)> = Mutex::new((None, false));
    let q = |cmd: u8, sub: u8| query(d, &[cmd, sub], 1000, |r| r.len() >= 8 && r[0] == cmd + 1 && r[1] == sub);
    let wired = pid == HASTE2_CABLE;
    // Enquanto o dongle acorda o mouse, a consulta volta FF ..: repete ate 4 vezes (krisgfx9 #376).
    let battery_q = || {
        for _ in 0..4 {
            let r = query(d, &[0x50, 0x02], 1000, |r| (!r.is_empty() && r[0] == 0xFF) || (r.len() >= 8 && r[0] == 0x51 && r[1] == 0x02))?;
            if r[0] != 0xFF {
                return (r[2] <= 100).then_some(r);
            }
            sleep_ms(30);
        }
        None
    };
    let link = q(0x52, 0x01);
    // No cabo o mouse esta sempre la.
    let linked = wired || link.as_ref().is_none_or(|r| r[2] != 0);
    let battery = if linked { battery_q() } else { None };
    if link.is_none() && battery.is_none() {
        return None;
    }
    let settle = Duration::from_secs(6);
    let mut g = LINK_UP.lock().unwrap();
    if !linked {
        g.0 = None;
    } else if g.0.is_none() {
        // Na primeira leitura do app, o mouse ja estava ligado ha tempo.
        g.0 = Some(if g.1 { Instant::now() } else { Instant::now().checked_sub(settle).unwrap_or_else(Instant::now) });
    }
    g.1 = true;
    let settled = g.0.is_some_and(|t| t.elapsed() >= settle);
    drop(g);
    let name = match pid {
        0x0AB5 => "HyperX Pulsefire Haste 2 Core Wireless",
        0x0DA0 => "HyperX Pulsefire Haste 2 Mini",
        0x06BF => "HyperX Pulsefire Saga Pro",
        _ => "HyperX Pulsefire Haste 2 Wireless",
    };
    // No cabo, a mesma chave do dongle: o historico continua enquanto carrega.
    let mut s = Status::new(format!("hyperx:{}", hex4(if wired { HASTE2_DONGLE } else { pid })), name, Kind::Mouse);
    s.connected = linked;
    if let Some(r) = battery.filter(|_| settled) {
        s.percent = r[2] as i32;
        s.charging = r[3] == 1 || r[3] == 2;
    }
    Some(s)
}

const HASTE2_DONGLE: u16 = 0x0F98;
const HASTE2_CABLE: u16 = 0x0D97;

/// Pulsefire Haste original (nao o 2): 64 bytes sem id, 51 -> [4] %, [5] 1 carregando / 2 cheio.
/// 028E = receptor, 048E = cabo. (OpenMouse-Project/mouse-protocol, open-pulsefire-haste)
fn haste_original(d: &HidDevice, pid: u16) -> Option<Status> {
    let r = query(d, &[0x00, 0x51], 800, |r| r.len() >= 6 && r[0] == 0x51)?;
    let mut s = Status::new(format!("hyperx:{}", hex4(pid)), "HyperX Pulsefire Haste Wireless", Kind::Mouse);
    if (1..=100).contains(&r[4]) {
        s.percent = r[4] as i32;
        s.charging = matches!(r[5], 0x01 | 0x02);
    }
    Some(s)
}

/// Pulsefire Dart (dongle Kingston 0951:16E1, FF00 no MI_02): 51 -> 51 00 00 03 <%> <1 carregando>.
/// Outro formato (51 00 02 EC 05 ..) nao traz nivel: mantem o ultimo. (santeri3700, PlasmaNGenuity)
fn pulsefire_dart(d: &HidDevice, pid: u16) -> Option<Status> {
    let r = query(d, &[0x00, 0x51], 1000, |r| r.len() >= 6 && r[0] == 0x51)?;
    let mut s = Status::new(format!("hyperx:{}", hex4(pid)), "HyperX Pulsefire Dart", Kind::Mouse);
    if r[1] != 0 || r[2] != 0 || r[3] != 0x03 || r[4] > 100 {
        s.asleep = true;
    } else {
        s.percent = r[4] as i32;
        s.charging = r[5] == 0x01;
    }
    Some(s)
}

/// Cloud Alpha Wireless: 21 BB <cmd>; 03 -> [3]==1 offline, 0C -> carregando, 0B -> %.
fn cloud_alpha(d: &HidDevice, pid: u16) -> Option<Status> {
    let q = |cmd: u8| query(d, &[0x21, 0xBB, cmd], 1000, |r| r.len() >= 4 && r[0] == 0x21 && r[2] == cmd);
    let r = q(0x03)?;
    let mut s = base(pid, "HyperX Cloud Alpha Wireless");
    s.connected = r[3] != 0x01;
    if s.connected {
        s.charging = q(0x0C).is_some_and(|r| r[3] == 0x01);
        if let Some(r) = q(0x0B).filter(|r| r[3] <= 100) {
            s.percent = r[3] as i32;
        }
    }
    Some(s)
}

/// Cloud Alpha 2 Wireless: [cmd][sub] -> [cmd+1][sub]; 52 01 -> [2] conectado, 50 02 -> [2] %, [3] carregando.
fn cloud_alpha2(d: &HidDevice, pid: u16) -> Option<Status> {
    let q = |cmd: u8, sub: u8| query(d, &[cmd, sub], 1000, |r| r.len() >= 8 && r[0] == cmd + 1 && r[1] == sub);
    let r = q(0x52, 0x01)?;
    let mut s = base(pid, "HyperX Cloud Alpha 2 Wireless");
    s.connected = r[2] != 0;
    if s.connected {
        if let Some(r) = q(0x50, 0x02).filter(|r| r[2] <= 100) {
            s.percent = r[2] as i32;
            s.charging = r[3] == 0x01;
        }
    }
    Some(s)
}

/// Cloud Flight: 21 FF 05 -> [3..4] mV (acima de 0x100B = carregando).
fn cloud_flight(d: &HidDevice, pid: u16) -> Option<Status> {
    let r = query(d, &[0x21, 0xFF, 0x05], 1000, |r| r.len() >= 5)?;
    let mv = u16::from_be_bytes([r[3], r[4]]) as f64;
    let mut s = base(pid, "HyperX Cloud Flight");
    if mv > 0x100B as f64 {
        s.charging = true;
    } else if mv <= 3648.0 {
        s.percent = clamp100((0.00125 * mv) as i32);
    } else if mv > 3975.0 {
        s.percent = 100;
    } else {
        let p = 0.00000002547505 * mv.powi(4) - 0.0003900299 * mv.powi(3) + 2.238321 * mv * mv - 5706.256 * mv + 5452299.0;
        s.percent = clamp100(p.round() as i32);
    }
    Some(s)
}

/// Cloud III S Wireless: report 0C [02 03 01 00 <cmd>]; resposta [5] = cmd, [6] = valor.
/// 02 -> [6] == 2 conectado, 06 -> %, 48 -> 0 descarregando / 1 carregando / 2 cheio.
fn cloud3s(d: &HidDevice, pid: u16) -> Option<Status> {
    let q = |cmd: u8| query(d, &[0x0C, 0x02, 0x03, 0x01, 0x00, cmd], 1000, |r| r.len() >= 7 && r[0] == 0x0C && r[5] == cmd && r[6] != 0xFF);
    let r = q(0x02)?;
    let mut s = base(pid, if pid == 0x03C6 { "HyperX Cloud Stinger 3 Wireless" } else { "HyperX Cloud III S Wireless" });
    s.connected = r[6] == 2;
    if s.connected {
        if let Some(r) = q(0x06).filter(|r| r[6] <= 100) {
            s.percent = r[6] as i32;
        }
        s.charging = q(0x48).is_some_and(|r| r[6] == 1 || r[6] == 2);
    }
    Some(s)
}

/// Cloud Stinger Core Wireless: feature report FF na colecao FF00:0001.
fn stinger_core(d: &HidDevice, pid: u16) -> Option<Status> {
    const CONNECTION: [u8; 20] = [0xFF, 0x07, 0x00, 0xFD, 0x04, 0x00, 0x00, 0x02, 0x82, 0x03, 0x05, 0x29, 0x0F, 0x00, 0x00, 0x03, 0x68, 0x10, 0x00, 0x00];
    const BATTERY: [u8; 12] = [0xFF, 0x07, 0x00, 0xFD, 0x04, 0x0C, 0xF1, 0x02, 0x01, 0x04, 0xF0, 0x0C];
    const PCT: [i32; 11] = [100, 90, 80, 70, 60, 50, 40, 30, 20, 10, 0];
    const CHARGING_MV: [i32; 11] = [4130, 4090, 4050, 4000, 3967, 3946, 3930, 3916, 3871, 3831, 3400];
    const DISCHARGING_MV: [i32; 11] = [4121, 4042, 3954, 3905, 3838, 3785, 3763, 3738, 3700, 3651, 3517];
    // Receptores PlayStation (03F0:0A93, 0951:1713), DTS (03F0:0A8E) e Cloud Core Wireless DTS (0951:173F).
    let ps = matches!(pid, 0x0A93 | 0x1713 | 0x173F | 0x0A8E);
    let exchange = |cmd: &[u8], good: fn(&[u8]) -> bool| -> (bool, Option<Vec<u8>>) {
        if d.send_feature_report(cmd).is_err() {
            return (false, None);
        }
        let mut last = None;
        for _ in 0..(if ps { 10 } else { 1 }) {
            sleep_ms(20);
            let Some(r) = d.get_feature(0xFF).filter(|r| r.len() >= 13) else { return (false, last) };
            let ok = !ps || good(&r);
            last = Some(r);
            if ok {
                return (true, last);
            }
        }
        (false, last)
    };
    let fresh: fn(&[u8]) -> bool = |r| !(r[1] == 0x01 && r[2] == 0x00);
    let battery: fn(&[u8]) -> bool = |r| r[0] == 0xFF && r[1] == 0x12 && r[2] == 0x05;
    let (ok, r) = exchange(&CONNECTION, fresh);
    let r = match (ok, r) {
        (true, Some(r)) => r,
        (false, Some(r)) if ps => r, // cabecalho nao documentado: depois de 10 leituras usa a ultima
        _ => return None,
    };
    let mut s = base(
        pid,
        match pid {
            0x173F => "HyperX Cloud Core Wireless",
            0x0A8E => "HyperX Cloud Stinger Core Wireless DTS",
            _ => "HyperX Cloud Stinger Core Wireless",
        },
    );
    s.connected = r[11] == 0x01;
    if !s.connected {
        return Some(s);
    }
    let (ok, r) = exchange(&BATTERY, battery);
    let Some(r) = r.filter(|_| ok) else { return Some(s) };
    let code = r[9];
    if !matches!(code, 0x03 | 0x05 | 0x06) {
        return Some(s);
    }
    let mv = u16::from_le_bytes([r[11], r[12]]) as i32;
    s.charging = code == 0x05;
    s.percent = if code == 0x06 { 100 } else { interpolate(mv, if code == 0x05 { &CHARGING_MV } else { &DISCHARGING_MV }, &PCT) };
    Some(s)
}

type Poll = fn(&HidDevice, u16) -> Option<Status>;
type Accept = fn(&DeviceInfo) -> bool;

const MODELS: &[(u16, &[u16], Accept, Poll, bool)] = &[
    (0x03F0, &[0x0FCC, 0x05B7, 0x0C9D], |c| c.output_len() == 62 && c.input_len() == 62, cloud3, false),
    (0x03F0, &[0x069F, 0x0995, 0x0795], |c| c.usage_page() >= 0xFF00 && c.output_len() >= 62 && c.input_len() >= 62, cloud3, false),
    (0x03F0, &[0x06BE, 0x02CC, 0x03C6], |c| c.output_len() == 64 && c.input_len() == 64, cloud3s, false),
    (0x03F0, &[0x0696, 0x018B, 0x0C8C], |c| c.usage_page() == 0xFF90 && c.usage() == 0x0303, cloud2, false), // 0C8C: Cloud Flight for PS
    (0x0951, &[0x1718], |c| c.output_len() == 62, cloud2_kingston, false),
    (0x0951, &[0x16EA, 0x16EB], |c| c.usage_page() == 0xFF13 && c.usage() == 1 && c.input_len() == 62 && c.output_len() == 62, cloud2_kingston, false), // Cloud Flight S
    (0x03F0, &[0x098D], |c| c.usage_page() >= 0xFF00 && c.output_len() >= 3, cloud_alpha, false),
    (0x03F0, &[0x08BE], |c| c.usage_page() == 0xFF13 && c.usage() == 0xFF00, cloud_alpha2, false),
    (0x03F0, &[0x028E, 0x048E], |c| c.usage_page() == 0xFF00 && c.usage() == 1 && c.input_len() >= 65 && c.output_len() >= 65, haste_original, false),
    // Cabo (0D97) antes do dongle: com os dois, o cabo vale.
    (0x03F0, &[0x0AB5, HASTE2_CABLE, HASTE2_DONGLE, 0x0DA0, 0x06BF], |c| c.usage_page() >= 0xFF00 && c.output_len() >= 2 && c.input_len() >= 8, haste_wireless, false),
    (0x0951, &[0x16E1], |c| c.usage_page() == 0xFF00 && c.output_len() >= 2 && c.input_len() >= 6, pulsefire_dart, false),
    (0x0951, &[0x16C4, 0x1723, 0x1749], |c| c.usage_page() >= 0xFF00 && c.output_len() >= 3, cloud_flight, false),
    (0x03F0, &[0x0E90], |c| c.usage_page() >= 0xFF00 && c.output_len() >= 3, cloud_flight, false),
    (0x03F0, &[0x0A93, 0x0A8E, 0x0B93], |c| c.usage_page() == 0xFF00 && c.usage() == 0x0001 && c.feature_len() >= 32, stinger_core, true),
    (0x0951, &[0x170B, 0x1713, 0x173F], |c| c.usage_page() == 0xFF00 && c.usage() == 0x0001 && c.feature_len() >= 32, stinger_core, true),
];

/// Cloud Stinger 2 Wireless (03F0:0D93): 06 FF BB <cmd> em FF90:0303; 01 -> [4] 1 = ligado,
/// 02 -> [7] %, 03 -> [4] 1 carregando / 2 cheio. O link primeiro, para nada ir ao headset desligado.
/// Com o mesmo ritmo do Barracuda X: relatos de headset mudo com consultas seguidas. (esdedev/nogenuity)
fn query_stinger2(d: &HidDevice) -> Option<Status> {
    let q = |cmd: u8| query(d, &[0x06, 0xFF, 0xBB, cmd], 1000, |r| r.len() >= 8 && r[0] == 0x06 && r[1] == 0xFF && r[2] == 0xBB && r[3] == cmd);
    let r = q(0x01)?;
    let mut s = base(0x0D93, "HyperX Cloud Stinger 2 Wireless");
    s.connected = r[4] == 0x01;
    if !s.connected {
        return Some(s);
    }
    if let Some(r) = q(0x02).filter(|r| r[7] <= 100) {
        s.percent = r[7] as i32;
        s.charging = q(0x03).is_some_and(|r| matches!(r[4], 1 | 2));
    }
    Some(s)
}

type Stinger2 = (bool, Option<std::collections::HashMap<std::ffi::CString, (super::razer_headset::Gate, Option<Status>)>>);
static STINGER2: std::sync::Mutex<Stinger2> = std::sync::Mutex::new((false, None));

fn poll_stinger2(ctx: &mut Ctx) {
    use std::time::Instant;
    let (vid, pid) = (0x03F0, 0x0D93);
    let mut g = STINGER2.lock().unwrap();
    let app_running = g.0;
    g.0 = true;
    let rxs = g.1.get_or_insert_with(Default::default);
    if ctx.is_claimed(vid, pid) || ctx.find(vid, pid, |_| true).is_empty() {
        rxs.clear();
        return;
    }
    ctx.claim(vid, pid); // o leitor generico nao mexe nele
    let colls = ctx.find(vid, pid, |c| c.usage_page() == 0xFF90 && c.usage() == 0x0303);
    rxs.retain(|k, _| colls.iter().any(|c| c.path() == k.as_c_str()));
    let Some(c) = colls.first() else { return };
    let (gate, last) = rxs.entry(c.path().to_owned()).or_default();
    let now = Instant::now();
    gate.seen(now, app_running);
    if !gate.may_query(now) {
        if let Some(mut s) = last.clone() {
            s.asleep |= gate.backing_off(now);
            ctx.add(s, vid, pid);
        }
        return;
    }
    gate.begin(now);
    match ctx.open(c).and_then(|d| query_stinger2(&d)) {
        Some(s) => {
            gate.succeeded();
            *last = Some(s.clone());
            ctx.add(s, vid, pid);
        }
        None => {
            gate.failed(now);
            if let Some(mut s) = last.clone() {
                s.asleep = true;
                ctx.add(s, vid, pid);
            }
        }
    }
}

pub fn poll(ctx: &mut Ctx) {
    poll_stinger2(ctx);
    for &(vid, pids, accept, poll, feature) in MODELS {
        for &pid in pids {
            if ctx.is_claimed(vid, pid) {
                continue;
            }
            for c in ctx.find(vid, pid, accept) {
                let dev = if feature { ctx.open(&c).or_else(|| ctx.open_feature_only(&c)) } else { ctx.open(&c) };
                if let Some(s) = dev.and_then(|d| poll(&d, pid)) {
                    ctx.add(s, vid, pid);
                    if vid == 0x03F0 && pid == HASTE2_CABLE {
                        ctx.claim(0x03F0, HASTE2_DONGLE); // o dongle so listaria o mesmo mouse de novo
                    }
                    break;
                }
            }
        }
    }
}
