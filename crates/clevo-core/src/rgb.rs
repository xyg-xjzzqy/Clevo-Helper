use crate::constants::{self, app_settings, rgb};
use crate::models::{KeyboardLightingState, KeyboardZone, RgbColor, RgbEffectMode};
use crate::native::DchuTransport;
use std::sync::{Arc, Mutex};

pub struct KeyboardRgbService {
    native: Arc<dyn DchuTransport>,
    state: Mutex<RgbInner>,
}

struct RgbInner {
    effect: RgbEffectMode,
    speed: u8,
    brightness: u8,
    last_non_zero_brightness: u8,
    is_powered: bool,
    sleep_timeout_seconds: i32,
    left: RgbColor,
    mid: RgbColor,
    right: RgbColor,
}

impl KeyboardRgbService {
    pub fn new(native: Arc<dyn DchuTransport>) -> Self {
        let mut inner = RgbInner {
            effect: RgbEffectMode::Static,
            speed: 5,
            brightness: 4,
            last_non_zero_brightness: 4,
            is_powered: true,
            sleep_timeout_seconds: 30,
            left: RgbColor::BLUE,
            mid: RgbColor::BLUE,
            right: RgbColor::BLUE,
        };

        if let Some(d) = native.try_read_settings(app_settings::KB_EFFECT, 1) {
            if let Some(m) = RgbEffectMode::from_byte(d[0]) {
                inner.effect = m;
            }
        }
        if let Some(d) = native.try_read_settings(app_settings::KB_SPEED, 1) {
            inner.speed = d[0].clamp(1, 10);
        }
        if let Some(d) = native.try_read_settings(app_settings::KB_BRIGHTNESS, 1) {
            inner.brightness = d[0].min(4);
            if inner.brightness > 0 {
                inner.last_non_zero_brightness = inner.brightness;
            }
        }
        if let Some(d) = native.try_read_settings(app_settings::KB_POWER_STATUS, 1) {
            inner.is_powered = d[0] != 0;
        }
        if let Some(d) = native.try_read_settings(app_settings::KB_LEFT_COLOR, 3) {
            inner.left = RgbColor::new(d[0], d[1], d[2]);
        }
        if let Some(d) = native.try_read_settings(app_settings::KB_MID_COLOR, 3) {
            inner.mid = RgbColor::new(d[0], d[1], d[2]);
        }
        if let Some(d) = native.try_read_settings(app_settings::KB_RIGHT_COLOR, 3) {
            inner.right = RgbColor::new(d[0], d[1], d[2]);
        }

        Self {
            native,
            state: Mutex::new(inner),
        }
    }

    pub fn get_state(&self) -> KeyboardLightingState {
        let s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        KeyboardLightingState {
            brightness: s.brightness,
            is_powered: s.is_powered,
            mode: s.effect,
            speed: s.speed,
            sleep_timeout_seconds: s.sleep_timeout_seconds,
            left_color: s.left,
            middle_color: s.mid,
            right_color: s.right,
        }
    }

    pub fn set_color(&self, color: RgbColor, zone: KeyboardZone) {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        match zone {
            KeyboardZone::All => {
                self.send_zone_color(KeyboardZone::Left, color);
                self.send_zone_color(KeyboardZone::Mid, color);
                self.send_zone_color(KeyboardZone::Right, color);
                s.left = color;
                s.mid = color;
                s.right = color;
                self.write_color(app_settings::KB_ALL_COLOR, color);
                self.write_color(app_settings::KB_LEFT_COLOR, color);
                self.write_color(app_settings::KB_MID_COLOR, color);
                self.write_color(app_settings::KB_RIGHT_COLOR, color);
            }
            KeyboardZone::Left => {
                self.send_zone_color(KeyboardZone::Left, color);
                s.left = color;
                self.write_color(app_settings::KB_LEFT_COLOR, color);
            }
            KeyboardZone::Mid => {
                self.send_zone_color(KeyboardZone::Mid, color);
                s.mid = color;
                self.write_color(app_settings::KB_MID_COLOR, color);
            }
            KeyboardZone::Right => {
                self.send_zone_color(KeyboardZone::Right, color);
                s.right = color;
                self.write_color(app_settings::KB_RIGHT_COLOR, color);
            }
            other => {
                self.send_zone_color(other, color);
            }
        }
    }

    pub fn send_live_colors(&self, left: RgbColor, mid: RgbColor, right: RgbColor) {
        let _s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        self.send_zone_color(KeyboardZone::Left, left);
        self.send_zone_color(KeyboardZone::Mid, mid);
        self.send_zone_color(KeyboardZone::Right, right);
    }

    pub fn set_effect(&self, mode: RgbEffectMode, speed: u8) {
        let clamped_speed = speed.clamp(1, 10);
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        s.effect = mode;
        s.speed = clamped_speed;

        self.native
            .try_write_settings(app_settings::KB_EFFECT, &[mode as u8]);
        self.native
            .try_write_settings(app_settings::KB_SPEED, &[clamped_speed]);

        if mode == RgbEffectMode::Static {
            self.native
                .try_write_settings(app_settings::KB_STATIC_STATUS, &[1]);
            self.send_zone_color(KeyboardZone::Left, s.left);
            self.send_zone_color(KeyboardZone::Mid, s.mid);
            self.send_zone_color(KeyboardZone::Right, s.right);
        } else {
            self.native
                .try_write_settings(app_settings::KB_STATIC_STATUS, &[0]);
            let base_packet = match mode {
                RgbEffectMode::Random => rgb::EFFECT_RANDOM,
                RgbEffectMode::Breath => rgb::EFFECT_BREATH,
                RgbEffectMode::Cycle => rgb::EFFECT_CYCLE,
                RgbEffectMode::Wave => rgb::EFFECT_WAVE,
                RgbEffectMode::Dance => rgb::EFFECT_DANCE,
                RgbEffectMode::Tempo => rgb::EFFECT_TEMPO,
                RgbEffectMode::Flash => rgb::EFFECT_FLASH,
                RgbEffectMode::Static => 0,
            };
            let packet = base_packet | u32::from(clamped_speed);
            self.send_kb_packet(packet);
        }
    }

    pub fn set_brightness(&self, level: u8) {
        let clamped = level.min(4);
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        s.brightness = clamped;
        if clamped > 0 {
            s.last_non_zero_brightness = clamped;
            s.is_powered = true;
            self.native
                .try_write_settings(app_settings::KB_POWER_STATUS, &[1]);
        }
        self.native
            .try_write_settings(app_settings::KB_BRIGHTNESS, &[clamped]);
        let step_val = rgb::BRIGHTNESS_STEPS[clamped as usize];
        self.send_kb_packet(rgb::BRIGHTNESS_PREFIX | u32::from(step_val));
    }

    pub fn set_power(&self, on: bool) {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        s.is_powered = on;
        self.native
            .try_write_settings(app_settings::KB_POWER_STATUS, &[u8::from(on)]);

        if on {
            self.send_power_on_sequence(&mut s);
        } else {
            self.send_power_off_sequence();
        }
    }

    /// Temporarily blanks or restores keyboard LEDs for idle sleep without altering saved power state.
    pub fn set_sleep_active(&self, sleeping: bool) {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if sleeping {
            self.send_power_off_sequence();
        } else if s.is_powered {
            self.send_power_on_sequence(&mut s);
        }
    }

    fn send_power_off_sequence(&self) {
        // Matches CC30 RGBKB.SetLedOnOff(): send brightness 0 (0xF400_0000) before master off (0xE000_0007).
        self.send_kb_packet(rgb::BRIGHTNESS_PREFIX);
        self.send_kb_packet(rgb::MASTER_POWER_PREFIX | rgb::MASTER_POWER_SUBFLAG);
    }

    fn send_power_on_sequence(&self, s: &mut RgbInner) {
        let mask = rgb::MASTER_POWER_PREFIX
            | rgb::MASTER_POWER_SUBFLAG
            | (1 << rgb::MASTER_POWER_BIT_ENABLE)
            | (1 << rgb::MASTER_POWER_BIT_LOGO)
            | (1 << rgb::MASTER_POWER_BIT_LIGHTBAR)
            | (1 << rgb::MASTER_POWER_BIT_LEFT)
            | (1 << rgb::MASTER_POWER_BIT_MID)
            | (1 << rgb::MASTER_POWER_BIT_RIGHT);
        self.send_kb_packet(mask);

        if s.brightness == 0 {
            s.brightness = s.last_non_zero_brightness.max(1);
        }
        let step_val = rgb::BRIGHTNESS_STEPS[s.brightness as usize];
        self.send_kb_packet(rgb::BRIGHTNESS_PREFIX | u32::from(step_val));
        self.send_zone_color(KeyboardZone::Left, s.left);
        self.send_zone_color(KeyboardZone::Mid, s.mid);
        self.send_zone_color(KeyboardZone::Right, s.right);
    }

    pub fn set_sleep_timeout(&self, seconds: i32) {
        let clamped = if seconds <= 0 {
            0
        } else {
            seconds.max(rgb::MIN_SLEEP_TIMEOUT_SECONDS)
        };
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        s.sleep_timeout_seconds = clamped;

        if clamped == 0 {
            self.native
                .try_write_settings(app_settings::KB_SLEEP_TIMER_TRIGGER, &[0]);
            self.send_sys_packet(constants::SUB_SLEEP_TIMER, 0);
        } else {
            self.native
                .try_write_settings(app_settings::KB_SLEEP_TIMER_TRIGGER, &[1]);
            let h = (clamped / 3600) as u8;
            let m = ((clamped % 3600) / 60) as u8;
            let sec = (clamped % 60) as u8;
            self.native
                .try_write_settings(app_settings::KB_SLEEP_TIMER_HOUR, &[h]);
            self.native
                .try_write_settings(app_settings::KB_SLEEP_TIMER_MINUTE, &[m]);
            self.native
                .try_write_settings(app_settings::KB_SLEEP_TIMER_SECOND, &[sec]);
            // Matches CC30 BaseKB.SetSleepTimerTrigger: 0x18000000 | (seconds << 8) | 0xFF
            let payload = ((clamped as u32) << 8) | u32::from(rgb::SLEEP_TIMER_ENABLE_FLAG);
            self.send_sys_packet(constants::SUB_SLEEP_TIMER, payload);
        }
    }

    fn send_zone_color(&self, zone: KeyboardZone, color: RgbColor) {
        let prefix = match zone {
            KeyboardZone::Left | KeyboardZone::All => rgb::ZONE_LEFT,
            KeyboardZone::Mid => rgb::ZONE_MID,
            KeyboardZone::Right => rgb::ZONE_RIGHT,
            KeyboardZone::Lightbar => rgb::ZONE_LIGHTBAR,
            KeyboardZone::Logo => rgb::ZONE_LOGO,
        };
        let scaled_b = ((f64::from(color.b) * rgb::BLUE_SCALE_FACTOR).round() as u32).min(255);
        // Clevo Cmd 103 color packet: [G, R, B_scaled, ZonePrefix]
        let packet = (u32::from(prefix) << 24)
            | (scaled_b << 16)
            | (u32::from(color.r) << 8)
            | u32::from(color.g);
        self.send_kb_packet(packet);
    }

    fn write_color(&self, key: i32, color: RgbColor) {
        self.native
            .try_write_settings(key, &[color.r, color.g, color.b]);
    }

    fn send_kb_packet(&self, packet: u32) {
        let buf = packet.to_le_bytes();
        self.native.try_send_command(constants::CMD_KB_LED, &buf);
    }

    fn send_sys_packet(&self, sub_command: u8, payload: u32) {
        let buf = [
            (payload & 0xFF) as u8,
            ((payload >> 8) & 0xFF) as u8,
            ((payload >> 16) & 0xFF) as u8,
            sub_command,
        ];
        self.native
            .try_send_command(constants::CMD_SYS_CONTROL, &buf);
    }
}
