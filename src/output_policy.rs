#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Output {
    Usb,
    Ble,
}

pub const fn output_for_vbus(vbus: bool) -> Output {
    if vbus { Output::Usb } else { Output::Ble }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OutputSwitch {
    output: Output,
    release_usb: bool,
    release_ble: bool,
}

impl OutputSwitch {
    pub const fn new(vbus: bool) -> Self {
        Self {
            output: output_for_vbus(vbus),
            release_usb: false,
            release_ble: false,
        }
    }

    pub const fn output(&self) -> Output {
        self.output
    }

    pub const fn set_vbus(&mut self, vbus: bool) -> bool {
        let next = output_for_vbus(vbus);
        if next as u8 == self.output as u8 {
            return false;
        }
        match self.output {
            Output::Usb => self.release_usb = true,
            Output::Ble => self.release_ble = true,
        }
        self.output = next;
        true
    }

    pub const fn take_release(&mut self, output: Output) -> bool {
        let flag = match output {
            Output::Usb => &mut self.release_usb,
            Output::Ble => &mut self.release_ble,
        };
        let pending = *flag;
        *flag = false;
        pending
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vbus_selects_usb_and_no_vbus_selects_ble() {
        assert_eq!(output_for_vbus(true), Output::Usb);
        assert_eq!(output_for_vbus(false), Output::Ble);
        assert_eq!(OutputSwitch::new(true).output(), Output::Usb);
        assert_eq!(OutputSwitch::new(false).output(), Output::Ble);
    }

    #[test]
    fn switching_releases_only_the_previous_output_once() {
        let mut switch = OutputSwitch::new(true);
        assert!(!switch.set_vbus(true));
        assert!(!switch.take_release(Output::Usb));
        assert!(switch.set_vbus(false));
        assert_eq!(switch.output(), Output::Ble);
        assert!(!switch.take_release(Output::Ble));
        assert!(switch.take_release(Output::Usb));
        assert!(!switch.take_release(Output::Usb));
        assert!(switch.set_vbus(true));
        assert!(switch.take_release(Output::Ble));
        assert!(!switch.take_release(Output::Usb));
    }

    #[test]
    fn rapid_bounce_keeps_both_releases_pending() {
        let mut switch = OutputSwitch::new(false);
        switch.set_vbus(true);
        switch.set_vbus(false);
        assert!(switch.take_release(Output::Ble));
        assert!(switch.take_release(Output::Usb));
    }
}
