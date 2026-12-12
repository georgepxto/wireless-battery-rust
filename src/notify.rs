//! Avisos de bateria baixa (notificacoes do Windows).
//! Apps sem pacote podem mostrar toasts depois de registrar o AppUserModelID em
//! HKCU\Software\Classes\AppUserModelId\<id>. Baseado em renanleonel/windows-taskbar-battery (MIT).

use crate::device::{Reading, Status};
use crate::render::LOW_BATTERY;
use crate::settings;
use std::collections::{HashMap, HashSet};
use windows::core::HSTRING;
use windows::Data::Xml::Dom::XmlDocument;
use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};

pub const APP_ID: &str = "WirelessBattery";
/// Avisos em degraus: 20%, 10% e 5%, um de cada. (krisgfx9 48d0d92)
const TIERS: [u8; 3] = [LOW_BATTERY, 10, 5];
/// Rearma os avisos so depois de subir acima disto (evita repetir perto do limite).
const REARM_ABOVE: u8 = LOW_BATTERY + 5;
/// Aviso opcional de carga em 80%, para quem poupa a bateria. (krisgfx9 accfd18)
const CHARGE_LIMIT: u8 = 80;
const CHARGE_REARM: u8 = CHARGE_LIMIT - 5;

#[derive(Default)]
pub struct LowBatteryAlerts {
    /// Menor degrau ja avisado por dispositivo.
    alerted: HashMap<String, u8>,
    charged: HashSet<String>,
}

impl LowBatteryAlerts {
    pub fn check(&mut self, readings: &[Reading]) {
        for r in readings {
            for (title, body) in self.events(r, settings::alerts_enabled(), settings::charge_alert_enabled()) {
                if let Err(e) = show(&title, &body) {
                    if cfg!(debug_assertions) {
                        eprintln!("[notify] {e}");
                    }
                }
            }
        }
    }

    /// Avisos que esta leitura dispara (separado para dar para testar sem o Windows).
    fn events(&mut self, r: &Reading, low_on: bool, charge_on: bool) -> Vec<(String, String)> {
        let mut out = Vec::new();
        let (percent, charging) = match r.status {
            Status::Battery { percent, charging } => (percent, charging),
            Status::ChargingNoLevel => {
                self.alerted.remove(&r.id);
                return out;
            }
            Status::NotConnected => return out,
        };

        if charging || percent > REARM_ABOVE {
            self.alerted.remove(&r.id);
        } else if let Some(&tier) = TIERS.iter().rev().find(|&&t| percent <= t) {
            let prev = self.alerted.get(&r.id).copied().unwrap_or(u8::MAX);
            if tier < prev {
                self.alerted.insert(r.id.clone(), tier);
                if low_on {
                    let title = if tier <= 5 { "Bateria quase no fim" } else { "Bateria baixa" };
                    out.push((title.to_string(), format!("{} está com {percent}%. Hora de carregar.", r.name)));
                }
            }
        }

        if !charging || percent < CHARGE_REARM {
            self.charged.remove(&r.id);
        } else if percent >= CHARGE_LIMIT && self.charged.insert(r.id.clone()) && charge_on {
            out.push(("Carga em 80%".to_string(), format!("{} chegou a {percent}%. Já pode tirar do carregador.", r.name)));
        }
        out
    }
}

pub fn show(title: &str, body: &str) -> windows::core::Result<()> {
    let xml = format!(
        "<toast><visual><binding template=\"ToastGeneric\"><text>{}</text><text>{}</text></binding></visual></toast>",
        escape(title),
        escape(body)
    );
    let doc = XmlDocument::new()?;
    doc.LoadXml(&HSTRING::from(xml))?;
    let toast = ToastNotification::CreateToastNotification(&doc)?;
    ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(APP_ID))?.Show(&toast)
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::Kind;

    fn r(percent: u8, charging: bool) -> Reading {
        Reading { id: "m".into(), name: "Mouse".into(), kind: Kind::Mouse, status: Status::Battery { percent, charging } }
    }

    #[test]
    fn low_battery_alerts_fire_once_per_tier() {
        let mut a = LowBatteryAlerts::default();
        let n = |a: &mut LowBatteryAlerts, p| a.events(&r(p, false), true, false).len();
        assert_eq!(n(&mut a, 30), 0);
        assert_eq!(n(&mut a, 20), 1);
        assert_eq!(n(&mut a, 18), 0);
        assert_eq!(n(&mut a, 10), 1);
        assert_eq!(n(&mut a, 9), 0);
        // Pulou direto para 4%: um aviso so.
        assert_eq!(n(&mut a, 4), 1);
        assert_eq!(n(&mut a, 3), 0);
        // Carregou e voltou a cair: avisa de novo.
        a.events(&r(60, true), true, false);
        assert_eq!(n(&mut a, 19), 1);
    }

    #[test]
    fn charge_limit_alert_only_when_enabled_and_once() {
        let mut a = LowBatteryAlerts::default();
        assert_eq!(a.events(&r(80, true), true, true).len(), 1);
        assert_eq!(a.events(&r(85, true), true, true).len(), 0);
        a.events(&r(84, false), true, true);
        assert_eq!(a.events(&r(81, true), true, true).len(), 1);
        let mut off = LowBatteryAlerts::default();
        assert_eq!(off.events(&r(90, true), true, false).len(), 0);
    }
}
