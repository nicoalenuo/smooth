//! Wi-Fi, Bluetooth and the devices on it.
use super::*;
impl App {
    /// Tell the network what to do. What is shown is changed by whoever asks, without waiting for an answer.
    fn network(&mut self, c: net::Cmd) {
        let _ = self.to.net.send(c);
        self.dirty |= topic::NET;
    }
    pub(super) fn switch_wifi(&mut self, on: bool) {
        self.st.net.wifi = Some(on);
        self.network(net::Cmd::WifiPower(on));
    }
    pub(super) fn switch_bluetooth(&mut self, on: bool) {
        self.st.net.bluetooth = Some(on);
        self.network(net::Cmd::BluetoothPower(on));
    }
    /// Afterwards only what was on before comes back.
    pub(super) fn airplane(&mut self, on: bool) {
        let (has_wifi, has_bluetooth) = (self.st.net.wifi.is_some(), self.st.net.bluetooth.is_some());
        let (wifi, bluetooth) = if on {
            self.st.grounded = (self.st.net.wifi, self.st.net.bluetooth);
            (false, false)
        } else {
            let (w, b) = std::mem::take(&mut self.st.grounded);
            (w.unwrap_or(true), b.unwrap_or(true))
        };
        if has_wifi {
            self.switch_wifi(wifi);
        }
        if has_bluetooth {
            self.switch_bluetooth(bluetooth);
        }
    }
    pub(super) fn link_device(&mut self, id: windows::core::GUID, on: bool) {
        self.network(net::Cmd::Link(id, on));
    }
    /// `ask`: it needs a password that Windows does not know.
    pub(super) fn connect(&mut self, ssid: String, ask: bool) {
        if ask {
            self.st.drafts.insert(Field::WifiPassword, TextBox::default());
            self.st.wifi_ask = Some(ssid);
            self.set_field(Some(Field::WifiPassword));
            self.dirty |= topic::VIEW;
        } else {
            self.st.wifi_ask = None;
            self.network(net::Cmd::Connect(ssid, None));
        }
    }
    pub(super) fn disconnect(&mut self) {
        self.network(net::Cmd::Disconnect);
    }
    pub(super) fn forget_network(&mut self, profile: String) {
        self.network(net::Cmd::Forget(profile));
    }
    pub(super) fn ring_phone(&mut self, on: bool) {
        let _ = self.to.phone.send(phone::Cmd::Ring(on));
        self.phone_rings(on);
    }
    pub(super) fn phone_rings(&mut self, on: bool) {
        self.st.phone_rings = on;
        self.dirty |= topic::NET;
    }
    /// The phone has said how full its battery is, or it is gone.
    pub(super) fn phone_battery(&mut self, name: String, level: Option<(u8, bool)>) {
        let mut n = self.st.net.clone();
        for d in n.devices.iter_mut().filter(|d| d.name == name) {
            // Until Windows says otherwise.
            (d.connected, d.battery, d.charging) = (level.is_some(), level.map(|l| l.0), level.is_some_and(|l| l.1));
        }
        self.st.phone_rings &= level.is_some();
        self.st.phone = level.map(|b| (name, b));
        self.net_heard(n);
    }
    pub(super) fn net_heard(&mut self, mut n: net::Net) {
        if let Some((name, level)) = &self.st.phone {
            n.devices.iter_mut().filter(|d| d.name == *name).for_each(|d| (d.connected, d.battery, d.charging) = (true, Some(level.0), level.1));
        }
        self.net_changes(&n);
        if self.st.net.bluetooth != n.bluetooth {
            self.batteries_at = None;
        }
        if self.st.net != n {
            self.st.net = n;
            self.dirty |= topic::NET;
        }
    }
}
