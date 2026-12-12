//! Source-independent device model, and the tracker that merges scans over time.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

/// Also the display order on the taskbar.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Kind {
    Headset,
    Earbuds,
    Mouse,
    Keyboard,
    Gamepad,
    #[allow(dead_code)] // usado pelo leitor do Phone Link (em breve)
    Phone,
    Other,
}

impl Kind {
    pub fn from_name(name: &str) -> Kind {
        let n = name.to_ascii_lowercase();
        if ["headset", "headphone", "airpods max"].iter().any(|k| n.contains(k)) {
            Kind::Headset
        } else if ["earbud", "buds", "airpods", "earphone", "in-ear", "liberty", "space a40", "pixel buds", "wf-"].iter().any(|k| n.contains(k)) {
            Kind::Earbuds
        } else if ["mouse", "mice", "trackball", "superlight"].iter().any(|k| n.contains(k)) {
            Kind::Mouse
        } else if n.contains("keyboard") || n.contains("keys") || n.ends_with(" kb") {
            Kind::Keyboard
        } else if ["controller", "gamepad", "xbox", "dualsense", "dualshock", "joy-con"].iter().any(|k| n.contains(k)) {
            Kind::Gamepad
        } else if ["arctis", "cloud", "void", "virtuoso", "blackshark", "barracuda", "quantum", "inzone"]
            .iter()
            .any(|k| n.contains(k))
        {
            Kind::Headset
        } else {
            Kind::Other
        }
    }
}

/// What a source saw for one device during one scan.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum State {
    Battery { percent: u8, charging: bool },
    /// Charging, but the device doesn't report a level while the cable is in.
    ChargingNoLevel,
    /// Known to exist but didn't answer (asleep, or off; often indistinguishable).
    Unreachable,
    /// Definitely not connected (e.g. headset off while its dongle is plugged).
    Off,
}

#[derive(Clone, Debug)]
pub struct Observation {
    /// Stable per device across scans, e.g. "logi:c539:2:01" or "ble:f4ee25fbba46".
    pub id: String,
    /// None when the source can't identify the device right now (only updates known devices).
    pub name: Option<String>,
    pub kind: Option<Kind>,
    pub state: State,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Status {
    Battery { percent: u8, charging: bool },
    /// No cabo, mas o aparelho nao informa a porcentagem (ex.: AULA F75).
    ChargingNoLevel,
    NotConnected,
}

impl std::fmt::Display for Status {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Status::Battery { percent, charging } => {
                write!(f, "{percent}%")?;
                if *charging {
                    write!(f, " (carregando)")?;
                }
                Ok(())
            }
            Status::ChargingNoLevel => write!(f, "carregando"),
            Status::NotConnected => write!(f, "desconectado"),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Reading {
    pub id: String,
    pub name: String,
    pub kind: Kind,
    pub status: Status,
}

/// Remembers every device seen this session, so a device that disappears shows as
/// "not connected" and a sleeping one keeps its last battery reading.
#[derive(Default)]
pub struct Tracker {
    known: Vec<Reading>,
    /// Ultima porcentagem lida sem carregador, por nome (o nome, nao a chave: um aparelho que passa
    /// do receptor para o cabo muda de chave), e quando.
    idle_pct: HashMap<String, (u8, Instant)>,
    /// Leituras seguidas em que o aparelho nao apareceu.
    misses: HashMap<String, u8>,
}

/// Quanto tempo a leitura de antes do carregador ainda vale.
const IDLE_PCT_MAX_AGE: Duration = Duration::from_secs(12 * 3600);

impl Tracker {
    /// Alguns aparelhos recomecam a estimativa quando o cabo entra (um G502 X mostra ~50% e so depois
    /// chega aos 70 e tantos reais). Bateria nao cai carregando: ate a leitura alcancar, vale a ultima
    /// porcentagem de antes do carregador. (krisgfx9 ebdccd3)
    fn smooth_charging(&mut self, name: Option<&str>, percent: u8, charging: bool) -> u8 {
        let Some(name) = name.filter(|n| !n.is_empty() && !n.to_lowercase().contains("wireless device")) else { return percent };
        if !charging {
            self.idle_pct.insert(name.to_string(), (percent, Instant::now()));
            return percent;
        }
        match self.idle_pct.get(name) {
            Some(&(before, at)) if at.elapsed() <= IDLE_PCT_MAX_AGE => {
                if percent < before {
                    before
                } else {
                    self.idle_pct.remove(name); // alcancou: volta a valer a leitura do aparelho
                    percent
                }
            }
            _ => percent,
        }
    }

    pub fn update(&mut self, observations: Vec<Observation>) -> Vec<Reading> {
        let mut seen = HashSet::new();
        for o in observations {
            seen.insert(o.id.clone());
            let pos = self.known.iter().position(|r| r.id == o.id);
            let status = match (o.state, pos.map(|p| self.known[p].status)) {
                (State::Battery { percent, charging }, _) => {
                    let name = o.name.clone().or_else(|| pos.map(|p| self.known[p].name.clone()));
                    let percent = self.smooth_charging(name.as_deref(), percent, charging);
                    Status::Battery { percent, charging }
                }
                // Carregando sem informar o nivel (AULA no cabo, por exemplo): o nivel fica onde estava
                // e ganha a marca de carregando. (krisgfx9 96fb0da)
                (State::ChargingNoLevel, Some(Status::Battery { percent, .. })) => Status::Battery { percent, charging: true },
                (State::ChargingNoLevel, _) => Status::ChargingNoLevel,
                // Sem resposta (dormindo, em geral): a bateria nao muda nesse meio tempo,
                // entao mantem a ultima leitura como esta.
                (State::Unreachable, Some(prev @ (Status::Battery { .. } | Status::ChargingNoLevel))) => prev,
                (State::Unreachable | State::Off, _) => Status::NotConnected,
            };
            match pos {
                Some(p) => {
                    let r = &mut self.known[p];
                    r.status = status;
                    if let Some(name) = o.name {
                        r.name = name;
                    }
                    if let Some(kind) = o.kind {
                        r.kind = kind;
                    }
                }
                None => {
                    let Some(name) = o.name else { continue };
                    let kind = o.kind.unwrap_or_else(|| Kind::from_name(&name));
                    self.known.push(Reading { id: o.id, name, kind, status });
                }
            }
        }
        // Uma leitura perdida nao derruba o aparelho: so a segunda seguida. (krisgfx9 9f5344f)
        for r in &mut self.known {
            if seen.contains(&r.id) {
                self.misses.remove(&r.id);
            } else {
                let n = self.misses.entry(r.id.clone()).or_insert(0);
                *n = n.saturating_add(1);
                if *n >= 2 {
                    r.status = Status::NotConnected;
                }
            }
        }
        self.known.sort_by(|a, b| a.kind.cmp(&b.kind).then_with(|| a.name.cmp(&b.name)));
        self.known.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn obs(state: State) -> Observation {
        Observation { id: "x".into(), name: Some("Mouse".into()), kind: Some(Kind::Mouse), state }
    }

    #[test]
    fn kind_from_name() {
        assert_eq!(Kind::from_name("Renan's AirPods"), Kind::Earbuds);
        assert_eq!(Kind::from_name("AirPods Max"), Kind::Headset);
        assert_eq!(Kind::from_name("Galaxy Buds2 Pro"), Kind::Earbuds);
        assert_eq!(Kind::from_name("PRO X Wireless Gaming Headset"), Kind::Headset);
        assert_eq!(Kind::from_name("MX Master 3S Mouse"), Kind::Mouse);
    }

    #[test]
    fn sleeping_device_keeps_last_reading() {
        let mut t = Tracker::default();
        t.update(vec![obs(State::Battery { percent: 80, charging: false })]);
        let r = t.update(vec![obs(State::Unreachable)]);
        assert_eq!(r[0].status, Status::Battery { percent: 80, charging: false });
    }

    #[test]
    fn vanished_device_is_not_connected() {
        let mut t = Tracker::default();
        t.update(vec![obs(State::Battery { percent: 80, charging: false })]);
        assert_eq!(t.update(vec![])[0].status, Status::Battery { percent: 80, charging: false });
        assert_eq!(t.update(vec![])[0].status, Status::NotConnected);
    }

    #[test]
    fn unknown_unreachable_device_is_ignored() {
        let mut t = Tracker::default();
        let mut o = obs(State::Unreachable);
        o.name = None;
        assert!(t.update(vec![o]).is_empty());
    }

    #[test]
    fn charging_keeps_the_level_from_before_the_cable() {
        let mut t = Tracker::default();
        t.update(vec![obs(State::Battery { percent: 72, charging: false })]);
        // O aparelho recomeca a estimativa ao carregar: vale a leitura de antes.
        let r = t.update(vec![obs(State::Battery { percent: 50, charging: true })]);
        assert_eq!(r[0].status, Status::Battery { percent: 72, charging: true });
        let r = t.update(vec![obs(State::Battery { percent: 75, charging: true })]);
        assert_eq!(r[0].status, Status::Battery { percent: 75, charging: true });
        // Sem nivel no cabo: o ultimo nivel com a marca de carregando.
        let r = t.update(vec![obs(State::ChargingNoLevel)]);
        assert_eq!(r[0].status, Status::Battery { percent: 75, charging: true });
    }
}
