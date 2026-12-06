use clevo_core::auto_mode::{AutoModeController, AutoModeOptions, compute_power_index};
use clevo_core::capabilities::detect_capabilities;
use clevo_core::constants::{self, app_settings};
use clevo_core::hw::{ClevoHwService, HwService, MockHwService};
use clevo_core::models::{FanMode, KeyboardZone, PowerMode, RgbColor, TelemetryData};
use clevo_core::native::DchuTransport;
use clevo_core::telemetry::{calculate_duty_percent, calculate_rpm, parse_package_12};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

struct FakeDchu {
    wmi_ints: Mutex<HashMap<i32, i32>>,
    wmi_buffers: Mutex<HashMap<i32, Vec<u8>>>,
    settings: Mutex<HashMap<i32, Vec<u8>>>,
    commands: Mutex<Vec<(i32, Vec<u8>)>>,
    telemetry: Mutex<Vec<u8>>,
}

impl FakeDchu {
    fn new() -> Self {
        let mut wmi_ints = HashMap::new();
        wmi_ints.insert(constants::CMD_GET_SUPPORT_FEATURE, 1);
        wmi_ints.insert(constants::CMD_WMI_FAN_OFFSET_CAP, 0);
        wmi_ints.insert(constants::CMD_BIOS_SPECIAL_FEATURE, 0);

        let mut buf13 = vec![0u8; 256];
        buf13[15] = 2; // RGB 3-zone keyboard

        let mut wmi_buffers = HashMap::new();
        wmi_buffers.insert(constants::CMD_HW_CAPABILITIES, buf13);

        let mut telemetry = vec![0u8; 256];
        telemetry[2..4].copy_from_slice(&600u16.to_be_bytes()); // ~3594 RPM
        telemetry[4..6].copy_from_slice(&800u16.to_be_bytes()); // ~2695 RPM
        telemetry[16] = 128; // ~50%
        telemetry[18] = 65; // CPU 65C
        telemetry[19] = 102; // ~40%
        telemetry[21] = 58; // GPU 58C
        telemetry[40] = 42; // SYS 42C

        Self {
            wmi_ints: Mutex::new(wmi_ints),
            wmi_buffers: Mutex::new(wmi_buffers),
            settings: Mutex::new(HashMap::new()),
            commands: Mutex::new(Vec::new()),
            telemetry: Mutex::new(telemetry),
        }
    }
}

impl DchuTransport for FakeDchu {
    fn probe(&self) -> bool {
        true
    }

    fn read_telemetry(&self, buffer: &mut [u8]) -> i32 {
        let src = self.telemetry.lock().unwrap();
        let len = buffer.len().min(src.len());
        buffer[..len].copy_from_slice(&src[..len]);
        1
    }

    fn try_read_wmi(&self, command: i32) -> Option<i32> {
        self.wmi_ints.lock().unwrap().get(&command).copied()
    }

    fn try_read_wmi_buffer(&self, command: i32, buffer: &mut [u8]) -> bool {
        let map = self.wmi_buffers.lock().unwrap();
        if let Some(src) = map.get(&command) {
            let len = buffer.len().min(src.len());
            buffer[..len].copy_from_slice(&src[..len]);
            true
        } else {
            false
        }
    }

    fn try_read_settings(&self, key: i32, length: usize) -> Option<Vec<u8>> {
        let map = self.settings.lock().unwrap();
        map.get(&key).map(|v| {
            let mut out = vec![0u8; length];
            let copy_len = out.len().min(v.len());
            out[..copy_len].copy_from_slice(&v[..copy_len]);
            out
        })
    }

    fn try_write_settings(&self, key: i32, data: &[u8]) -> bool {
        self.settings.lock().unwrap().insert(key, data.to_vec());
        true
    }

    fn try_send_command(&self, command: i32, payload: &[u8]) -> bool {
        self.commands
            .lock()
            .unwrap()
            .push((command, payload.to_vec()));
        true
    }
}

#[test]
fn telemetry_parser_extracts_temps_and_fans() {
    let mut buf = vec![0u8; 64];
    buf[2..4].copy_from_slice(&1000u16.to_be_bytes());
    buf[4..6].copy_from_slice(&0u16.to_be_bytes());
    buf[16] = 255;
    buf[18] = 72;
    buf[19] = 128;
    buf[21] = 20; // D3cold standby sentinel -> inactive
    buf[40] = 39;

    let data = parse_package_12(&buf).unwrap();
    assert_eq!(data.cpu_temp_c, 72);
    assert!(!data.is_gpu_active);
    assert_eq!(data.gpu_temp_c, 0);
    assert_eq!(data.fan1_rpm, calculate_rpm(1000));
    assert_eq!(data.fan2_rpm, 0);
    assert_eq!(data.fan1_duty_percent, 100);
    assert_eq!(data.fan2_duty_percent, calculate_duty_percent(128));
    assert_eq!(data.sys_temp_c, 39);
}

#[test]
fn capability_probe_handles_white_and_rgb_keyboards() {
    let fake = FakeDchu::new();
    let caps = detect_capabilities(&fake);
    assert!(caps.has_keyboard_backlight);
    assert!(caps.supports_rgb_keyboard);
    assert!(caps.supports_fan_control);
    assert!(caps.supports_fan_offset);

    fake.wmi_buffers
        .lock()
        .unwrap()
        .get_mut(&constants::CMD_HW_CAPABILITIES)
        .unwrap()[15] = 1; // White backlight
    let caps_white = detect_capabilities(&fake);
    assert!(caps_white.has_keyboard_backlight);
    assert!(!caps_white.supports_rgb_keyboard);

    fake.wmi_buffers
        .lock()
        .unwrap()
        .get_mut(&constants::CMD_HW_CAPABILITIES)
        .unwrap()[15] = 6; // RGB15Color
    let caps_15 = detect_capabilities(&fake);
    assert!(caps_15.has_keyboard_backlight);
    assert!(caps_15.supports_rgb_keyboard);
}

#[test]
fn clevo_hw_service_persists_power_and_fan_profiles() {
    let fake = Arc::new(FakeDchu::new());
    let hw = ClevoHwService::new(fake.clone());

    hw.set_power_mode(PowerMode::Performance).unwrap();
    assert_eq!(hw.get_power_mode(), PowerMode::Performance);

    hw.set_fan_mode(FanMode::Maximum).unwrap();
    hw.set_fan_offset(45).unwrap();
    assert_eq!(hw.get_fan_offset(), 45);

    // Switch to Quiet -> saves Performance profile (Maximum, 45%)
    hw.set_power_mode(PowerMode::Quiet).unwrap();
    hw.set_fan_mode(FanMode::Silent).unwrap();
    hw.set_fan_offset(10).unwrap();

    // Switch back to Performance -> restores Maximum, 45%
    hw.set_power_mode(PowerMode::Performance).unwrap();
    assert_eq!(hw.get_fan_mode(), FanMode::Maximum);
    assert_eq!(hw.get_fan_offset(), 45);

    // Check settings map has power mode saved
    let saved = fake
        .settings
        .lock()
        .unwrap()
        .get(&app_settings::POWER_MODE)
        .cloned()
        .unwrap();
    assert_eq!(saved, vec![PowerMode::Performance as u8]);
}

#[test]
fn keyboard_rgb_sends_scaled_blue_packets() {
    let fake = Arc::new(FakeDchu::new());
    let hw = ClevoHwService::new(fake.clone());
    hw.set_keyboard_color(RgbColor::new(100, 150, 255), KeyboardZone::All);

    let cmds = fake.commands.lock().unwrap();
    let kb_cmds: Vec<&Vec<u8>> = cmds
        .iter()
        .filter(|(c, _)| *c == constants::CMD_KB_LED)
        .map(|(_, p)| p)
        .collect();
    assert_eq!(kb_cmds.len(), 3);
    // [G=150, R=100, B_scaled=200, Zone=0xF0]
    assert_eq!(kb_cmds[0], &vec![150, 100, 200, 0xF0]);
    assert_eq!(kb_cmds[1], &vec![150, 100, 200, 0xF1]);
    assert_eq!(kb_cmds[2], &vec![150, 100, 200, 0xF2]);
}

#[test]
fn keyboard_sleep_timeout_packets_match_cc30_layout() {
    let fake = Arc::new(FakeDchu::new());
    let hw = ClevoHwService::new(fake.clone());

    hw.set_keyboard_sleep_timeout(30);
    hw.set_keyboard_sleep_timeout(0);

    let cmds = fake.commands.lock().unwrap();
    let sleep_cmds: Vec<&Vec<u8>> = cmds
        .iter()
        .filter(|(c, p)| {
            *c == constants::CMD_SYS_CONTROL && p.get(3) == Some(&constants::SUB_SLEEP_TIMER)
        })
        .map(|(_, p)| p)
        .collect();
    assert_eq!(sleep_cmds.len(), 2);
    assert_eq!(
        sleep_cmds[0],
        &vec![0xFF, 30, 0, constants::SUB_SLEEP_TIMER]
    );
    assert_eq!(sleep_cmds[1], &vec![0, 0, 0, constants::SUB_SLEEP_TIMER]);
    drop(cmds);

    hw.set_keyboard_sleep_active(true);
    assert!(hw.get_keyboard_state().is_powered);
    {
        let cmds = fake.commands.lock().unwrap();
        let off_pkts: Vec<&Vec<u8>> = cmds
            .iter()
            .filter(|(c, _)| *c == constants::CMD_KB_LED)
            .map(|(_, p)| p)
            .collect();
        assert_eq!(off_pkts, vec![&vec![0, 0, 0, 0xF4], &vec![7, 0, 0, 0xE0]]);
    }
    hw.set_keyboard_sleep_active(false);
    assert!(hw.get_keyboard_state().is_powered);
}

#[test]
fn auto_mode_switches_on_thermal_override() {
    let hw = Arc::new(MockHwService::new());
    hw.set_power_mode(PowerMode::Quiet).unwrap();

    let mut auto = AutoModeController::new(hw.clone(), AutoModeOptions::default());
    auto.enable();

    let hot = TelemetryData {
        cpu_temp_c: 92,
        gpu_temp_c: 78,
        is_gpu_active: true,
        ..TelemetryData::default()
    };

    assert!(compute_power_index(&hot, 50.0) > 60.0);
    auto.observe(&hot, 50.0, false);
    let mode = auto.observe(&hot, 50.0, false);
    assert_eq!(mode, PowerMode::Performance);
    assert_eq!(hw.get_power_mode(), PowerMode::Performance);
}

#[test]
fn turbo_fan_toggle_does_not_stick_in_maximum_fan_mode() {
    let fake = Arc::new(FakeDchu::new());
    let hw = ClevoHwService::new(fake.clone());

    hw.set_fan_mode(FanMode::Auto).unwrap();
    hw.set_turbo_fan(true).unwrap();
    assert!(hw.get_turbo_fan());
    assert_eq!(hw.get_fan_mode(), FanMode::Auto);

    hw.set_turbo_fan(false).unwrap();
    assert!(!hw.get_turbo_fan());
    assert_eq!(hw.get_fan_mode(), FanMode::Auto);

    let cmds = fake.commands.lock().unwrap();
    // Ensure Turbo mask (SUB_POWER_MODE = 25) was sent with bit 6 set (0x42) then cleared (0x02)
    assert!(cmds.iter().any(|(c, p)| *c == constants::CMD_SYS_CONTROL
        && p.len() == 4
        && p[3] == constants::SUB_POWER_MODE
        && (p[0] & 0x40) != 0));
    assert!(cmds.iter().any(|(c, p)| *c == constants::CMD_SYS_CONTROL
        && p.len() == 4
        && p[3] == constants::SUB_POWER_MODE
        && p[0] == 0x02));
}

#[test]
fn gpu_mux_mask_uses_one_bit_per_mode_so_hybrid_boards_expose_hybrid() {
    use clevo_core::models::{GpuMuxMode, GpuMuxState};

    // P15-23 class board: the EC answers 0b0000_0110 while running in dGPU mode,
    // i.e. bit 1 = 独显直连 and bit 2 = 混合输出 are selectable.
    let state = GpuMuxState {
        current: Some(GpuMuxMode::DiscreteOnly),
        supported_mask: 0b0000_0110,
    };
    assert!(state.supports(GpuMuxMode::DiscreteOnly));
    assert!(state.supports(GpuMuxMode::MsHybrid));
    assert!(!state.supports(GpuMuxMode::IntegratedOnly));
    assert!(!state.supports(GpuMuxMode::Dynamic));

    // Fully capable board (what the mock advertises): 集显 / 独显 / 混合.
    let full = GpuMuxState {
        current: Some(GpuMuxMode::MsHybrid),
        supported_mask: 0b0000_0111,
    };
    assert!(full.supports(GpuMuxMode::IntegratedOnly));
    assert!(full.supports(GpuMuxMode::DiscreteOnly));
    assert!(full.supports(GpuMuxMode::MsHybrid));
    assert!(!full.supports(GpuMuxMode::Dynamic));

    // No mask (EC rejected the query) means no mode is offered.
    assert!(!GpuMuxState::default().supports(GpuMuxMode::MsHybrid));
}
#[test]
fn fan_curve_interpolates_between_points_and_holds_the_ends() {
    use clevo_core::models::{DEFAULT_FAN_CURVE, curve_duty};

    // Below the first point the curve holds its first duty instead of dropping to zero.
    assert_eq!(curve_duty(&DEFAULT_FAN_CURVE, 20), 28);
    // Exactly on a point.
    assert_eq!(curve_duty(&DEFAULT_FAN_CURVE, 50), 40);
    // Halfway between (50, 40) and (65, 55) -> about 47.5, rounded.
    let mid = curve_duty(&DEFAULT_FAN_CURVE, 57);
    assert!((46..=49).contains(&mid), "mid duty was {mid}");
    // Above the last point it holds full speed.
    assert_eq!(curve_duty(&DEFAULT_FAN_CURVE, 99), 100);
    // Monotonic: a hotter CPU never spins slower.
    let mut last = 0;
    for temp in 30..=100u8 {
        let duty = curve_duty(&DEFAULT_FAN_CURVE, temp);
        assert!(duty >= last, "duty dropped at {temp}C: {duty} < {last}");
        last = duty;
    }
}

#[test]
fn a_dragged_curve_is_normalised_before_it_is_read() {
    use clevo_core::models::{curve_duty, normalize_fan_curve};

    // Points dragged past each other still read as one ascending curve.
    let messy = [(90u8, 100u8), (35, 20), (60, 90), (35, 70)];
    let cleaned = normalize_fan_curve(&messy);
    assert_eq!(cleaned, vec![(35, 20), (60, 90), (90, 100)]);

    // An empty curve is silent rather than a panic.
    assert_eq!(curve_duty(&[], 70), 0);
    // A single point is a flat curve.
    assert_eq!(curve_duty(&[(60, 55)], 30), 55);
    assert_eq!(curve_duty(&[(60, 55)], 95), 55);
}

#[test]
fn battery_report_history_folds_usage_entries_into_days() {
    let xml = r#"<BatteryReport>
  <Batteries><Battery>
      <DesignCapacity>52514</DesignCapacity>
      <FullChargeCapacity>53700</FullChargeCapacity>
      <CycleCount>7</CycleCount>
  </Battery></Batteries>
  <RecentUsage>
    <UsageEntry Timestamp="2026-11-29T05:02:00Z" LocalTimestamp="2026-11-29T13:02:00"
      Duration="6000000000" Ac="1" ChargeCapacity="40275" FullChargeCapacity="53700" />
    <UsageEntry Timestamp="2026-11-30T02:00:00Z" LocalTimestamp="2026-11-30T10:00:00"
      Duration="12000000000" Ac="0" ChargeCapacity="30000" FullChargeCapacity="50000" />
  </RecentUsage>
</BatteryReport>"#;
    let history = clevo_core::parse_battery_history(xml);
    assert_eq!(history.design_mwh, 52514);
    assert_eq!(history.full_mwh, 53700);
    assert_eq!(history.cycle_count, Some(7));
    assert_eq!(history.samples.len(), 2);
    // 100ns ticks: 1 分钟 = 6e8，所以 6e9 = 10 分钟、1.2e10 = 20 分钟。
    assert_eq!(history.samples[1].charge_pct, Some(60));
    assert!(!history.samples[1].on_ac);
    assert_eq!(history.days.len(), 2);
    // 最新的排在前面。
    assert_eq!(history.days[0].date, "2026-11-30");
    assert_eq!(history.days[0].on_battery_minutes, 20);
    assert_eq!(history.days[0].full_mwh, 50000);
    assert_eq!(history.days[1].plugged_minutes, 10);
    assert_eq!(history.days[1].max_charge_pct, Some(75));
    assert_eq!(history.capacity_trend(), Some((53700, 50000)));
}

#[test]
fn a_garbage_battery_report_does_not_panic() {
    let history = clevo_core::parse_battery_history("<BatteryReport></BatteryReport>");
    assert!(history.is_empty());
    assert_eq!(history.design_mwh, 0);
    assert_eq!(history.latest_pct(), None);
    assert_eq!(history.capacity_trend(), None);
}
