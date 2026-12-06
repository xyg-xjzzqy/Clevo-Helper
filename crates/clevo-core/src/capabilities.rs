use crate::constants;
use crate::models::HardwareCapabilities;
use crate::native::DchuTransport;

const KEYBOARD_TYPE_UNKNOWN: u8 = 0xFF;

pub fn detect_capabilities(native: &dyn DchuTransport) -> HardwareCapabilities {
    let wmi96 = native.try_read_wmi(constants::CMD_WMI_FAN_OFFSET_CAP);
    let wmi122 = native.try_read_wmi(constants::CMD_BIOS_SPECIAL_FEATURE);

    let is_fanless = wmi122.is_some_and(|v| ((v >> 15) & 1) != 0);
    let supports_fan_offset = !wmi96.is_some_and(|v| ((v >> 10) & 1) != 0);

    let mut keyboard_type = KEYBOARD_TYPE_UNKNOWN;
    if native
        .try_read_wmi(constants::CMD_GET_SUPPORT_FEATURE)
        .is_some()
    {
        let mut buffer = [0u8; constants::BUFFER_SIZE_256];
        if native.try_read_wmi_buffer(constants::CMD_HW_CAPABILITIES, &mut buffer) {
            keyboard_type = buffer[15];
        }
    }

    let has_keyboard_backlight = keyboard_type != 0;
    // 0 = NoLed, 1 = White-only; 6 (RGB15Color) and 22 (RGB15ColorCustom) also use SetAllColor RGB packets.
    let supports_rgb_keyboard = !matches!(keyboard_type, 0 | 1);
    let supports_per_key_rgb = matches!(keyboard_type, 3 | 19 | 35 | 51 | 243);

    HardwareCapabilities {
        keyboard_type,
        has_keyboard_backlight,
        supports_rgb_keyboard,
        supports_per_key_rgb,
        is_fanless,
        supports_fan_control: !is_fanless,
        supports_fan_offset: supports_fan_offset && !is_fanless,
    }
}
