use std::collections::HashSet;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use emu_library::SystemKind;
use emu_runtime::{InputBackend, InputFrame, JoypadButton, MAX_PORTS};
use winit::keyboard::KeyCode;

use crate::lang::{Lang, Message, Tr};

/// Which physical pad a game uses; picks the default layout and the button names shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PadStyle {
    MegaDrive,
    MasterSystem,
    GameGear,
    Snes,
    GameBoy,
    Nes,
    /// Game Boy Advance (design v6.0 §3.5): SNES pad without X / Y.
    Gba,
    /// PlayStation pad (7.0, design §3.5): pcsx_rearmed, swanstation, mednafen_psx; `.pbp`.
    PlayStation,
    /// 3DO pad (7.0): opera.
    ThreeDo,
    Generic,
}

impl PadStyle {
    /// Style implied by the core alone (a multi-system core gets its main system).
    pub fn from_core_id(core_id: &str) -> Self {
        match core_id {
            "genesis_plus_gx" | "picodrive" => Self::MegaDrive,
            "snes9x" | "bsnes" | "mesen-s" => Self::Snes,
            "gambatte" | "sameboy" | "mgba_gb" => Self::GameBoy,
            "mgba" => Self::Gba,
            "pcsx_rearmed" | "swanstation" | "mednafen_psx" => Self::PlayStation,
            "opera" => Self::ThreeDo,
            "nestopia" | "fceumm" | "mesen" | "quicknes" => Self::Nes,
            _ => Self::Generic,
        }
    }

    /// Style implied by a content file extension (case-insensitive, no dot), if it is unambiguous
    /// enough to override the core.
    pub fn from_extension(ext: &str) -> Option<Self> {
        match ext.to_ascii_lowercase().as_str() {
            "sms" => Some(Self::MasterSystem),
            "gg" => Some(Self::GameGear),
            "gb" | "gbc" => Some(Self::GameBoy),
            "gba" => Some(Self::Gba),
            "nes" | "fds" | "unf" | "unif" => Some(Self::Nes),
            "md" | "gen" | "bin" | "smd" | "32x" => Some(Self::MegaDrive),
            "sfc" | "smc" => Some(Self::Snes),
            "pbp" => Some(Self::PlayStation),
            _ => None,
        }
    }

    /// Style for `core_id` playing `content`: the content extension (for a `.zip` or a `.7z`, the first entry
    /// with a known extension), else the core's own style. `.bin` is ambiguous, so it only counts
    /// when the core itself does not point at another system.
    pub fn detect(core_id: &str, content: &Path) -> Self {
        let core_style = Self::from_core_id(core_id);
        let ext = content
            .extension()
            .map(|e| e.to_string_lossy().into_owned())
            .unwrap_or_default();
        let from_ext = if ext.eq_ignore_ascii_case("zip") {
            zip_entry_names(content)
                .iter()
                .find_map(|n| Self::from_extension(n.rsplit_once('.')?.1))
        } else if ext.eq_ignore_ascii_case("7z") {
            crate::sevenz_names::extensions(content)
                .all
                .iter()
                .find_map(|e| Self::from_extension(e))
        } else {
            Self::from_extension(&ext)
        };
        match from_ext {
            Some(Self::MegaDrive)
                if ext.eq_ignore_ascii_case("bin")
                    && !matches!(core_style, Self::MegaDrive | Self::Generic) =>
            {
                core_style
            }
            Some(style) => style,
            None => core_style,
        }
    }

    /// Key of the `[input.keyboard.<profile>]` table: the core id, plus a suffix when the system
    /// is not the core's main one (genesis_plus_gx on a Master System game), so each system keeps
    /// its own layout.
    pub fn profile_key(self, core_id: &str) -> String {
        if self == Self::from_core_id(core_id) {
            core_id.to_owned()
        } else {
            format!("{core_id}-{}", self.slug())
        }
    }

    /// Style of `system` played with `core_id` (design 8.0 §2.5, ADR 0025 §11). A custom system gets the generic
    /// pad whatever the core; an official one the main style of the core (the content may refine it, see `detect`).
    pub fn for_system(system: &emu_library::SystemInfo, core_id: &str) -> Self {
        if system.is_custom() {
            Self::Generic
        } else {
            Self::from_core_id(core_id)
        }
    }

    fn slug(self) -> &'static str {
        match self {
            Self::MegaDrive => "md",
            Self::MasterSystem => "sms",
            Self::GameGear => "gg",
            Self::Snes => "snes",
            Self::GameBoy => "gb",
            Self::Nes => "nes",
            Self::Gba => "gba",
            Self::PlayStation => "ps",
            Self::ThreeDo => "3do",
            Self::Generic => "generic",
        }
    }

    /// Name of a libretro button on this system's pad.
    pub fn button_name(self, l: Lang, button: JoypadButton) -> &'static str {
        use JoypadButton as B;
        match (self, button) {
            (_, B::Up) => Tr::new("Haut", "Up").get(l),
            (_, B::Down) => Tr::new("Bas", "Down").get(l),
            (_, B::Left) => Tr::new("Gauche", "Left").get(l),
            (_, B::Right) => Tr::new("Droite", "Right").get(l),
            (Self::MasterSystem, B::Start) => "Pause",
            (Self::ThreeDo, B::Start) => "P",
            (_, B::Start) => "Start",
            // 3DO pad: face buttons A, B, C (libretro Y, B, A), P = play / pause, X = stop.
            (Self::ThreeDo, B::Y) => "A",
            (Self::ThreeDo, B::B) => "B",
            (Self::ThreeDo, B::A) => "C",
            (Self::ThreeDo, B::Select) => "X",
            (Self::MegaDrive, B::Select) => "Mode",
            (Self::MegaDrive, B::Y) => "A",
            (Self::MegaDrive, B::B) => "B",
            (Self::MegaDrive, B::A) => "C",
            (Self::MegaDrive, B::L) => "X",
            (Self::MegaDrive, B::X) => "Y",
            (Self::MegaDrive, B::R) => "Z",
            // genesis_plus_gx two-button pad: libretro B = button 1, A = button 2.
            (Self::MasterSystem | Self::GameGear, B::B) => "1",
            (Self::MasterSystem | Self::GameGear, B::A) => "2",
            (_, B::Select) => "Select",
            (_, B::A) => "A",
            (_, B::B) => "B",
            (_, B::X) => "X",
            (_, B::Y) => "Y",
            (_, B::L) => "L",
            (_, B::R) => "R",
            (_, B::L2) => "L2",
            (_, B::R2) => "R2",
            (_, B::L3) => "L3",
            (_, B::R3) => "R3",
        }
    }

    /// Buttons listed on the key screen, in display order.
    pub fn buttons(self) -> &'static [JoypadButton] {
        use JoypadButton as B;
        match self {
            // MD A, B, C, X, Y, Z, Mode.
            Self::MegaDrive => &[
                B::Up,
                B::Down,
                B::Left,
                B::Right,
                B::Start,
                B::Select,
                B::Y,
                B::B,
                B::A,
                B::L,
                B::X,
                B::R,
            ],
            Self::MasterSystem | Self::GameGear => {
                &[B::Up, B::Down, B::Left, B::Right, B::Start, B::B, B::A]
            }

            Self::GameBoy | Self::Nes => &[
                B::Up,
                B::Down,
                B::Left,
                B::Right,
                B::Start,
                B::Select,
                B::A,
                B::B,
            ],
            Self::Snes => &[
                B::Up,
                B::Down,
                B::Left,
                B::Right,
                B::Start,
                B::Select,
                B::A,
                B::B,
                B::X,
                B::Y,
                B::L,
                B::R,
            ],
            Self::Gba => &[
                B::Up,
                B::Down,
                B::Left,
                B::Right,
                B::Start,
                B::Select,
                B::A,
                B::B,
                B::L,
                B::R,
            ],
            Self::PlayStation => &[
                B::Up,
                B::Down,
                B::Left,
                B::Right,
                B::Start,
                B::Select,
                B::A,
                B::B,
                B::X,
                B::Y,
                B::L,
                B::R,
                B::L2,
                B::R2,
            ],
            Self::ThreeDo => &[
                B::Up,
                B::Down,
                B::Left,
                B::Right,
                B::Start,
                B::Select,
                B::Y,
                B::B,
                B::A,
                B::L,
                B::R,
            ],
            Self::Generic => &[
                B::Up,
                B::Down,
                B::Left,
                B::Right,
                B::Start,
                B::Select,
                B::A,
                B::B,
                B::X,
                B::Y,
                B::L,
                B::R,
                B::L2,
                B::R2,
                B::L3,
                B::R3,
            ],
        }
    }

    /// One line per binding for the startup log, e.g. `Z=B`.
    pub fn describe(self, map: &KeyMap) -> String {
        let line = |l| {
            map.bindings()
                .iter()
                .map(|(k, p, b)| format!("P{}:{:?}={}", p + 1, k, self.button_name(l, *b)))
                .collect::<Vec<_>>()
                .join(" ")
        };
        Message::new(line).log().to_owned()
    }
}

/// Entry names of a zip archive (central directory only; empty on any error or Zip64).
fn zip_entry_names(path: &Path) -> Vec<String> {
    fn read(path: &Path) -> Option<Vec<String>> {
        const MAX_DIR: u64 = 4 << 20;
        let u16_at = |b: &[u8], i: usize| usize::from(u16::from_le_bytes([b[i], b[i + 1]]));
        let u32_at = |b: &[u8], i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
        let mut f = File::open(path).ok()?;
        let len = f.metadata().ok()?.len();
        let tail_len = len.min(22 + 65535);
        f.seek(SeekFrom::Start(len - tail_len)).ok()?;
        let mut tail = vec![0; usize::try_from(tail_len).ok()?];
        f.read_exact(&mut tail).ok()?;
        let eocd = tail.windows(4).rposition(|w| w == b"PK\x05\x06")?;
        let eocd = tail.get(eocd..eocd + 22)?;
        let (dir_size, dir_off) = (u64::from(u32_at(eocd, 12)), u64::from(u32_at(eocd, 16)));
        if dir_size > MAX_DIR {
            return None;
        }
        f.seek(SeekFrom::Start(dir_off)).ok()?;
        let mut dir = vec![0; usize::try_from(dir_size).ok()?];
        f.read_exact(&mut dir).ok()?;
        let (mut names, mut i) = (Vec::new(), 0);
        while dir.get(i..i + 46).is_some_and(|h| &h[..4] == b"PK\x01\x02") {
            let (n, extra, comment) = (
                u16_at(&dir, i + 28),
                u16_at(&dir, i + 30),
                u16_at(&dir, i + 32),
            );
            let name = dir.get(i + 46..i + 46 + n)?;
            names.push(String::from_utf8_lossy(name).into_owned());
            i += 46 + n + extra + comment;
        }
        Some(names)
    }
    read(path).unwrap_or_default()
}

/// Key of the keyboard profile and of the learned gamepad bindings (`[input.gamepad.bindings.<key>]`, 7.2) for
/// `system` played with `core_id` (design 8.0 §2.5, A5): a custom system gives `<core>@<id>`; an official one
/// gives exactly `PadStyle::profile_key`.
pub fn profile_key_for(system: &emu_library::SystemInfo, style: PadStyle, core_id: &str) -> String {
    if system.is_custom() {
        format!("{core_id}@{}", system.id)
    } else {
        style.profile_key(core_id)
    }
}

/// Profiles of computer cores (Atari ST, Amiga, PC, CPC, C64): the keyboard belongs to the emulated machine, so their joystick
/// layout is small and the shared `"default"` profile never applies. So is `<core>@<id>` of a computer the player added.
pub fn is_computer_profile(profile: &str) -> bool {
    let added = || {
        let id = profile.split_once('@')?.1;
        emu_library::system(id).filter(|s| s.is_custom() && s.kind == SystemKind::Computer)
    };
    matches!(
        profile,
        "hatari"
            | "hatarib"
            | "hatari2014"
            | "puae"
            | "puae2021"
            | "dosbox_pure"
            | "cap32"
            | "vice_x64"
            | "vice_x64sc"
    ) || added().is_some()
}

/// Physical key → (port, libretro button). Serialized by key/button names (see `config.rs`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KeyMap {
    bindings: Vec<(KeyCode, usize, JoypadButton)>,
}

/// Keys reserved for the Ctrl / Alt shortcuts (never bindable to a game button).
pub fn is_modifier_key(key: KeyCode) -> bool {
    matches!(
        key,
        KeyCode::ControlLeft
            | KeyCode::ControlRight
            | KeyCode::AltLeft
            | KeyCode::AltRight
            | KeyCode::SuperLeft
            | KeyCode::SuperRight
    )
}

impl KeyMap {
    pub fn new(bindings: Vec<(KeyCode, usize, JoypadButton)>) -> Self {
        Self { bindings }
    }

    /// Built-in layout for a pad style.
    pub fn default_for(style: PadStyle) -> Self {
        match style {
            PadStyle::MegaDrive => Self::genesis_default(),
            PadStyle::MasterSystem | PadStyle::GameGear => Self::sega_8bit_default(),
            PadStyle::GameBoy | PadStyle::Nes => Self::nintendo_8bit_default(),
            PadStyle::Snes => Self::snes_default(),
            PadStyle::Gba => Self::gba_default(),
            PadStyle::PlayStation => Self::playstation_default(),
            PadStyle::ThreeDo => Self::threedo_default(),
            PadStyle::Generic => Self::generic_default(),
        }
    }

    /// D-pad on the left hand (physical W/A/S/D, i.e. Z/Q/S/D on AZERTY) plus the arrows, Enter =
    /// Start, Right Shift = Select/Mode. Laptops often lack arrows or force Fn combinations.
    fn left_hand_base(select: bool) -> Vec<(KeyCode, usize, JoypadButton)> {
        use JoypadButton as B;
        use KeyCode as K;
        let mut v = vec![
            (K::KeyW, 0, B::Up),
            (K::KeyS, 0, B::Down),
            (K::KeyA, 0, B::Left),
            (K::KeyD, 0, B::Right),
            (K::ArrowUp, 0, B::Up),
            (K::ArrowDown, 0, B::Down),
            (K::ArrowLeft, 0, B::Left),
            (K::ArrowRight, 0, B::Right),
            (K::Enter, 0, B::Start),
        ];
        if select {
            v.push((K::ShiftRight, 0, B::Select));
        }
        v
    }

    fn with_faces(select: bool, faces: &[(KeyCode, JoypadButton)]) -> Self {
        let mut v = Self::left_hand_base(select);
        v.extend(faces.iter().map(|(k, b)| (*k, 0, *b)));
        Self::new(v)
    }

    /// Port 0, genesis_plus_gx layout. The core maps libretro buttons onto the Mega Drive pad
    /// as Y -> A, B -> B, A -> C, Start -> Start (verified headless on the 240p Test Suite).
    /// 6-button pad (not enabled by default in the core): L -> X, X -> Y, R -> Z, Select -> Mode.
    ///
    /// Keys: WASD (+ arrows) = D-pad; bottom row J/K/L = MD A/B/C; top row U/I/O = MD X/Y/Z;
    /// Enter = Start, Right Shift = Mode.
    pub fn genesis_default() -> Self {
        use JoypadButton as B;
        use KeyCode as K;
        Self::with_faces(
            true,
            &[
                (K::KeyJ, B::Y),
                (K::KeyK, B::B),
                (K::KeyL, B::A),
                (K::KeyU, B::L),
                (K::KeyI, B::X),
                (K::KeyO, B::R),
            ],
        )
    }

    /// Port 0, Master System / Game Gear (genesis_plus_gx). Libretro B = button 1 (confirms in
    /// the Game Gear menus, verified headless), A = button 2: J = 1, K = 2. Enter = Start (Game
    /// Gear) or the console's Pause (Master System; the core's INPUT_START, not verified).
    pub fn sega_8bit_default() -> Self {
        use JoypadButton as B;
        use KeyCode as K;
        Self::with_faces(false, &[(K::KeyJ, B::B), (K::KeyK, B::A)])
    }

    /// Port 0, Game Boy / NES: libretro A and B are the real A and B, laid out like the SNES
    /// pad's right hand (J = B, K = A). Enter = Start, Right Shift = Select.
    pub fn nintendo_8bit_default() -> Self {
        use JoypadButton as B;
        use KeyCode as K;
        Self::with_faces(true, &[(K::KeyJ, B::B), (K::KeyK, B::A)])
    }

    /// Port 0, SNES layout (snes9x, bsnes, mesen-s: libretro buttons are the SNES buttons).
    /// Right hand, physical pad shape: bottom row J = B, K = A (right of B), upper row U = Y,
    /// I = X; shoulders O = L, L = R.
    pub fn snes_default() -> Self {
        use JoypadButton as B;
        use KeyCode as K;
        Self::with_faces(
            true,
            &[
                (K::KeyJ, B::B),
                (K::KeyK, B::A),
                (K::KeyU, B::Y),
                (K::KeyI, B::X),
                (K::KeyO, B::L),
                (K::KeyL, B::R),
            ],
        )
    }

    /// Port 0, Game Boy Advance layout (mgba; design v6.0 §3.5): the SNES layout without X / Y — J = B, K = A,
    /// O = L, L = R, Enter = Start, Right Shift = Select, WASD (ZQSD on AZERTY) + arrows.
    pub fn gba_default() -> Self {
        use JoypadButton as B;
        use KeyCode as K;
        Self::with_faces(
            true,
            &[
                (K::KeyJ, B::B),
                (K::KeyK, B::A),
                (K::KeyO, B::L),
                (K::KeyL, B::R),
            ],
        )
    }

    /// Port 0, PlayStation layout (design v7.0 §3.5): SNES layout (J = cross, K = circle, U = square, I = triangle,
    /// O = L1, L = R1) plus L2 = N, R2 = M; L3 / R3 unbound. P (pause) is taken by a global hotkey, hence N;
    /// M only clashes with a host-key shortcut (mouse capture).
    pub fn playstation_default() -> Self {
        use JoypadButton as B;
        use KeyCode as K;
        Self::with_faces(
            true,
            &[
                (K::KeyJ, B::B),
                (K::KeyK, B::A),
                (K::KeyU, B::Y),
                (K::KeyI, B::X),
                (K::KeyO, B::L),
                (K::KeyL, B::R),
                (K::KeyN, B::L2),
                (K::KeyM, B::R2),
            ],
        )
    }

    /// Port 0, 3DO layout: U = A, J = B, K = C, O = L, L = R, Enter = P, Right Shift = X.
    /// Libretro buttons as opera reads them: A = Y, B = B, C = A, L / R, P = Start, X = Select.
    pub fn threedo_default() -> Self {
        use JoypadButton as B;
        use KeyCode as K;
        Self::with_faces(
            true,
            &[
                (K::KeyU, B::Y),
                (K::KeyJ, B::B),
                (K::KeyK, B::A),
                (K::KeyO, B::L),
                (K::KeyL, B::R),
            ],
        )
    }

    /// Built-in layout of a keyboard profile: computer cores (joystick mode) get [`KeyMap::computer_default`],
    /// the others the layout of their pad style.
    pub fn builtin_for(profile: &str, style: PadStyle) -> Self {
        if is_computer_profile(profile) {
            Self::computer_default()
        } else {
            Self::default_for(style)
        }
    }

    /// Port 0, joystick of a computer in « joystick » mode: as few keys as possible are taken from the emulated
    /// keyboard. WASD (Z/Q/S/D on AZERTY) and the arrows move, J fires, K = second button.
    pub fn computer_default() -> Self {
        use JoypadButton as B;
        use KeyCode as K;
        Self::new(vec![
            (K::KeyW, 0, B::Up),
            (K::KeyS, 0, B::Down),
            (K::KeyA, 0, B::Left),
            (K::KeyD, 0, B::Right),
            (K::ArrowUp, 0, B::Up),
            (K::ArrowDown, 0, B::Down),
            (K::ArrowLeft, 0, B::Left),
            (K::ArrowRight, 0, B::Right),
            (K::KeyJ, 0, B::B),
            (K::KeyK, 0, B::A),
        ])
    }

    /// Port 0, plain RetroPad for unknown cores: the SNES layout plus E/R = L2/R2 and
    /// F/G = L3/R3 for PlayStation-like cores.
    pub fn generic_default() -> Self {
        use JoypadButton as B;
        use KeyCode as K;
        let mut map = Self::snes_default();
        map.bind(K::KeyE, 0, B::L2);
        map.bind(K::KeyR, 0, B::R2);
        map.bind(K::KeyF, 0, B::L3);
        map.bind(K::KeyG, 0, B::R3);
        map
    }

    /// True if a Ctrl / Alt / Super key is bound to a game button (old profiles): Ctrl/Alt shortcuts must then
    /// stay off, or they would fire alongside the game button.
    pub fn binds_modifier(&self) -> bool {
        self.bindings.iter().any(|(k, _, _)| is_modifier_key(*k))
    }

    pub fn bindings(&self) -> &[(KeyCode, usize, JoypadButton)] {
        &self.bindings
    }

    /// Binds `key`; one key carries one binding, so any previous binding of that key is replaced.
    pub fn bind(&mut self, key: KeyCode, port: usize, button: JoypadButton) {
        self.unbind(key);
        self.bindings.push((key, port, button));
    }

    /// Removes the binding of `key`; returns whether there was one.
    pub fn unbind(&mut self, key: KeyCode) -> bool {
        let before = self.bindings.len();
        self.bindings.retain(|(k, _, _)| *k != key);
        self.bindings.len() != before
    }

    /// Keys currently bound to (`port`, `button`), in binding order.
    pub fn keys_for(&self, port: usize, button: JoypadButton) -> Vec<KeyCode> {
        self.bindings
            .iter()
            .filter(|(_, p, b)| *p == port && *b == button)
            .map(|(k, _, _)| *k)
            .collect()
    }
}

/// Keyboard `InputBackend` fed with winit key events.
#[derive(Debug, Clone)]
pub struct KeyboardInput {
    map: KeyMap,
    held: HashSet<KeyCode>,
}

impl KeyboardInput {
    pub fn new(map: KeyMap) -> Self {
        Self {
            map,
            held: HashSet::new(),
        }
    }

    /// The key drives a pad button (joystick mode of computers routes on this).
    pub fn binds(&self, key: KeyCode) -> bool {
        self.map.bindings.iter().any(|(k, _, _)| *k == key)
    }

    /// Records a key transition; returns `true` if the key is bound (event consumed).
    pub fn handle_key(&mut self, key: KeyCode, pressed: bool) -> bool {
        if !self.map.bindings.iter().any(|(k, _, _)| *k == key) {
            return false;
        }
        if pressed {
            self.held.insert(key);
        } else {
            self.held.remove(&key);
        }
        true
    }

    /// Releases every key (window focus lost).
    pub fn release_all(&mut self) {
        self.held.clear();
    }
}

impl InputBackend for KeyboardInput {
    fn poll(&mut self, _frame_index: u64, state: &mut InputFrame) {
        for (key, port, button) in &self.map.bindings {
            if *port < MAX_PORTS && self.held.contains(key) {
                state.pads[*port].set(*button, true);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    const ALL_STYLES: [PadStyle; 10] = [
        PadStyle::MegaDrive,
        PadStyle::MasterSystem,
        PadStyle::GameGear,
        PadStyle::Snes,
        PadStyle::GameBoy,
        PadStyle::Nes,
        PadStyle::Gba,
        PadStyle::PlayStation,
        PadStyle::ThreeDo,
        PadStyle::Generic,
    ];

    /// Minimal zip: central directory + end record only (all `zip_entry_names` reads).
    fn fake_zip(names: &[&str]) -> Vec<u8> {
        let mut dir = Vec::new();
        for n in names {
            let mut h = vec![0u8; 46];
            h[..4].copy_from_slice(b"PK\x01\x02");
            h[28..30].copy_from_slice(&(n.len() as u16).to_le_bytes());
            dir.extend(h);
            dir.extend(n.as_bytes());
        }
        let mut out = dir.clone();
        let mut e = vec![0u8; 22];
        e[..4].copy_from_slice(b"PK\x05\x06");
        e[10..12].copy_from_slice(&(names.len() as u16).to_le_bytes());
        e[12..16].copy_from_slice(&(dir.len() as u32).to_le_bytes());
        out.extend(e);
        out
    }

    #[test]
    fn style_from_content_extension() {
        let d = |core: &str, file: &str| PadStyle::detect(core, Path::new(file));
        assert_eq!(d("genesis_plus_gx", "a.sms"), PadStyle::MasterSystem);
        assert_eq!(d("genesis_plus_gx", "a.GG"), PadStyle::GameGear);
        assert_eq!(d("genesis_plus_gx", "a.md"), PadStyle::MegaDrive);
        assert_eq!(d("genesis_plus_gx", "a.smd"), PadStyle::MegaDrive);
        assert_eq!(d("x", "a.gbc"), PadStyle::GameBoy);
        assert_eq!(d("x", "a.gb"), PadStyle::GameBoy);
        for e in ["nes", "fds", "unf"] {
            let file = format!("a.{e}");
            assert_eq!(d("x", &file), PadStyle::Nes);
        }
        assert_eq!(d("x", "a.sfc"), PadStyle::Snes);
        assert_eq!(d("x", "a.smc"), PadStyle::Snes);
        // Unknown extension: the core decides. `.bin` does not override a SNES core.
        assert_eq!(d("snes9x", "a.rom"), PadStyle::Snes);
        assert_eq!(d("snes9x", "a.bin"), PadStyle::Snes);
        assert_eq!(d("x", "a.bin"), PadStyle::MegaDrive);
        assert_eq!(d("x", "a.rom"), PadStyle::Generic);
    }

    #[test]
    fn style_from_zip_entry() {
        let dir = tempfile::tempdir().unwrap();
        let write = |name: &str, entries: &[&str]| {
            let p = dir.path().join(name);
            std::fs::write(&p, fake_zip(entries)).unwrap();
            p
        };
        let sms = write("a.zip", &["readme.txt", "Game.SMS"]);
        assert_eq!(
            PadStyle::detect("genesis_plus_gx", &sms),
            PadStyle::MasterSystem
        );
        let none = write("b.zip", &["readme.txt"]);
        assert_eq!(
            PadStyle::detect("genesis_plus_gx", &none),
            PadStyle::MegaDrive
        );
        let bad = dir.path().join("c.zip");
        std::fs::write(&bad, b"not a zip").unwrap();
        assert_eq!(PadStyle::detect("snes9x", &bad), PadStyle::Snes);
        assert_eq!(
            PadStyle::detect("snes9x", &dir.path().join("missing.zip")),
            PadStyle::Snes
        );
    }

    #[test]
    fn style_from_7z_entry() {
        let dir = crate::test_dir::TestDir::new();
        let style = |core: &str, name: &str| {
            let path = dir.path().join("a.7Z");
            let files: [(&str, &[u8]); 2] = [("readme.txt", b"x"), (name, b"rom")];
            crate::test_archive::write_7z(&path, &files);
            PadStyle::detect(core, &path)
        };
        assert_eq!(style("genesis_plus_gx", "Game.SMS"), PadStyle::MasterSystem);
        assert_eq!(style("genesis_plus_gx", "d/Game.gg"), PadStyle::GameGear);
        assert_eq!(style("genesis_plus_gx", "b.txt"), PadStyle::MegaDrive);
        let bad = dir.path().join("bad.7z");
        std::fs::write(&bad, b"not a 7z").unwrap();
        assert_eq!(PadStyle::detect("snes9x", &bad), PadStyle::Snes);
        let missing = dir.path().join("missing.7z");
        assert_eq!(PadStyle::detect("snes9x", &missing), PadStyle::Snes);
    }

    /// Mega CD discs (2.1): Mega Drive pad and the `genesis_plus_gx` profile, whatever the disc format; the
    /// images are never opened to detect the style.
    #[test]
    fn mega_cd_discs_use_the_mega_drive_profile() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["Dune (Europe).cue", "Dune.chd", "Dune.iso", "absent.cue"] {
            let path = dir.path().join(name);
            if name != "absent.cue" {
                std::fs::write(&path, b"SEGADISCSYSTEM  ").unwrap();
            }
            let style = PadStyle::detect("genesis_plus_gx", &path);
            assert_eq!(style, PadStyle::MegaDrive, "{name}");
            assert_eq!(style.profile_key("genesis_plus_gx"), "genesis_plus_gx");
        }
    }

    fn system_of(id: &str, origin: emu_library::SystemOrigin) -> emu_library::SystemInfo {
        emu_library::SystemInfo::synthetic(id, id, "x", origin)
    }

    #[test]
    fn a_custom_system_uses_the_generic_pad_whatever_the_core() {
        let custom = system_of("acme", emu_library::SystemOrigin::Custom);
        for core in ["genesis_plus_gx", "snes9x", "stella", "mgba"] {
            assert_eq!(PadStyle::for_system(&custom, core), PadStyle::Generic);
        }
    }

    #[test]
    fn an_official_system_keeps_the_style_of_its_core() {
        let official = system_of("megadrive", emu_library::SystemOrigin::Official);
        assert_eq!(
            PadStyle::for_system(&official, "genesis_plus_gx"),
            PadStyle::MegaDrive
        );
        assert_eq!(
            PadStyle::for_system(&official, "unknown"),
            PadStyle::Generic
        );
    }

    #[test]
    fn the_profile_of_a_custom_system_is_core_at_id() {
        let custom = system_of("atari2600", emu_library::SystemOrigin::Custom);
        assert_eq!(
            profile_key_for(&custom, PadStyle::Generic, "stella"),
            "stella@atari2600"
        );
    }

    #[test]
    fn the_profile_of_an_official_system_is_unchanged() {
        let official = system_of("mastersystem", emu_library::SystemOrigin::Official);
        for (style, core) in [
            (PadStyle::MasterSystem, "genesis_plus_gx"),
            (PadStyle::MegaDrive, "genesis_plus_gx"),
            (PadStyle::Nes, "unknown"),
            (PadStyle::GameBoy, "gambatte"),
        ] {
            assert_eq!(
                profile_key_for(&official, style, core),
                style.profile_key(core)
            );
        }
    }

    #[test]
    fn profile_key_separates_systems_of_one_core() {
        assert_eq!(
            PadStyle::MegaDrive.profile_key("genesis_plus_gx"),
            "genesis_plus_gx"
        );
        assert_eq!(
            PadStyle::MasterSystem.profile_key("genesis_plus_gx"),
            "genesis_plus_gx-sms"
        );
        assert_eq!(
            PadStyle::GameGear.profile_key("genesis_plus_gx"),
            "genesis_plus_gx-gg"
        );
        assert_eq!(PadStyle::GameBoy.profile_key("gambatte"), "gambatte");
        assert_eq!(PadStyle::Nes.profile_key("unknown"), "unknown-nes");
    }

    #[test]
    fn eight_bit_button_names_and_layouts() {
        use JoypadButton as B;
        assert_eq!(PadStyle::MasterSystem.button_name(Lang::Fr, B::B), "1");
        assert_eq!(PadStyle::MasterSystem.button_name(Lang::Fr, B::A), "2");
        assert_eq!(
            PadStyle::MasterSystem.button_name(Lang::Fr, B::Start),
            "Pause"
        );
        assert_eq!(PadStyle::GameGear.button_name(Lang::Fr, B::B), "1");
        assert_eq!(PadStyle::GameGear.button_name(Lang::Fr, B::Start), "Start");
        for s in [PadStyle::GameBoy, PadStyle::Nes] {
            assert_eq!(s.button_name(Lang::Fr, B::A), "A");
            assert_eq!(s.button_name(Lang::Fr, B::B), "B");
            assert_eq!(s.button_name(Lang::Fr, B::Select), "Select");
            assert_eq!(
                KeyMap::default_for(s).keys_for(0, B::A),
                vec![KeyCode::KeyK]
            );
            assert_eq!(
                KeyMap::default_for(s).keys_for(0, B::B),
                vec![KeyCode::KeyJ]
            );
        }
        assert_eq!(
            KeyMap::default_for(PadStyle::GameGear).keys_for(0, B::B),
            vec![KeyCode::KeyJ]
        );
    }

    #[test]
    fn pad_style_from_core_id() {
        assert_eq!(
            PadStyle::from_core_id("genesis_plus_gx"),
            PadStyle::MegaDrive
        );
        assert_eq!(PadStyle::from_core_id("picodrive"), PadStyle::MegaDrive);
        for id in ["snes9x", "bsnes", "mesen-s"] {
            assert_eq!(PadStyle::from_core_id(id), PadStyle::Snes);
        }
        assert_eq!(PadStyle::from_core_id("whatever"), PadStyle::Generic);
        for id in ["pcsx_rearmed", "swanstation", "mednafen_psx"] {
            assert_eq!(PadStyle::from_core_id(id), PadStyle::PlayStation);
        }
        assert_eq!(PadStyle::from_core_id("opera"), PadStyle::ThreeDo);
        assert_eq!(PadStyle::from_extension("PBP"), Some(PadStyle::PlayStation));
        // The core decides for the disc extensions.
        for ext in ["cue", "chd", "iso", "m3u"] {
            assert_eq!(PadStyle::from_extension(ext), None, "{ext}");
        }
    }

    #[test]
    fn playstation_and_3do_layouts() {
        use JoypadButton as B;
        let m = KeyMap::playstation_default();
        assert_eq!(m.keys_for(0, B::B), vec![KeyCode::KeyJ]);
        assert_eq!(m.keys_for(0, B::A), vec![KeyCode::KeyK]);
        assert_eq!(m.keys_for(0, B::Y), vec![KeyCode::KeyU]);
        assert_eq!(m.keys_for(0, B::X), vec![KeyCode::KeyI]);
        assert_eq!(m.keys_for(0, B::L), vec![KeyCode::KeyO]);
        assert_eq!(m.keys_for(0, B::R), vec![KeyCode::KeyL]);
        assert_eq!(m.keys_for(0, B::L2), vec![KeyCode::KeyN]);
        assert_eq!(m.keys_for(0, B::R2), vec![KeyCode::KeyM]);
        assert!(m.keys_for(0, B::L3).is_empty() && m.keys_for(0, B::R3).is_empty());
        assert_eq!(m.keys_for(0, B::Select), vec![KeyCode::ShiftRight]);
        let m = KeyMap::threedo_default();
        assert_eq!(m.keys_for(0, B::Y), vec![KeyCode::KeyU]); // A
        assert_eq!(m.keys_for(0, B::B), vec![KeyCode::KeyJ]); // B
        assert_eq!(m.keys_for(0, B::A), vec![KeyCode::KeyK]); // C
        assert_eq!(m.keys_for(0, B::Start), vec![KeyCode::Enter]); // P
        assert_eq!(m.keys_for(0, B::Select), vec![KeyCode::ShiftRight]); // X
    }

    #[test]
    fn button_names_per_system() {
        use JoypadButton as B;
        assert_eq!(PadStyle::MegaDrive.button_name(Lang::Fr, B::Y), "A");
        assert_eq!(PadStyle::MegaDrive.button_name(Lang::Fr, B::A), "C");
        assert_eq!(PadStyle::MegaDrive.button_name(Lang::Fr, B::Select), "Mode");
        assert_eq!(PadStyle::Snes.button_name(Lang::Fr, B::Y), "Y");
        assert_eq!(PadStyle::Snes.button_name(Lang::Fr, B::Select), "Select");
    }

    #[test]
    fn snes_default_layout() {
        use JoypadButton as B;
        let m = KeyMap::snes_default();
        assert_eq!(m.keys_for(0, B::A), vec![KeyCode::KeyK]);
        assert_eq!(m.keys_for(0, B::B), vec![KeyCode::KeyJ]);
        assert_eq!(m.keys_for(0, B::Y), vec![KeyCode::KeyU]);
        assert_eq!(m.keys_for(0, B::X), vec![KeyCode::KeyI]);
        assert_eq!(m.keys_for(0, B::L), vec![KeyCode::KeyO]);
        assert_eq!(m.keys_for(0, B::R), vec![KeyCode::KeyL]);
        assert_eq!(m.keys_for(0, B::Up), vec![KeyCode::KeyW, KeyCode::ArrowUp]);
        // Every button shown on the key screen has a key, and no key is bound twice.
        for style in ALL_STYLES {
            let m = KeyMap::default_for(style);
            for b in style.buttons() {
                assert!(!m.keys_for(0, *b).is_empty(), "{style:?} {b:?}");
            }
            let mut keys: Vec<_> = m.bindings().iter().map(|(k, _, _)| *k).collect();
            keys.sort_by_key(|k| format!("{k:?}"));
            keys.dedup();
            assert_eq!(keys.len(), m.bindings().len());
        }
    }

    use super::*;

    #[test]
    fn default_layouts_do_not_clash_with_hotkeys() {
        let hk = crate::config::Hotkeys::default();
        for style in ALL_STYLES {
            for (key, _, _) in KeyMap::default_for(style).bindings() {
                assert_eq!(hk.action_for(*key), None, "{style:?} {key:?}");
            }
        }
    }

    #[test]
    fn default_layouts_are_left_hand_plus_arrows() {
        use JoypadButton as B;
        for style in ALL_STYLES {
            let m = KeyMap::default_for(style);
            assert!(m.keys_for(0, B::Up).contains(&KeyCode::KeyW));
            assert!(m.keys_for(0, B::Left).contains(&KeyCode::KeyA));
            assert!(m.keys_for(0, B::Left).contains(&KeyCode::ArrowLeft));
            assert_eq!(m.keys_for(0, B::Start), vec![KeyCode::Enter]);
        }
        let md = KeyMap::genesis_default();
        assert_eq!(md.keys_for(0, B::Y), vec![KeyCode::KeyJ]); // MD A
        assert_eq!(md.keys_for(0, B::R), vec![KeyCode::KeyO]); // MD Z
    }

    #[test]
    fn default_map_has_no_duplicate_keys() {
        let map = KeyMap::genesis_default();
        let keys: HashSet<_> = map.bindings().iter().map(|b| b.0).collect();
        assert_eq!(keys.len(), map.bindings().len());
        assert!(map.bindings().iter().all(|b| b.1 < MAX_PORTS));
    }

    #[test]
    fn genesis_face_buttons_hit_megadrive_abc() {
        let press = |key| {
            let mut kb = KeyboardInput::new(KeyMap::genesis_default());
            kb.handle_key(key, true);
            let mut frame = InputFrame::default();
            kb.poll(0, &mut frame);
            frame.pads[0].bits()
        };
        // MD A, B, C = libretro Y, B, A in genesis_plus_gx.
        assert_eq!(press(KeyCode::KeyJ), 1 << JoypadButton::Y as u32);
        assert_eq!(press(KeyCode::KeyK), 1 << JoypadButton::B as u32);
        assert_eq!(press(KeyCode::KeyL), 1 << JoypadButton::A as u32);
        assert_eq!(press(KeyCode::Enter), 1 << JoypadButton::Start as u32);
    }

    #[test]
    fn bound_key_is_consumed_and_polled() {
        let mut kb = KeyboardInput::new(KeyMap::genesis_default());
        assert!(kb.handle_key(KeyCode::ArrowUp, true));
        assert!(!kb.handle_key(KeyCode::KeyQ, true));
        assert!(kb.handle_key(KeyCode::KeyW, true));
        let mut frame = InputFrame::default();
        kb.poll(0, &mut frame);
        assert!(frame.pads[0].is_pressed(JoypadButton::Up));
        assert!(!frame.pads[0].is_pressed(JoypadButton::Down));
        assert!(!frame.pads[1].is_pressed(JoypadButton::Up));
    }

    #[test]
    fn release_and_release_all() {
        let mut kb = KeyboardInput::new(KeyMap::genesis_default());
        kb.handle_key(KeyCode::KeyJ, true);
        kb.handle_key(KeyCode::KeyK, true);
        kb.handle_key(KeyCode::KeyJ, false);
        let mut frame = InputFrame::default();
        kb.poll(0, &mut frame);
        assert!(!frame.pads[0].is_pressed(JoypadButton::Y));
        assert!(frame.pads[0].is_pressed(JoypadButton::B));
        kb.release_all();
        let mut frame = InputFrame::default();
        kb.poll(1, &mut frame);
        assert_eq!(frame.pads[0].bits(), 0);
    }

    #[test]
    fn bind_replaces_key_and_unbind_removes() {
        let mut map = KeyMap::genesis_default();
        map.bind(KeyCode::KeyJ, 1, JoypadButton::Start);
        assert!(map.keys_for(0, JoypadButton::Y).is_empty());
        assert_eq!(map.keys_for(1, JoypadButton::Start), vec![KeyCode::KeyJ]);
        assert!(map.unbind(KeyCode::KeyJ));
        assert!(!map.unbind(KeyCode::KeyJ));
    }

    #[test]
    fn out_of_range_port_is_ignored() {
        let mut kb = KeyboardInput::new(KeyMap::new(vec![(KeyCode::KeyA, 9, JoypadButton::A)]));
        kb.handle_key(KeyCode::KeyA, true);
        let mut frame = InputFrame::default();
        kb.poll(0, &mut frame);
        assert_eq!(frame.pads[0].bits(), 0);
    }

    #[test]
    fn gba_layout_and_detection() {
        use JoypadButton as B;
        let m = KeyMap::gba_default();
        assert_eq!(m.keys_for(0, B::A), vec![KeyCode::KeyK]);
        assert_eq!(m.keys_for(0, B::B), vec![KeyCode::KeyJ]);
        assert_eq!(m.keys_for(0, B::L), vec![KeyCode::KeyO]);
        assert_eq!(m.keys_for(0, B::R), vec![KeyCode::KeyL]);
        assert_eq!(m.keys_for(0, B::Select), vec![KeyCode::ShiftRight]);
        assert!(m.keys_for(0, B::X).is_empty() && m.keys_for(0, B::Y).is_empty());
        assert_eq!(PadStyle::from_core_id("mgba"), PadStyle::Gba);
        assert_eq!(PadStyle::from_extension("GBA"), Some(PadStyle::Gba));
        assert_eq!(PadStyle::from_extension("32x"), Some(PadStyle::MegaDrive));
        assert_eq!(
            PadStyle::detect("mgba", Path::new("/r/Game.gba")),
            PadStyle::Gba
        );
        assert_eq!(PadStyle::Gba.profile_key("mgba"), "mgba");
    }
}
