//! ROCCAT (VID 1E7D): Kone XP Air, Kone Pro Air e o headset Syn Max Air.
//! Portado de krisgfx9/Wireless-Device-Battery-Monitor (GPL-3.0), roccat.cpp.
//!
//! Kone XP Air (cabo 2CB2, dongle 2CB6): feature report 06 de 30 bytes em FF03:FF00 (interface 2),
//! pedido 06 <alvo> <cmd> 07 00; resposta da bateria (cmd 44, status 08): byte 6 = 0 no cabo /
//! carregando, 1 no 2.4 GHz; byte 7 = nivel. O dongle so responde depois da checagem de link do
//! Swarm (alvo 0, cmd 0, op 04 e 05). Fonte: konexp docs/PROTOCOL-XP-AIR.md.
//! Kone Pro Air (dongle 2C8E, cabo 2C92): 90 0A; resposta 90 0A 04 00 00 nivel (eruption, OpenMouse).
//! Syn Max Air (3A3F): FF00:0001, pedido 8A 07 06 01, resposta 8A 83 06 02 LL 00 mV(LE) .. CC,
//! nivel pela curva de tensao medida pelo krisgfx9; carregando (CC = 01) so mostra "carregando".

use super::{hex4, sleep_ms, Ctx, Deadline, Status};
use crate::device::Kind;
use crate::hid::HidDevice;

const VID: u16 = 0x1E7D;
const SYN_MAX_AIR: u16 = 0x3A3F;

const DISCHARGE: [(i32, i32); 20] = [
    (4080, 100), (4040, 97), (4000, 92), (3960, 86), (3920, 78), (3900, 74), (3880, 70), (3840, 66), (3820, 63), (3800, 60),
    (3780, 53), (3760, 45), (3740, 34), (3720, 26), (3700, 20), (3680, 15), (3660, 11), (3640, 7), (3600, 3), (3500, 0),
];

pub fn syn_percent(mv: i32) -> i32 {
    let mvs: Vec<i32> = DISCHARGE.iter().map(|p| p.0).collect();
    let pcts: Vec<i32> = DISCHARGE.iter().map(|p| p.1).collect();
    super::interpolate(mv, &mvs, &pcts)
}

/// A mesma chave do cabo e do dongle vira uma entrada so; `prefer` decide se a nova substitui.
fn add_or_merge(ctx: &mut Ctx, s: Status, pid: u16, prefer: bool) {
    if let Some(i) = ctx.out.iter().position(|o| o.id == s.key) {
        if prefer {
            ctx.out[i] = s.into_observation();
        }
        ctx.claim(VID, pid);
    } else {
        ctx.add(s, VID, pid);
    }
}

fn poll_kone_pro_air(ctx: &mut Ctx) {
    for (pid, page, iface, cable) in [(0x2C8E, 0xFF00, -1, false), (0x2C92, 0xFF13, 1, true)] {
        if ctx.is_claimed(VID, pid) {
            continue;
        }
        let colls = ctx.find(VID, pid, |c| c.usage_page() == page && (iface < 0 || c.interface_number() == iface) && c.input_len() == 65 && c.output_len() == 65);
        let Some(d) = colls.first().and_then(|c| ctx.open(c)) else { continue };
        let mut s = Status::new("roccat:kone-pro-air", "ROCCAT Kone Pro Air", Kind::Mouse);
        s.connected = false;
        d.flush();
        if d.write(&[0x00, 0x90, 0x0A]).is_ok() {
            let got = super::read_until(&d, 600, |r| (r.len() >= 6 && r[0] == 0x90 && r[1] == 0x0A && r[2] == 0x04 && (1..=100).contains(&r[5])).then_some(r[5]));
            if let Some(p) = got {
                s.percent = p as i32;
                s.connected = true;
                s.charging = cable;
            }
        }
        if !s.connected && cable {
            continue;
        }
        let prefer = s.connected;
        add_or_merge(ctx, s, pid, prefer);
    }
}

fn xp_read(d: &HidDevice, target: u8, cmd: u8, op: u8) -> Option<Vec<u8>> {
    let mut req = [0u8; 30];
    req[0] = 0x06;
    req[1] = target;
    req[2] = cmd;
    req[3] = op;
    d.flush();
    d.send_feature_report(&req).ok()?;
    sleep_ms(90);
    d.get_feature(0x06).filter(|r| r.len() >= 5 && r[0] == 0x06)
}

/// Metade de leitura da abertura do Swarm: op 04 e 05 ate o status sair de 00.
fn xp_link(d: &HidDevice) -> bool {
    let mut linked = false;
    for op in [0x04, 0x05] {
        let mut reply = None;
        for _ in 0..20 {
            let r = match xp_read(d, 0, 0x00, op) {
                Some(r) => r,
                None => return false,
            };
            if r[3] != 0 {
                reply = Some(r);
                break;
            }
            sleep_ms(50);
        }
        let Some(r) = reply.filter(|r| r[3] == 0x08) else { return false };
        if op == 0x05 {
            linked = r.len() > 13 && r[13] == 0x01;
        }
    }
    linked
}

pub fn parse_xp_battery(r: &[u8]) -> Option<(u8, bool)> {
    if r.len() < 8 || r[0] != 0x06 || r[2] != 0x44 || r[3] != 0x08 || r[6] > 1 || r[7] > 100 {
        return None;
    }
    Some((r[7], r[6] == 0))
}

fn poll_kone_xp_air(ctx: &mut Ctx) {
    for (pid, target, cable) in [(0x2CB2, 0u8, true), (0x2CB6, 1u8, false)] {
        if ctx.is_claimed(VID, pid) {
            continue;
        }
        let colls = ctx.find(VID, pid, |c| c.interface_number() == 2 && c.usage_page() == 0xFF03 && c.usage() == 0xFF00 && c.feature_len() == 30);
        let Some(c) = colls.first() else { continue };
        let Some(d) = ctx.open(c).or_else(|| ctx.open_feature_only(c)) else { continue };
        if !cable && !xp_link(&d) {
            continue;
        }
        let Some((p, chg)) = xp_read(&d, target, 0x44, 0x07).and_then(|r| parse_xp_battery(&r)) else { continue };
        let mut s = Status::new("roccat:kone-xp-air", "ROCCAT Kone XP Air", Kind::Mouse);
        s.percent = p as i32;
        s.charging = chg || cable;
        add_or_merge(ctx, s, pid, cable);
    }
}

pub fn poll(ctx: &mut Ctx) {
    poll_kone_pro_air(ctx);
    poll_kone_xp_air(ctx);
    if ctx.is_claimed(VID, SYN_MAX_AIR) {
        return;
    }
    let colls = ctx.find(VID, SYN_MAX_AIR, |c| c.usage_page() == 0xFF00 && c.usage() == 1 && c.input_len() >= 64 && c.output_len() >= 64);
    let Some(c) = colls.first() else { return };
    let mut s = Status::new(format!("roccat:{}", hex4(SYN_MAX_AIR)), "ROCCAT Syn Max Air", Kind::Headset);
    let reply = ctx.open(c).and_then(|d| {
        d.flush();
        d.write(&[0x00, 0x8A, 0x07, 0x06, 0x01]).ok()?;
        let end = Deadline::in_ms(1500);
        while !end.expired() {
            let r = d.read(end.left().max(1))?;
            if r.first() == Some(&0x8A) {
                return Some(r);
            }
        }
        None
    });
    match reply.filter(|r| r.len() >= 10 && r[1] == 0x83 && r[2] == 0x06) {
        Some(r) => {
            let mv = i32::from(u16::from_le_bytes([r[6], r[7]]));
            s.charging = r.len() > 10 && r[10] == 0x01;
            if !s.charging {
                s.percent = syn_percent(mv);
            }
        }
        None => s.connected = false, // headset desligado ou dormindo
    }
    ctx.add(s, VID, SYN_MAX_AIR);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn syn_curve_and_xp_reply() {
        assert_eq!(syn_percent(4100), 100);
        assert_eq!(syn_percent(3920), 78);
        assert_eq!(syn_percent(3910), 76);
        assert_eq!(syn_percent(3400), 0);
        let mut r = vec![0x06, 0x01, 0x44, 0x08, 0x03, 0x01, 0x01, 60];
        assert_eq!(parse_xp_battery(&r), Some((60, false)));
        r[6] = 0;
        assert_eq!(parse_xp_battery(&r), Some((60, true)));
        r[3] = 0x00;
        assert_eq!(parse_xp_battery(&r), None);
    }
}
