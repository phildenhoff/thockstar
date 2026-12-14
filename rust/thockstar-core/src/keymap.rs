/// macOS CGKeyCode (0..128) mapping to W3C KeyboardEvent.code (Mechvibes V2),
/// legacy Mechvibes V1 scancodes, key category, and physical stereo pan position.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum KeyCategory {
    AlphaNum,
    Space,
    Enter,
    Backspace,
    Modifier,
    Navigation,
}

/// Returns the W3C KeyboardEvent.code name (used in Mechvibes V2 `definitions`)
/// for a macOS CGKeyCode.
pub fn cg_keycode_to_w3c(code: u16) -> Option<&'static str> {
    Some(match code {
        0x00 => "KeyA",
        0x01 => "KeyS",
        0x02 => "KeyD",
        0x03 => "KeyF",
        0x04 => "KeyH",
        0x05 => "KeyG",
        0x06 => "KeyZ",
        0x07 => "KeyX",
        0x08 => "KeyC",
        0x09 => "KeyV",
        0x0B => "KeyB",
        0x0C => "KeyQ",
        0x0D => "KeyW",
        0x0E => "KeyE",
        0x0F => "KeyR",
        0x10 => "KeyY",
        0x11 => "KeyT",
        0x12 => "Digit1",
        0x13 => "Digit2",
        0x14 => "Digit3",
        0x15 => "Digit4",
        0x16 => "Digit6",
        0x17 => "Digit5",
        0x18 => "Equal",
        0x19 => "Digit9",
        0x1A => "Digit7",
        0x1B => "Minus",
        0x1C => "Digit8",
        0x1D => "Digit0",
        0x1E => "BracketRight",
        0x1F => "KeyO",
        0x20 => "KeyU",
        0x21 => "BracketLeft",
        0x22 => "KeyI",
        0x23 => "KeyP",
        0x24 => "Enter",
        0x25 => "KeyL",
        0x26 => "KeyJ",
        0x27 => "Quote",
        0x28 => "KeyK",
        0x29 => "Semicolon",
        0x2A => "Backslash",
        0x2B => "Comma",
        0x2C => "Slash",
        0x2D => "KeyN",
        0x2E => "KeyM",
        0x2F => "Period",
        0x30 => "Tab",
        0x31 => "Space",
        0x32 => "Backquote",
        0x33 => "Backspace",
        0x35 => "Escape",
        0x36 => "MetaRight",
        0x37 => "MetaLeft",
        0x38 => "ShiftLeft",
        0x39 => "CapsLock",
        0x3A => "AltLeft",
        0x3B => "ControlLeft",
        0x3C => "ShiftRight",
        0x3D => "AltRight",
        0x3E => "ControlRight",
        0x41 => "NumpadDecimal",
        0x43 => "NumpadMultiply",
        0x45 => "NumpadAdd",
        0x4B => "NumpadDivide",
        0x4C => "NumpadEnter",
        0x4E => "NumpadSubtract",
        0x52 => "Numpad0",
        0x53 => "Numpad1",
        0x54 => "Numpad2",
        0x55 => "Numpad3",
        0x56 => "Numpad4",
        0x57 => "Numpad5",
        0x58 => "Numpad6",
        0x59 => "Numpad7",
        0x5B => "Numpad8",
        0x5C => "Numpad9",
        0x60 => "F5",
        0x61 => "F6",
        0x62 => "F7",
        0x63 => "F3",
        0x64 => "F8",
        0x65 => "F9",
        0x67 => "F11",
        0x6D => "F10",
        0x6F => "F12",
        0x73 => "Home",
        0x74 => "PageUp",
        0x75 => "Delete",
        0x76 => "F4",
        0x77 => "End",
        0x78 => "F2",
        0x79 => "PageDown",
        0x7A => "F1",
        0x7B => "ArrowLeft",
        0x7C => "ArrowRight",
        0x7D => "ArrowDown",
        0x7E => "ArrowUp",
        _ => return None,
    })
}

/// Maps a W3C key name (Mechvibes V2) back to a macOS CGKeyCode.
pub fn w3c_to_cg_keycode(name: &str) -> Option<u16> {
    for code in 0u16..128 {
        if cg_keycode_to_w3c(code) == Some(name) {
            return Some(code);
        }
    }
    // Common aliases in Mechvibes packs
    match name {
        "Return" => Some(0x24),
        "Control" => Some(0x3B),
        "Shift" => Some(0x38),
        "Alt" => Some(0x3A),
        "Meta" | "OSLeft" | "SuperLeft" => Some(0x37),
        "OSRight" | "SuperRight" => Some(0x36),
        _ => None,
    }
}

/// Maps legacy Mechvibes V1 (libuiohook/Linux) numeric keycodes to macOS CGKeyCode.
pub fn v1_keycode_to_cg_keycode(v1: u32) -> Option<u16> {
    Some(match v1 {
        1 => 0x35,  // Escape
        2 => 0x12,  // 1
        3 => 0x13,  // 2
        4 => 0x14,  // 3
        5 => 0x15,  // 4
        6 => 0x17,  // 5
        7 => 0x16,  // 6
        8 => 0x1A,  // 7
        9 => 0x1C,  // 8
        10 => 0x19, // 9
        11 => 0x1D, // 0
        12 => 0x1B, // Minus
        13 => 0x18, // Equal
        14 => 0x33, // Backspace
        15 => 0x30, // Tab
        16 => 0x0C, // Q
        17 => 0x0D, // W
        18 => 0x0E, // E
        19 => 0x0F, // R
        20 => 0x11, // T
        21 => 0x10, // Y
        22 => 0x20, // U
        23 => 0x22, // I
        24 => 0x1F, // O
        25 => 0x23, // P
        26 => 0x21, // [
        27 => 0x1E, // ]
        28 => 0x24, // Enter
        29 => 0x3B, // LCtrl
        30 => 0x00, // A
        31 => 0x01, // S
        32 => 0x02, // D
        33 => 0x03, // F
        34 => 0x05, // G
        35 => 0x04, // H
        36 => 0x26, // J
        37 => 0x28, // K
        38 => 0x25, // L
        39 => 0x29, // ;
        40 => 0x27, // '
        41 => 0x32, // `
        42 => 0x38, // LShift
        43 => 0x2A, // \
        44 => 0x06, // Z
        45 => 0x07, // X
        46 => 0x08, // C
        47 => 0x09, // V
        48 => 0x0B, // B
        49 => 0x2D, // N
        50 => 0x2E, // M
        51 => 0x2B, // ,
        52 => 0x2F, // .
        53 => 0x2C, // /
        54 => 0x3C, // RShift
        56 => 0x3A, // LAlt
        57 => 0x31, // Space
        58 => 0x39, // CapsLock
        _ => return None,
    })
}

/// Key category for Smart Randomization (keeps Space, Enter, Backspace, Shift distinct!).
#[inline(always)]
pub fn key_category(code: u16) -> KeyCategory {
    match code {
        0x31 => KeyCategory::Space,
        0x24 | 0x4C => KeyCategory::Enter,
        0x33 | 0x75 => KeyCategory::Backspace,
        0x36 | 0x37 | 0x38 | 0x39 | 0x3A | 0x3B | 0x3C | 0x3D | 0x3E | 0x30 => {
            KeyCategory::Modifier
        }
        0x7B | 0x7C | 0x7D | 0x7E | 0x73 | 0x74 | 0x77 | 0x79 | 0x35 => KeyCategory::Navigation,
        _ => KeyCategory::AlphaNum,
    }
}

/// Physical horizontal keyboard position in [-1.0 (far left), +1.0 (far right)]
/// for natural stereo spatialization on headphones/speakers.
#[inline(always)]
pub fn key_spatial_x(code: u16) -> f32 {
    match code {
        // Leftmost column
        0x35 | 0x32 | 0x30 | 0x39 | 0x38 | 0x3B => -0.90,
        0x12 | 0x0C | 0x00 | 0x06 | 0x3A => -0.75,
        0x13 | 0x0D | 0x01 | 0x07 | 0x37 => -0.58,
        0x14 | 0x0E | 0x02 | 0x08 => -0.40,
        0x15 | 0x0F | 0x03 | 0x09 => -0.22,
        0x17 | 0x11 | 0x05 | 0x0B => -0.06,
        // Center
        0x31 => 0.0,
        // Right of center
        0x16 | 0x10 | 0x04 | 0x2D => 0.10,
        0x1A | 0x20 | 0x26 | 0x2E => 0.28,
        0x1C | 0x22 | 0x28 | 0x2B | 0x36 => 0.45,
        0x19 | 0x1F | 0x25 | 0x2F | 0x3D => 0.62,
        0x1D | 0x23 | 0x29 | 0x2C => 0.76,
        // Far right
        0x1B | 0x18 | 0x21 | 0x1E | 0x27 | 0x2A | 0x33 | 0x24 | 0x3C | 0x3E => 0.88,
        0x7B | 0x7C | 0x7D | 0x7E => 0.92,
        _ => 0.0,
    }
}

/// Physical keyboard acoustic signature for a key:
/// Returns `(pitch_offset, gain_offset)` representing:
/// 1. Keycap mass & stabilizer bar (Spacebar deeper, Enter/Backspace/Shift medium-deep)
/// 2. Plate flex vs rigid case-wall coupling (center keys warmer, perimeter/edge keys tighter)
/// 3. Deterministic per-key micro-fingerprint so every letter key is subtly unique yet repeatable!
///
/// `has_dedicated_sample`: if true (e.g. pack already recorded a dedicated Space/Enter),
/// we soften the macro stabilizer shift so we don't double-pitch an already-recorded spacebar.
#[inline(always)]
pub fn key_acoustic_profile(code: u16, has_dedicated_sample: bool) -> (f32, f32) {
    // 1. Macro keycap mass & stabilizer resonance
    let (macro_pitch, macro_gain) = match key_category(code) {
        KeyCategory::Space => {
            if has_dedicated_sample {
                (-0.015, 0.04)
            } else {
                (-0.105, 0.10) // 6.25u heavy stabilized spacebar
            }
        }
        KeyCategory::Enter => {
            if has_dedicated_sample {
                (-0.01, 0.02)
            } else {
                (-0.065, 0.06)
            }
        }
        KeyCategory::Backspace => {
            if has_dedicated_sample {
                (-0.01, 0.02)
            } else {
                (-0.055, 0.04)
            }
        }
        KeyCategory::Modifier => {
            // Edge modifiers (Tab, Caps, Shift, Ctrl, Alt, Meta): heavier keycaps coupled to case rim
            let specific = match code {
                0x38 | 0x3C => -0.050, // Shift (wide 2.25u/2.75u)
                0x39 => -0.038,        // CapsLock (1.75u)
                0x30 => -0.030,        // Tab (1.5u)
                0x37 | 0x36 => -0.042, // Command / Meta (1.25u bottom rim)
                0x3A | 0x3D => -0.032, // Option / Alt
                _ => -0.045,           // Control (corner wall!)
            };
            (specific, -0.04)
        }
        KeyCategory::Navigation => (0.028, -0.06), // Tight corner/top-edge keys (Esc, Arrows)
        KeyCategory::AlphaNum => {
            // 2. Plate center-to-edge stiffness gradient
            // Center keys (|x| < 0.35) sit over the flexing middle of the plate -> slightly deeper/warmer
            // Perimeter keys (|x| > 0.65) sit near rigid case walls/standoffs -> tighter/higher
            let edge = key_spatial_x(code).abs(); // 0.0 (center) .. 0.92 (edge)
            let plate_pitch = (edge - 0.38) * 0.068; // -2.6% center .. +3.7% outer edge
            let plate_gain = (0.4 - edge) * 0.06;    // center slightly fuller
            (plate_pitch, plate_gain)
        }
    };

    // 3. Deterministic per-key switch fingerprint (±3.8% repeatable signature so A, S, D, F, G
    //    each sound consistently like themselves, yet audibly distinct from neighboring keys!)
    let h = ((code as u32).wrapping_mul(2654435761) >> 24) as f32 / 255.0; // [0.0, 1.0]
    let fingerprint_pitch = (h * 2.0 - 1.0) * 0.038;

    (macro_pitch + fingerprint_pitch, macro_gain)
}
