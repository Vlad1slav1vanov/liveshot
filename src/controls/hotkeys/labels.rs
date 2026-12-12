use super::NativeKeys;
use global_hotkey::hotkey::{Code, HotKey, Modifiers};

impl NativeKeys {
    pub(crate) fn modifier_preview(state: winit::keyboard::ModifiersState) -> String {
        let mut mods = Modifiers::empty();
        mods.set(Modifiers::CONTROL, state.control_key());
        mods.set(Modifiers::ALT, state.alt_key());
        mods.set(Modifiers::SHIFT, state.shift_key());
        mods.set(Modifiers::META, state.super_key());
        format_chord(mods, None, cfg!(target_os = "macos"), true)
    }

    pub(crate) fn display_name(value: &str) -> Option<String> {
        value.parse::<HotKey>().ok().map(shortcut_label)
    }

    pub fn label(&self, index: usize) -> String {
        self.keys[index]
            .map(shortcut_label)
            .unwrap_or_else(|| "Не назначено".into())
    }
}

pub(super) fn shortcut_label(key: HotKey) -> String {
    format_chord(key.mods, Some(key.key), cfg!(target_os = "macos"), true)
}

fn format_chord(modifiers: Modifiers, key: Option<Code>, mac: bool, symbols: bool) -> String {
    let labels = if mac && symbols {
        ["⌃", "⌥", "⇧", "⌘"]
    } else if mac {
        ["Ctrl", "Option", "Shift", "Cmd"]
    } else {
        [
            "Ctrl",
            "Alt",
            "Shift",
            if cfg!(target_os = "linux") {
                "Meta"
            } else {
                "Win"
            },
        ]
    };
    let mut keys = [
        Modifiers::CONTROL,
        Modifiers::ALT,
        Modifiers::SHIFT,
        Modifiers::META,
    ]
    .into_iter()
    .zip(labels)
    .filter_map(|(flag, label)| modifiers.contains(flag).then_some(label))
    .collect::<Vec<_>>();
    let name;
    if let Some(code) = key {
        name = code.to_string();
        let label = match code {
            Code::ArrowLeft => {
                if symbols {
                    "←"
                } else {
                    "Влево"
                }
            }
            Code::ArrowRight => {
                if symbols {
                    "→"
                } else {
                    "Вправо"
                }
            }
            Code::ArrowUp => {
                if symbols {
                    "↑"
                } else {
                    "Вверх"
                }
            }
            Code::ArrowDown => {
                if symbols {
                    "↓"
                } else {
                    "Вниз"
                }
            }
            Code::Space => "Пробел",
            Code::Escape => "Esc",
            Code::PageUp => "Page Up",
            Code::PageDown => "Page Down",
            Code::PrintScreen => "Print Screen",
            Code::ScrollLock => "Scroll Lock",
            Code::CapsLock => "Caps Lock",
            Code::NumLock => "Num Lock",
            Code::Minus => "-",
            Code::Equal => "=",
            Code::Comma => ",",
            Code::Period => ".",
            Code::Slash => "/",
            Code::Backslash => "\\",
            Code::Quote => "'",
            Code::BracketLeft => "[",
            Code::BracketRight => "]",
            Code::Semicolon => ";",
            Code::Backquote => "\x60",
            Code::NumpadAdd => "Num +",
            Code::NumpadSubtract => "Num -",
            Code::NumpadMultiply => "Num *",
            Code::NumpadDivide => "Num /",
            Code::NumpadDecimal => "Num .",
            Code::NumpadEnter => "Num Enter",
            Code::NumpadEqual => "Num =",
            Code::NumpadComma => "Num ,",
            Code::MediaTrackNext => "Следующий трек",
            Code::MediaTrackPrevious => "Предыдущий трек",
            Code::MediaPlayPause => "Пуск/пауза",
            Code::MediaStop => "Стоп",
            Code::AudioVolumeDown => "Тише",
            Code::AudioVolumeUp => "Громче",
            Code::AudioVolumeMute => "Без звука",
            _ if name.starts_with("Numpad") => {
                let label = format!("Num {}", &name[6..]);
                keys.push(&label);
                return keys.join(if mac && symbols { "" } else { " + " });
            }
            _ => name
                .strip_prefix("Key")
                .or_else(|| name.strip_prefix("Digit"))
                .unwrap_or(&name),
        };
        keys.push(label);
    }
    keys.join(if mac && symbols { "" } else { " + " })
}

#[test]
fn physical_keys_have_layout_independent_names_on_both_platforms() {
    for (binding, windows, mac) in [
        ("Control+Alt+KeyR", "Ctrl + Alt + R", "⌃⌥R"),
        ("Shift+Digit9", "Shift + 9", "⇧9"),
        ("Control+Numpad9", "Ctrl + Num 9", "⌃Num 9"),
        ("Alt+ArrowLeft", "Alt + ←", "⌥←"),
        ("Shift+Space", "Shift + Пробел", "⇧Пробел"),
        ("Shift+F8", "Shift + F8", "⇧F8"),
    ] {
        let key: HotKey = binding.parse().unwrap();
        assert_eq!(format_chord(key.mods, Some(key.key), false, true), windows);
        assert_eq!(format_chord(key.mods, Some(key.key), true, true), mac);
    }
    let key: HotKey = "Super+Shift+KeyR".parse().unwrap();
    assert_eq!(format_chord(key.mods, Some(key.key), true, true), "⇧⌘R");
    assert_eq!(
        format_chord(key.mods, Some(key.key), true, false),
        "Shift + Cmd + R"
    );
    assert_eq!(
        format_chord(key.mods, Some(Code::ArrowLeft), true, false),
        "Shift + Cmd + Влево"
    );
    assert_eq!(format_chord(key.mods, None, true, true), "⇧⌘");
    assert_eq!(format_chord(Modifiers::empty(), None, true, true), "");
}
