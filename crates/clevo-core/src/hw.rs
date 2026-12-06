use crate::capabilities::detect_capabilities;
use crate::constants::{self, app_settings};
use crate::models::{
    BatteryChargeLimit, FanMode, GpuMuxMode, GpuMuxState, HardwareCapabilities, HwError,
    KeyboardHwSettings, KeyboardLightingState, KeyboardZone, PowerMode, RgbColor, RgbEffectMode,
    TelemetryData,
};
use crate::native::{DchuNative, DchuTransport};
use crate::rgb::KeyboardRgbService;
use crate::telemetry::parse_package_12;
use std::sync::{Arc, Mutex};

pub trait HwService: Send + Sync {
    fn is_live_hardware(&self) -> bool;
    fn capabilities(&self) -> HardwareCapabilities;
    fn read_telemetry(&self) -> Result<TelemetryData, HwError>;
    fn get_power_mode(&self) -> PowerMode;
    fn set_power_mode(&self, mode: PowerMode) -> Result<(), HwError>;
    fn get_fan_mode(&self) -> FanMode;
    fn set_fan_mode(&self, mode: FanMode) -> Result<(), HwError>;
    fn get_fan_offset(&self) -> u8;
    fn set_fan_offset(&self, offset_percent: u8) -> Result<(), HwError>;
    fn get_turbo_fan(&self) -> bool;
    fn set_turbo_fan(&self, enabled: bool) -> Result<(), HwError>;
    fn get_keyboard_state(&self) -> KeyboardLightingState;
    fn set_keyboard_color(&self, color: RgbColor, zone: KeyboardZone);
    fn set_keyboard_live_colors(&self, left: RgbColor, mid: RgbColor, right: RgbColor);
    fn set_keyboard_effect(&self, mode: RgbEffectMode, speed: u8);
    fn set_keyboard_brightness(&self, level: u8);
    fn set_keyboard_power(&self, on: bool);
    fn set_keyboard_sleep_timeout(&self, seconds: i32);
    fn set_keyboard_sleep_active(&self, sleeping: bool);
    fn get_battery_charge_limit(&self) -> BatteryChargeLimit;
    fn set_battery_charge_limit(
        &self,
        enabled: bool,
        start_pct: u8,
        stop_pct: u8,
    ) -> Result<(), HwError>;
    fn get_keyboard_hw_settings(&self) -> KeyboardHwSettings;
    fn set_keyboard_hw_settings(
        &self,
        fn_lock: bool,
        win_disabled: bool,
        win_fn_swapped: bool,
    ) -> Result<(), HwError>;
    fn get_gpu_mux_state(&self) -> GpuMuxState;
    fn set_gpu_mux_mode(&self, mode: GpuMuxMode) -> Result<(), HwError>;
    fn is_touchpad_enabled(&self) -> bool;
    fn set_touchpad_enabled(&self, enabled: bool) -> Result<(), HwError>;
    /// Start (`true`) or stop (`false`) the fan dust-cleaning routine. Every
    /// start therefore has a matching stop, so the routine can never be left
    /// running by the UI.
    fn set_anti_dust(&self, enabled: bool) -> Result<(), HwError>;
    /// The OEM panel's "覆盖引导效果": when on, the keyboard keeps the chosen
    /// effect during boot instead of showing the firmware's own boot animation.
    fn get_boot_effect_override(&self) -> bool;
    fn set_boot_effect_override(&self, enabled: bool) -> Result<(), HwError>;
    /// The package power wall the firmware is enforcing right now (read only).
    /// `None` when the EC does not report one.
    fn read_power_limits(&self) -> Option<crate::models::PowerLimits>;
    /// 告诉 EC「刚插上/拔掉了电源」，原厂对 Fn 事件就是这么应答的。
    fn notify_ac_state(&self, on_ac: bool) -> Result<(), HwError>;
    /// EC 是否愿意把自定义风扇表读回来（原厂写表前会先读一份做校验）。
    fn ec_fan_table_available(&self) -> bool;
}

pub fn create_hw_service() -> Arc<dyn HwService> {
    create_hw_service_with_diag().0
}

pub fn create_hw_service_with_diag() -> (Arc<dyn HwService>, crate::diag::HardwareDiagnostics) {
    let (
        system_manufacturer,
        system_product,
        baseboard_product,
        acpi_clv0001_present,
        acpi_bridge_bound,
    ) = crate::diag::collect_system_board_info();
    let dchu_dll_loaded = DchuNative::global().detected_dll_path().is_some();

    let dchu_probe_ok = DchuNative::global().probe();
    if dchu_probe_ok {
        let wmi = crate::wmi_fallback::WmiClevoTransport::try_connect();
        let wmi_ok = wmi.is_some();
        let bridge: Arc<dyn DchuTransport> = Arc::new(NativeBridge { wmi });
        let diag = crate::diag::HardwareDiagnostics {
            system_manufacturer,
            system_product,
            baseboard_product,
            acpi_clv0001_present,
            acpi_bridge_bound,
            dchu_dll_loaded,
            dchu_probe_ok: true,
            wmi_clevo_ok: wmi_ok,
            transport: crate::diag::TransportKind::InsydeDchu,
        };
        return (Arc::new(ClevoHwService::new(bridge)), diag);
    }

    if let Some(wmi) = crate::wmi_fallback::WmiClevoTransport::try_connect() {
        let wmi_arc: Arc<dyn DchuTransport> = Arc::new(wmi);
        let diag = crate::diag::HardwareDiagnostics {
            system_manufacturer,
            system_product,
            baseboard_product,
            acpi_clv0001_present,
            acpi_bridge_bound,
            dchu_dll_loaded,
            dchu_probe_ok: false,
            wmi_clevo_ok: true,
            transport: crate::diag::TransportKind::WmiClevoGet,
        };
        return (Arc::new(ClevoHwService::new(wmi_arc)), diag);
    }

    let diag = crate::diag::HardwareDiagnostics {
        system_manufacturer,
        system_product,
        baseboard_product,
        acpi_clv0001_present,
        acpi_bridge_bound,
        dchu_dll_loaded,
        dchu_probe_ok: false,
        wmi_clevo_ok: false,
        transport: crate::diag::TransportKind::Mock,
    };
    (Arc::new(MockHwService::new()), diag)
}

struct NativeBridge {
    wmi: Option<crate::wmi_fallback::WmiClevoTransport>,
}

impl DchuTransport for NativeBridge {
    fn probe(&self) -> bool {
        DchuNative::global().probe()
    }
    fn read_telemetry(&self, buffer: &mut [u8]) -> i32 {
        DchuNative::global().read_telemetry(buffer)
    }
    fn try_read_wmi(&self, command: i32) -> Option<i32> {
        DchuNative::global().try_read_wmi(command)
    }
    fn try_read_wmi_buffer(&self, command: i32, buffer: &mut [u8]) -> bool {
        DchuNative::global().try_read_wmi_buffer(command, buffer)
    }
    fn try_read_settings(&self, key: i32, length: usize) -> Option<Vec<u8>> {
        DchuNative::global().try_read_settings(key, length)
    }
    fn try_write_settings(&self, key: i32, data: &[u8]) -> bool {
        DchuNative::global().try_write_settings(key, data)
    }
    fn try_send_command(&self, command: i32, payload: &[u8]) -> bool {
        if DchuNative::global().try_send_command(command, payload) {
            return true;
        }
        self.wmi
            .as_ref()
            .is_some_and(|w| w.try_send_command(command, payload))
    }
    fn last_error_detail(&self) -> Option<String> {
        match &self.wmi {
            Some(w) => {
                let e = w.last_error();
                if e.is_empty() {
                    None
                } else {
                    Some(format!("WMI:{e}"))
                }
            }
            None => Some("WMI:未检测到CLEVO_GET".to_string()),
        }
    }
    fn try_send_command_ex(&self, command: i32, payload: &[u8], out_buf: &mut [u8]) -> bool {
        DchuNative::global().try_send_command_ex(command, payload, out_buf)
    }
}

pub struct ClevoHwService {
    native: Arc<dyn DchuTransport>,
    capabilities: HardwareCapabilities,
    rgb: KeyboardRgbService,
    state: Mutex<ClevoHwState>,
}

struct ClevoHwState {
    power_mode: PowerMode,
    fan_mode: FanMode,
    fan_offset: u8,
    turbo_fan: bool,
    telemetry_buf: [u8; constants::BUFFER_SIZE_256],
}

impl ClevoHwService {
    pub fn new(native: Arc<dyn DchuTransport>) -> Self {
        let capabilities = detect_capabilities(native.as_ref());
        let rgb = KeyboardRgbService::new(Arc::clone(&native));

        let power_mode = native
            .try_read_settings(app_settings::POWER_MODE, 1)
            .and_then(|d| PowerMode::from_byte(d[0]))
            .unwrap_or(PowerMode::Entertainment);

        let fan_mode = native
            .try_read_settings(app_settings::FAN_MODE, 1)
            .and_then(|d| FanMode::from_byte(d[0]))
            .unwrap_or(FanMode::Auto);

        let fan_offset = native
            .try_read_settings(app_settings::FAN_OFFSET, 1)
            .map(|d| d[0].min(100))
            .unwrap_or(0);

        let turbo_fan = native
            .try_read_settings(app_settings::TURBO_FAN_STATUS, 1)
            .is_some_and(|d| d[0] != 0);

        Self {
            native,
            capabilities,
            rgb,
            state: Mutex::new(ClevoHwState {
                power_mode,
                fan_mode,
                fan_offset,
                turbo_fan,
                telemetry_buf: [0u8; constants::BUFFER_SIZE_256],
            }),
        }
    }

    fn send_sub_command(&self, sub_command: u8, payload: u32) -> Result<(), HwError> {
        let buf = [
            (payload & 0xFF) as u8,
            ((payload >> 8) & 0xFF) as u8,
            ((payload >> 16) & 0xFF) as u8,
            sub_command,
        ];
        if !self
            .native
            .try_send_command(constants::CMD_SYS_CONTROL, &buf)
        {
            let detail = self
                .native
                .last_error_detail()
                .map(|d| format!(" ({d})"))
                .unwrap_or_default();
            return Err(HwError::new(format!("EC 拒绝 121:{sub_command}{detail}")));
        }
        Ok(())
    }

    fn write_setting(&self, key: i32, value: u8) -> Result<(), HwError> {
        if !self.native.try_write_settings(key, &[value]) {
            return Err(HwError::new(format!("保存设置 {key} 失败")));
        }
        Ok(())
    }

    fn fan_mode_profile_key(mode: PowerMode) -> i32 {
        match mode {
            PowerMode::Quiet => app_settings::FAN_MODE_QUIET,
            PowerMode::PowerSaving => app_settings::FAN_MODE_POWER_SAVING,
            PowerMode::Performance => app_settings::FAN_MODE_PERFORMANCE,
            PowerMode::Entertainment => app_settings::FAN_MODE_ENTERTAINMENT,
        }
    }

    fn fan_offset_profile_key(mode: PowerMode) -> i32 {
        match mode {
            PowerMode::Quiet => app_settings::FAN_OFFSET_QUIET,
            PowerMode::PowerSaving => app_settings::FAN_OFFSET_POWER_SAVING,
            PowerMode::Performance => app_settings::FAN_OFFSET_PERFORMANCE,
            PowerMode::Entertainment => app_settings::FAN_OFFSET_ENTERTAINMENT,
        }
    }

    fn scale_fan_offset(percent: u8) -> u32 {
        ((f64::from(percent) * 2.55).round() as u32).min(255)
    }

    fn send_turbo_mask(&self, enabled: bool) -> Result<(), HwError> {
        let mut mask: u32 = 2 | (u32::from(enabled) << 6);
        if let Some(dtt) = self.native.try_read_settings(app_settings::DTT_STATUS, 1)
            && dtt[0] != 0
        {
            mask |= 1u32 << 7;
        }
        self.send_sub_command(constants::SUB_POWER_MODE, mask)
    }

    fn disarm_turbo_locked(&self, s: &mut ClevoHwState) {
        s.turbo_fan = false;
        let _ = self.write_setting(app_settings::TURBO_FAN_STATUS, 0);
        let _ = self.send_turbo_mask(false);
    }
}

impl HwService for ClevoHwService {
    fn is_live_hardware(&self) -> bool {
        true
    }

    fn capabilities(&self) -> HardwareCapabilities {
        self.capabilities
    }

    fn read_telemetry(&self) -> Result<TelemetryData, HwError> {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let status = self.native.read_telemetry(&mut s.telemetry_buf);
        if status == 0 {
            return Err(HwError::new("Telemetry read (WMI 12) failed."));
        }
        parse_package_12(&s.telemetry_buf)
    }

    fn get_power_mode(&self) -> PowerMode {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .power_mode
    }

    fn set_power_mode(&self, mode: PowerMode) -> Result<(), HwError> {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let _ = self.native.try_write_settings(
            Self::fan_mode_profile_key(s.power_mode),
            &[s.fan_mode as u8],
        );
        let _ = self
            .native
            .try_write_settings(Self::fan_offset_profile_key(s.power_mode), &[s.fan_offset]);

        self.write_setting(app_settings::POWER_MODE, mode as u8)?;

        let mut payload = u32::from(mode as u8);
        if mode == PowerMode::Performance
            && let Some(dtt) = self.native.try_read_settings(app_settings::DTT_STATUS, 1)
            && dtt[0] != 0
        {
            payload |= 0x80;
        }

        self.send_sub_command(constants::SUB_POWER_MODE, payload)?;
        s.power_mode = mode;

        if mode == PowerMode::Quiet && s.turbo_fan {
            self.disarm_turbo_locked(&mut s);
        }

        if let Some(saved_fan) = self
            .native
            .try_read_settings(Self::fan_mode_profile_key(mode), 1)
            .and_then(|d| FanMode::from_byte(d[0]))
        {
            s.fan_mode = saved_fan;
            let _ = self.write_setting(app_settings::FAN_MODE, saved_fan as u8);
            let _ = self.send_sub_command(constants::SUB_FAN_MODE, u32::from(saved_fan as u8));
        }
        if let Some(saved_off) = self
            .native
            .try_read_settings(Self::fan_offset_profile_key(mode), 1)
        {
            let clamped = saved_off[0].min(100);
            s.fan_offset = clamped;
            let _ = self.write_setting(app_settings::FAN_OFFSET, clamped);
            let _ =
                self.send_sub_command(constants::SUB_FAN_OFFSET, Self::scale_fan_offset(clamped));
        }

        Ok(())
    }

    fn get_fan_mode(&self) -> FanMode {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .fan_mode
    }

    fn set_fan_mode(&self, mode: FanMode) -> Result<(), HwError> {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if s.turbo_fan && mode != FanMode::Maximum {
            self.disarm_turbo_locked(&mut s);
        }
        s.fan_mode = mode;
        self.write_setting(app_settings::FAN_MODE, mode as u8)?;
        self.send_sub_command(constants::SUB_FAN_MODE, u32::from(mode as u8))?;
        let _ = self.write_setting(
            app_settings::NOISELESS_FAN_STATUS,
            u8::from(mode == FanMode::Noiseless),
        );
        let _ = self
            .native
            .try_write_settings(Self::fan_mode_profile_key(s.power_mode), &[mode as u8]);
        Ok(())
    }

    fn get_fan_offset(&self) -> u8 {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .fan_offset
    }

    fn set_fan_offset(&self, offset_percent: u8) -> Result<(), HwError> {
        let clamped = offset_percent.min(100);
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        s.fan_offset = clamped;
        self.write_setting(app_settings::FAN_OFFSET, clamped)?;
        self.send_sub_command(constants::SUB_FAN_OFFSET, Self::scale_fan_offset(clamped))?;
        let _ = self
            .native
            .try_write_settings(Self::fan_offset_profile_key(s.power_mode), &[clamped]);
        Ok(())
    }

    fn get_turbo_fan(&self) -> bool {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .turbo_fan
    }

    fn set_turbo_fan(&self, enabled: bool) -> Result<(), HwError> {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if enabled {
            s.turbo_fan = true;
            self.write_setting(app_settings::TURBO_FAN_STATUS, 1)?;
            if s.fan_mode != FanMode::Auto {
                s.fan_mode = FanMode::Auto;
                let _ = self.write_setting(app_settings::FAN_MODE, FanMode::Auto as u8);
                let _ =
                    self.send_sub_command(constants::SUB_FAN_MODE, u32::from(FanMode::Auto as u8));
            }
            let _ = self.write_setting(app_settings::NOISELESS_FAN_STATUS, 0);
            self.send_turbo_mask(true)?;
        } else {
            s.turbo_fan = false;
            self.write_setting(app_settings::TURBO_FAN_STATUS, 0)?;
            self.send_turbo_mask(false)?;
            // Restore the active power mode & fan mode so EC exits turbo cleanly.
            let mut payload = u32::from(s.power_mode as u8);
            if s.power_mode == PowerMode::Performance
                && let Some(dtt) = self.native.try_read_settings(app_settings::DTT_STATUS, 1)
                && dtt[0] != 0
            {
                payload |= 0x80;
            }
            let _ = self.send_sub_command(constants::SUB_POWER_MODE, payload);
            let _ = self.send_sub_command(constants::SUB_FAN_MODE, u32::from(s.fan_mode as u8));
        }
        Ok(())
    }

    fn get_keyboard_state(&self) -> KeyboardLightingState {
        self.rgb.get_state()
    }

    fn set_keyboard_color(&self, color: RgbColor, zone: KeyboardZone) {
        self.rgb.set_color(color, zone);
    }

    fn set_keyboard_live_colors(&self, left: RgbColor, mid: RgbColor, right: RgbColor) {
        self.rgb.send_live_colors(left, mid, right);
    }

    fn set_keyboard_effect(&self, mode: RgbEffectMode, speed: u8) {
        self.rgb.set_effect(mode, speed);
    }

    fn set_keyboard_brightness(&self, level: u8) {
        self.rgb.set_brightness(level);
    }

    fn set_keyboard_power(&self, on: bool) {
        self.rgb.set_power(on);
    }

    fn set_keyboard_sleep_timeout(&self, seconds: i32) {
        self.rgb.set_sleep_timeout(seconds);
    }

    fn set_keyboard_sleep_active(&self, sleeping: bool) {
        self.rgb.set_sleep_active(sleeping);
    }

    fn get_battery_charge_limit(&self) -> BatteryChargeLimit {
        let mut req = [0u8; constants::BUFFER_SIZE_256];
        req[0] = 30;
        let mut resp = [0u8; constants::BUFFER_SIZE_256];
        if !self.native.try_send_command_ex(4, &req, &mut resp) {
            return BatteryChargeLimit::default();
        }
        let start_options: Vec<u8> = resp[16..32].iter().copied().filter(|&v| v != 0).collect();
        let stop_options: Vec<u8> = resp[32..48].iter().copied().filter(|&v| v != 0).collect();
        BatteryChargeLimit {
            supported: !stop_options.is_empty(),
            enabled: resp[0] != 0,
            start_pct: resp[1],
            stop_pct: resp[2],
            start_options,
            stop_options,
        }
    }

    fn set_battery_charge_limit(
        &self,
        enabled: bool,
        start_pct: u8,
        stop_pct: u8,
    ) -> Result<(), HwError> {
        let mut req = [0u8; constants::BUFFER_SIZE_256];
        req[0] = 31;
        req[1] = u8::from(enabled);
        req[2] = start_pct;
        req[3] = stop_pct;
        let mut resp = [0u8; constants::BUFFER_SIZE_256];
        if !self.native.try_send_command_ex(4, &req, &mut resp) {
            return Err(HwError::new("当前机型 EC 不支持电池充电上限设置"));
        }
        Ok(())
    }

    fn get_keyboard_hw_settings(&self) -> KeyboardHwSettings {
        let mut req = [0u8; constants::BUFFER_SIZE_256];
        req[0] = 24;
        let mut resp = [0u8; constants::BUFFER_SIZE_256];
        if !self.native.try_send_command_ex(4, &req, &mut resp) {
            return KeyboardHwSettings::default();
        }
        KeyboardHwSettings {
            fn_lock_supported: resp[0] != 0,
            fn_lock: resp[0] == 1,
            win_disable_supported: resp[1] != 0,
            win_disabled: resp[1] == 2,
            win_fn_swap_supported: resp[2] != 0,
            win_fn_swapped: resp[2] == 1,
        }
    }

    fn set_keyboard_hw_settings(
        &self,
        fn_lock: bool,
        win_disabled: bool,
        win_fn_swapped: bool,
    ) -> Result<(), HwError> {
        let mut req = [0u8; constants::BUFFER_SIZE_256];
        req[0] = 25;
        req[1] = if fn_lock { 1 } else { 2 };
        req[2] = if win_disabled { 2 } else { 1 };
        req[3] = if win_fn_swapped { 1 } else { 2 };
        let mut resp = [0u8; constants::BUFFER_SIZE_256];
        if !self.native.try_send_command_ex(4, &req, &mut resp) {
            return Err(HwError::new("当前机型 EC 不支持键盘硬件开关"));
        }
        let _ = self.native.try_write_settings(256 + 36, &req[1..4]);
        Ok(())
    }

    fn get_gpu_mux_state(&self) -> GpuMuxState {
        let mut req = [0u8; constants::BUFFER_SIZE_256];
        req[0] = 21;
        let mut resp = [0u8; constants::BUFFER_SIZE_256];
        if !self.native.try_send_command_ex(4, &req, &mut resp) {
            return GpuMuxState::default();
        }
        GpuMuxState {
            current: GpuMuxMode::from_byte(resp[0]),
            supported_mask: resp[1],
        }
    }

    fn set_gpu_mux_mode(&self, mode: GpuMuxMode) -> Result<(), HwError> {
        let mut req = [0u8; constants::BUFFER_SIZE_256];
        req[0] = 22;
        req[1] = mode as u8;
        let mut resp = [0u8; constants::BUFFER_SIZE_256];
        if !self.native.try_send_command_ex(4, &req, &mut resp) {
            return Err(HwError::new(
                "显卡输出模式切换被 EC 拒绝（请尝试以管理员身份运行，或在 BIOS 中修改）",
            ));
        }
        Ok(())
    }

    fn is_touchpad_enabled(&self) -> bool {
        win_touchpad::is_enabled()
    }

    fn set_touchpad_enabled(&self, enabled: bool) -> Result<(), HwError> {
        let current = win_touchpad::is_enabled();
        if current != enabled {
            win_touchpad::toggle_via_shortcut();
        }
        let _ = self
            .native
            .try_write_settings(256 + 10, &[u8::from(enabled)]);
        Ok(())
    }

    fn set_anti_dust(&self, enabled: bool) -> Result<(), HwError> {
        self.send_sub_command(constants::SUB_ANTI_DUST, u32::from(enabled))
    }

    fn get_boot_effect_override(&self) -> bool {
        self.native
            .try_read_settings(constants::app_settings::OVERRIDE_BOOT_EFFECT, 1)
            .map(|d| d[0] != 0)
            .unwrap_or(false)
    }

    fn set_boot_effect_override(&self, enabled: bool) -> Result<(), HwError> {
        if self.native.try_write_settings(
            constants::app_settings::OVERRIDE_BOOT_EFFECT,
            &[u8::from(enabled)],
        ) {
            Ok(())
        } else {
            Err(HwError::new("引导灯效覆盖写入被 EC 拒绝"))
        }
    }

    fn read_power_limits(&self) -> Option<crate::models::PowerLimits> {
        // Buffer(18) carries the CPU overclocking page: PL1 at offset 8 and PL2
        // at offset 12, both little endian milliwatts.  Read only — the wall is
        // owned by the firmware profile, not by this panel.
        let mut buf = [0u8; constants::BUFFER_SIZE_256];
        if !self.native.try_read_wmi_buffer(18, &mut buf) {
            return None;
        }
        let pl1 = u32::from_le_bytes([buf[8], buf[9], buf[10], buf[11]]);
        let pl2 = u32::from_le_bytes([buf[12], buf[13], buf[14], buf[15]]);
        let limits = crate::models::PowerLimits {
            pl1_mw: pl1,
            pl2_mw: pl2,
        };
        limits.is_meaningful().then_some(limits)
    }

    fn notify_ac_state(&self, on_ac: bool) -> Result<(), HwError> {
        self.send_sub_command(constants::SUB_ACDC_NOTIFY, if on_ac { 2 } else { 3 })
    }

    fn ec_fan_table_available(&self) -> bool {
        // 原厂用 `4/40` 读回风扇表再逐点校验。这台机器的 EC 对该请求只会回全 0，
        // 也就是说「写进去的表读不回来」，所以面板不能假装能写固件风扇表。
        // 只发 4 字节请求：驱动对输出缓冲固定按 256 字节写，输入也保持最小，
        // 免得把整块 256 字节当成「要写给 EC 的 payload」。
        let req = [constants::SUB_FAN_SCHEDULE, 0, 0, 0];
        let mut resp = [0u8; constants::BUFFER_SIZE_256];
        if !self.native.try_send_command_ex(4, &req, &mut resp) {
            return false;
        }
        resp.iter().any(|&b| b != 0)
    }
}

/// Simulated hardware service when InsydeDCHU.dll is unavailable.
pub struct MockHwService {
    state: Mutex<MockState>,
}

struct MockState {
    power_mode: PowerMode,
    fan_mode: FanMode,
    fan_offset: u8,
    turbo_fan: bool,
    kb: KeyboardLightingState,
    battery_limit: BatteryChargeLimit,
    kb_hw: KeyboardHwSettings,
    gpu_mux: GpuMuxState,
    touchpad_enabled: bool,
    anti_dust: bool,
    boot_effect_override: bool,
    tick: u32,
}

impl Default for MockHwService {
    fn default() -> Self {
        Self::new()
    }
}

impl MockHwService {
    pub fn new() -> Self {
        Self {
            state: Mutex::new(MockState {
                power_mode: PowerMode::Entertainment,
                fan_mode: FanMode::Auto,
                fan_offset: 0,
                turbo_fan: false,
                kb: KeyboardLightingState::default(),
                battery_limit: BatteryChargeLimit {
                    supported: true,
                    enabled: false,
                    start_pct: 60,
                    stop_pct: 80,
                    start_options: vec![50, 60, 70],
                    stop_options: vec![70, 80, 90, 100],
                },
                kb_hw: KeyboardHwSettings {
                    fn_lock_supported: true,
                    fn_lock: false,
                    win_disable_supported: true,
                    win_disabled: false,
                    win_fn_swap_supported: true,
                    win_fn_swapped: false,
                },
                gpu_mux: GpuMuxState {
                    current: Some(GpuMuxMode::MsHybrid),
                    supported_mask: 0b0111,
                },
                touchpad_enabled: true,
                anti_dust: false,
                boot_effect_override: false,
                tick: 0,
            }),
        }
    }
}

impl HwService for MockHwService {
    fn is_live_hardware(&self) -> bool {
        false
    }

    fn capabilities(&self) -> HardwareCapabilities {
        HardwareCapabilities::default()
    }

    fn read_telemetry(&self) -> Result<TelemetryData, HwError> {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        s.tick = s.tick.wrapping_add(1);
        let wave = ((f64::from(s.tick) * 0.25).sin() * 3.0).round() as i32;

        let base_cpu = match s.power_mode {
            PowerMode::PowerSaving => 44,
            PowerMode::Quiet => 50,
            PowerMode::Entertainment => 61,
            PowerMode::Performance => 71,
        };
        let cooling_drop = if s.turbo_fan || s.fan_mode == FanMode::Maximum {
            10
        } else {
            i32::from(s.fan_offset / 15)
        };
        let cpu_temp = (base_cpu + wave - cooling_drop).clamp(35, 95) as u8;
        let gpu_active = s.power_mode != PowerMode::PowerSaving;
        let gpu_temp = if gpu_active {
            (cpu_temp as i32 - 5).clamp(35, 88) as u8
        } else {
            0
        };

        let base_duty: i32 = if s.turbo_fan || s.fan_mode == FanMode::Maximum {
            100
        } else if s.fan_mode == FanMode::Noiseless {
            18
        } else if s.fan_mode == FanMode::Silent {
            28
        } else {
            ((i32::from(cpu_temp) - 35) + i32::from(s.fan_offset / 2)).clamp(22, 95)
        };
        let fan1_duty = base_duty.clamp(0, 100) as u8;
        let fan2_duty = (base_duty - 4).clamp(0, 100) as u8;
        let fan1_rpm = (u32::from(fan1_duty) * 48).max(1200);
        let fan2_rpm = if gpu_active {
            (u32::from(fan2_duty) * 46).max(1100)
        } else {
            0
        };

        Ok(TelemetryData {
            cpu_temp_c: cpu_temp,
            gpu_temp_c: gpu_temp,
            is_gpu_active: gpu_active,
            fan1_rpm,
            fan2_rpm,
            fan1_duty_percent: fan1_duty,
            fan2_duty_percent: fan2_duty,
            fan1_duty_raw: ((f64::from(fan1_duty) / 100.0) * 255.0).round() as u8,
            fan2_duty_raw: ((f64::from(fan2_duty) / 100.0) * 255.0).round() as u8,
            fan1_raw_tach: 0,
            fan2_raw_tach: 0,
            raw_gpu_temp_c: gpu_temp,
            fan3_rpm: 0,
            fan3_duty_percent: 0,
            gpu2_temp_c: 0,
            sys_temp_c: cpu_temp.saturating_sub(14),
        })
    }

    fn get_power_mode(&self) -> PowerMode {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .power_mode
    }

    fn set_power_mode(&self, mode: PowerMode) -> Result<(), HwError> {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        s.power_mode = mode;
        if mode == PowerMode::Quiet {
            s.turbo_fan = false;
        }
        Ok(())
    }

    fn get_fan_mode(&self) -> FanMode {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .fan_mode
    }

    fn set_fan_mode(&self, mode: FanMode) -> Result<(), HwError> {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        s.fan_mode = mode;
        if mode != FanMode::Maximum {
            s.turbo_fan = false;
        }
        Ok(())
    }

    fn get_fan_offset(&self) -> u8 {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .fan_offset
    }

    fn set_fan_offset(&self, offset_percent: u8) -> Result<(), HwError> {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .fan_offset = offset_percent.min(100);
        Ok(())
    }

    fn get_turbo_fan(&self) -> bool {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .turbo_fan
    }

    fn set_turbo_fan(&self, enabled: bool) -> Result<(), HwError> {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        s.turbo_fan = enabled;
        if enabled && s.fan_mode != FanMode::Auto {
            s.fan_mode = FanMode::Auto;
        }
        Ok(())
    }

    fn get_keyboard_state(&self) -> KeyboardLightingState {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .kb
            .clone()
    }

    fn set_keyboard_color(&self, color: RgbColor, zone: KeyboardZone) {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        match zone {
            KeyboardZone::All => {
                s.kb.left_color = color;
                s.kb.middle_color = color;
                s.kb.right_color = color;
            }
            KeyboardZone::Left => s.kb.left_color = color,
            KeyboardZone::Mid => s.kb.middle_color = color,
            KeyboardZone::Right => s.kb.right_color = color,
            _ => {}
        }
    }

    fn set_keyboard_live_colors(&self, left: RgbColor, mid: RgbColor, right: RgbColor) {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        s.kb.left_color = left;
        s.kb.middle_color = mid;
        s.kb.right_color = right;
    }

    fn set_keyboard_effect(&self, mode: RgbEffectMode, speed: u8) {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        s.kb.mode = mode;
        s.kb.speed = speed.clamp(1, 10);
    }

    fn set_keyboard_brightness(&self, level: u8) {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        s.kb.brightness = level.min(4);
        if s.kb.brightness > 0 {
            s.kb.is_powered = true;
        }
    }

    fn set_keyboard_power(&self, on: bool) {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        s.kb.is_powered = on;
    }

    fn set_keyboard_sleep_timeout(&self, seconds: i32) {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        s.kb.sleep_timeout_seconds = if seconds <= 0 { 0 } else { seconds.max(5) };
    }

    fn set_keyboard_sleep_active(&self, _sleeping: bool) {}

    fn get_battery_charge_limit(&self) -> BatteryChargeLimit {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .battery_limit
            .clone()
    }

    fn set_battery_charge_limit(
        &self,
        enabled: bool,
        start_pct: u8,
        stop_pct: u8,
    ) -> Result<(), HwError> {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        s.battery_limit.enabled = enabled;
        s.battery_limit.start_pct = start_pct;
        s.battery_limit.stop_pct = stop_pct;
        Ok(())
    }

    fn get_keyboard_hw_settings(&self) -> KeyboardHwSettings {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).kb_hw
    }

    fn set_keyboard_hw_settings(
        &self,
        fn_lock: bool,
        win_disabled: bool,
        win_fn_swapped: bool,
    ) -> Result<(), HwError> {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        s.kb_hw.fn_lock = fn_lock;
        s.kb_hw.win_disabled = win_disabled;
        s.kb_hw.win_fn_swapped = win_fn_swapped;
        Ok(())
    }

    fn get_gpu_mux_state(&self) -> GpuMuxState {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).gpu_mux
    }

    fn set_gpu_mux_mode(&self, mode: GpuMuxMode) -> Result<(), HwError> {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .gpu_mux
            .current = Some(mode);
        Ok(())
    }

    fn is_touchpad_enabled(&self) -> bool {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .touchpad_enabled
    }

    fn set_touchpad_enabled(&self, enabled: bool) -> Result<(), HwError> {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .touchpad_enabled = enabled;
        Ok(())
    }

    fn set_anti_dust(&self, enabled: bool) -> Result<(), HwError> {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .anti_dust = enabled;
        Ok(())
    }

    fn get_boot_effect_override(&self) -> bool {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .boot_effect_override
    }

    fn set_boot_effect_override(&self, enabled: bool) -> Result<(), HwError> {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .boot_effect_override = enabled;
        Ok(())
    }

    fn read_power_limits(&self) -> Option<crate::models::PowerLimits> {
        Some(crate::models::PowerLimits {
            pl1_mw: 65_000,
            pl2_mw: 115_000,
        })
    }

    fn notify_ac_state(&self, _on_ac: bool) -> Result<(), HwError> {
        Ok(())
    }

    fn ec_fan_table_available(&self) -> bool {
        true
    }
}

#[cfg(windows)]
mod win_touchpad {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput, VK_CONTROL, VK_F24,
        VK_LWIN,
    };

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn is_enabled() -> bool {
        let subkey = wide(r"SOFTWARE\Microsoft\Windows\CurrentVersion\PrecisionTouchPad\Status");
        let val_name = wide("Enabled");
        let mut data: u32 = 1;
        let mut size = std::mem::size_of::<u32>() as u32;
        let rc = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                subkey.as_ptr(),
                val_name.as_ptr(),
                RRF_RT_REG_DWORD,
                std::ptr::null_mut(),
                (&raw mut data).cast(),
                &raw mut size,
            )
        };
        if rc == 0 { data != 0 } else { true }
    }

    pub fn toggle_via_shortcut() {
        let make_key = |vk: u16, up: bool| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: 0,
                    dwFlags: if up { KEYEVENTF_KEYUP } else { 0 },
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        let inputs = [
            make_key(VK_CONTROL, false),
            make_key(VK_LWIN, false),
            make_key(VK_F24, false),
            make_key(VK_CONTROL, true),
            make_key(VK_LWIN, true),
            make_key(VK_F24, true),
        ];
        unsafe {
            let _ = SendInput(
                inputs.len() as u32,
                inputs.as_ptr(),
                std::mem::size_of::<INPUT>() as i32,
            );
        }
    }
}

#[cfg(not(windows))]
mod win_touchpad {
    pub fn is_enabled() -> bool {
        true
    }
    pub fn toggle_via_shortcut() {}
}
