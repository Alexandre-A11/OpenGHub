//! AULA F75 key map and macros: what each key sends, on the base and Fn
//! layers, and the macros a key can play.
//!
//! Both are **write-only** on the board and written whole, so the app keeps
//! its own copy and always rebuilds the full tables from the factory map with
//! the user's changes on top. A table is never assembled from nothing.
//!
//! Key map, command `0x03`, one 512-byte page per layer (0 base, 1 Fn, 2 Fn2,
//! 3 unused): entry `i` is four bytes at `4 * i`, `i` being the key-matrix
//! index the lighting uses (`6 * column + row`); the page ends `00 00 5A A5`.
//!
//! | type | bytes | |
//! | --- | --- | --- |
//! | key | `00 mods 00 usage` | HID keyboard usage plus a modifier mask; a modifier key is `usage 0` |
//! | media | `02 00 hi lo` | HID consumer usage |
//! | macro | `03 01 01 n` | play macro `n` |
//! | system / lighting | `07 ..` / `08 ..` | built-in functions, only as the factory map has them |
//! | layer | `0d 00 00 00` | Fn |
//! | disabled | `00 00 00 00` | |
//!
//! Macros, command `0x05`, at most 512 bytes in all: a table of
//! `(offset, length)` pairs (LE16), then per macro its name length in bytes, the
//! name in UTF-16LE and its events, four bytes each:
//! `[down << 7 | type << 4 | delay 19..16] [delay 15..8] [delay 7..0] [code]`,
//! type 0 a key, 1 a modifier (`E0`-`E7`), the delay in milliseconds.
//!
//! The format and the factory map come from OpenAula, which took them from the
//! vendor app and checked the factory reset byte for byte against it.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::aula::is_key_led;
use crate::hidpp::{Error, Result};

pub const CMD_KEYMAP: u8 = 0x03;
pub const CMD_MACROS: u8 = 0x05;
pub const PAGE_LEN: usize = 512;
pub const PAGES: usize = 4;
pub const MACROS_LEN: usize = 512;
const PAGE_TRAILER: [u8; 4] = [0x00, 0x00, 0x5a, 0xa5];
/// The Fn key. Moving it would leave the Fn layer out of reach.
pub const FN_KEY: u8 = 53;
const MAX_NAME: usize = 8;
pub const MAX_DELAY_MS: u32 = 0xF_FFFF;

/// The factory base layer, by matrix index.
const DEFAULT_BASE: &[(u8, u32)] = &[
    (0, 0x00000029), (1, 0x00000035), (2, 0x0000002b), (3, 0x00000039), (4, 0x00020000), (5, 0x00010000),
    (7, 0x0000001e), (8, 0x00000014), (9, 0x00000004), (10, 0x0000001d), (11, 0x00080000), (12, 0x0000003a),
    (13, 0x0000001f), (14, 0x0000001a), (15, 0x00000016), (16, 0x0000001b), (17, 0x00040000), (18, 0x0000003b),
    (19, 0x00000020), (20, 0x00000008), (21, 0x00000007), (22, 0x00000006), (24, 0x0000003c), (25, 0x00000021),
    (26, 0x00000015), (27, 0x00000009), (28, 0x00000019), (30, 0x0000003d), (31, 0x00000022), (32, 0x00000017),
    (33, 0x0000000a), (34, 0x00000005), (35, 0x0000002c), (36, 0x0000003e), (37, 0x00000023), (38, 0x0000001c),
    (39, 0x0000000b), (40, 0x00000011), (42, 0x0000003f), (43, 0x00000024), (44, 0x00000018), (45, 0x0000000d),
    (46, 0x00000010), (48, 0x00000040), (49, 0x00000025), (50, 0x0000000c), (51, 0x0000000e), (52, 0x00000036),
    (53, 0x0d000000), (54, 0x00000041), (55, 0x00000026), (56, 0x00000012), (57, 0x0000000f), (58, 0x00000037),
    (59, 0x00100000), (60, 0x00000042), (61, 0x00000027), (62, 0x00000013), (63, 0x00000033), (64, 0x00000038),
    (66, 0x00000043), (67, 0x0000002d), (68, 0x0000002f), (69, 0x00000034), (70, 0x00200000), (72, 0x00000044),
    (73, 0x0000002e), (74, 0x00000030), (77, 0x00000050), (78, 0x00000045), (79, 0x0000002a), (80, 0x00000031),
    (81, 0x00000028), (82, 0x00000052), (83, 0x00000051), (84, 0x0700001d), (85, 0x0000004c), (86, 0x0000004b),
    (87, 0x0000004e), (88, 0x0000004d), (89, 0x0000004f),
];

/// The factory Fn layer: media keys, lighting and system functions.
const DEFAULT_FN: &[(u8, u32)] = &[
    (0, 0x07000004), (1, 0x07000008), (2, 0x08020000), (4, 0x08000001), (7, 0x07000005), (8, 0x07000019),
    (11, 0x07000001), (12, 0x02000223), (13, 0x07000006), (14, 0x07000018), (18, 0x0200018a), (19, 0x07000007),
    (20, 0x0700001a), (24, 0x0004002b), (30, 0x00080008), (33, 0x0700000a), (34, 0x07000011), (36, 0x08030200),
    (42, 0x08030100), (44, 0x00000046), (48, 0x020000b6), (50, 0x00000047), (54, 0x020000cd), (56, 0x00000048),
    (60, 0x020000b5), (66, 0x020000e2), (72, 0x020000ea), (77, 0x08040200), (78, 0x020000e9), (80, 0x08000000),
    (82, 0x08030100), (83, 0x08030200), (85, 0x00000049), (88, 0x0000004a), (89, 0x08040100),
];

/// What a key does instead of its factory function.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum KeyAction {
    /// Nothing.
    Disabled,
    /// A keyboard key (HID usage, 0 for none) with modifiers held
    /// (bit 0 LCtrl, 1 LShift, 2 LAlt, 3 LWin, 4 RCtrl, 5 RShift, 6 RAlt, 7 RWin).
    Key { usage: u8, mods: u8 },
    /// A media key (HID consumer usage).
    Media { usage: u16 },
    /// Plays macro `index`.
    Macro { index: u8 },
}

impl KeyAction {
    fn entry(self) -> [u8; 4] {
        match self {
            KeyAction::Disabled => [0; 4],
            KeyAction::Key { usage, mods } => [0x00, mods, 0x00, usage],
            KeyAction::Media { usage } => [0x02, 0x00, (usage >> 8) as u8, usage as u8],
            KeyAction::Macro { index } => [0x03, 0x01, 0x01, index],
        }
    }
}

/// A macro: types `text` with `delay_ms` between events. US layout.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Macro {
    pub name: String,
    pub text: String,
    pub delay_ms: u32,
}

/// The user's changes, layer by layer, by matrix index; keys left out keep
/// their factory function.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Keymap {
    #[serde(default)]
    pub base: BTreeMap<u8, KeyAction>,
    #[serde(default, rename = "fn")]
    pub fn_layer: BTreeMap<u8, KeyAction>,
    #[serde(default)]
    pub macros: Vec<Macro>,
}

impl Keymap {
    pub fn is_factory(&self) -> bool {
        self.base.is_empty() && self.fn_layer.is_empty() && self.macros.is_empty()
    }
}

fn check_layer(layer: &BTreeMap<u8, KeyAction>, macros: usize, base: bool) -> Result<()> {
    for (&key, action) in layer {
        if !is_key_led(key) {
            return Err(Error::other(format!("{key} is not a key on this keyboard")));
        }
        if base && key == FN_KEY {
            return Err(Error::other("the Fn key cannot be changed: the Fn layer would be out of reach"));
        }
        if let KeyAction::Macro { index } = action {
            if *index as usize >= macros {
                return Err(Error::other(format!("macro {index} does not exist")));
            }
        }
    }
    Ok(())
}

fn page(defaults: &[(u8, u32)], changes: &BTreeMap<u8, KeyAction>) -> [u8; PAGE_LEN] {
    let mut p = [0u8; PAGE_LEN];
    for &(key, entry) in defaults {
        let i = 4 * key as usize;
        p[i..i + 4].copy_from_slice(&entry.to_be_bytes());
    }
    for (&key, action) in changes {
        let i = 4 * key as usize;
        p[i..i + 4].copy_from_slice(&action.entry());
    }
    p[PAGE_LEN - 4..].copy_from_slice(&PAGE_TRAILER);
    p
}

/// The four key-map pages: factory map, the changes on top, Fn2 and the
/// unused layer empty, as the vendor app's reset writes them.
pub fn keymap_pages(map: &Keymap) -> Result<[[u8; PAGE_LEN]; PAGES]> {
    check_layer(&map.base, map.macros.len(), true)?;
    check_layer(&map.fn_layer, map.macros.len(), false)?;
    let empty = BTreeMap::new();
    Ok([page(DEFAULT_BASE, &map.base), page(DEFAULT_FN, &map.fn_layer), page(&[], &empty), page(&[], &empty)])
}

const LSHIFT: u8 = 0xe1;

/// HID usage of `c` on a US layout, and whether Shift is needed.
fn us_key(c: char) -> Option<(u8, bool)> {
    const PLAIN: &str = "1234567890";
    Some(match c {
        'a'..='z' => (0x04 + (c as u8 - b'a'), false),
        'A'..='Z' => (0x04 + (c as u8 - b'A'), true),
        '1'..='9' | '0' => (0x1e + PLAIN.find(c)? as u8, false),
        '!' => (0x1e, true),
        '@' => (0x1f, true),
        '#' => (0x20, true),
        '$' => (0x21, true),
        '%' => (0x22, true),
        '^' => (0x23, true),
        '&' => (0x24, true),
        '*' => (0x25, true),
        '(' => (0x26, true),
        ')' => (0x27, true),
        '\n' => (0x28, false),
        '\t' => (0x2b, false),
        ' ' => (0x2c, false),
        '-' => (0x2d, false),
        '_' => (0x2d, true),
        '=' => (0x2e, false),
        '+' => (0x2e, true),
        '[' => (0x2f, false),
        '{' => (0x2f, true),
        ']' => (0x30, false),
        '}' => (0x30, true),
        '\\' => (0x31, false),
        '|' => (0x31, true),
        ';' => (0x33, false),
        ':' => (0x33, true),
        '\'' => (0x34, false),
        '"' => (0x34, true),
        '`' => (0x35, false),
        '~' => (0x35, true),
        ',' => (0x36, false),
        '<' => (0x36, true),
        '.' => (0x37, false),
        '>' => (0x37, true),
        '/' => (0x38, false),
        '?' => (0x38, true),
        _ => return None,
    })
}

fn event(down: bool, code: u8, delay: u32) -> [u8; 4] {
    let typ: u8 = if (0xe0..=0xe7).contains(&code) { 1 } else { 0 };
    let d = delay.min(MAX_DELAY_MS);
    [(down as u8) << 7 | typ << 4 | ((d >> 16) & 0x0f) as u8, (d >> 8) as u8, d as u8, code]
}

/// One macro's bytes: name length, UTF-16LE name, events.
fn macro_entry(m: &Macro) -> Result<Vec<u8>> {
    let name: String = m.name.chars().take(MAX_NAME).collect();
    let name: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
    if m.text.is_empty() {
        return Err(Error::other(format!("macro \"{}\" types nothing", m.name)));
    }
    if m.delay_ms > MAX_DELAY_MS {
        return Err(Error::other(format!("a macro delay is at most {MAX_DELAY_MS} ms")));
    }
    let mut out = vec![name.len() as u8];
    out.extend(&name);
    for c in m.text.chars() {
        let (code, shift) = us_key(c)
            .ok_or_else(|| Error::other(format!("macro \"{}\": {c:?} cannot be typed (US layout, plain ASCII)", m.name)))?;
        if shift {
            out.extend(event(true, LSHIFT, m.delay_ms));
        }
        out.extend(event(true, code, m.delay_ms));
        out.extend(event(false, code, m.delay_ms));
        if shift {
            out.extend(event(false, LSHIFT, m.delay_ms));
        }
    }
    Ok(out)
}

/// The whole macro table, or an error when it does not fit.
pub fn macro_blob(macros: &[Macro]) -> Result<Vec<u8>> {
    if macros.len() > u8::MAX as usize {
        return Err(Error::other("too many macros"));
    }
    let entries = macros.iter().map(macro_entry).collect::<Result<Vec<_>>>()?;
    let mut table: Vec<u8> = Vec::new();
    let mut data: Vec<u8> = Vec::new();
    let base = 4 * entries.len();
    for e in &entries {
        table.extend(((base + data.len()) as u16).to_le_bytes());
        table.extend((e.len() as u16).to_le_bytes());
        data.extend(e);
    }
    table.extend(data);
    if table.len() > MACROS_LEN {
        return Err(Error::other(format!(
            "the macros take {} bytes; together they must fit in {MACROS_LEN}",
            table.len()
        )));
    }
    Ok(table)
}

/// Bytes the macros take, for the page's meter; `None` if one is invalid.
pub fn macro_bytes(macros: &[Macro]) -> Option<usize> {
    macro_blob(macros).ok().map(|b| b.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(p: &[u8; PAGE_LEN], key: u8) -> [u8; 4] {
        let i = 4 * key as usize;
        p[i..i + 4].try_into().unwrap()
    }

    #[test]
    fn factory_pages_carry_the_defaults_and_the_trailer() {
        let pages = keymap_pages(&Keymap::default()).unwrap();
        assert_eq!(entry(&pages[0], 0), [0, 0, 0, 0x29]); // Esc
        assert_eq!(entry(&pages[0], 4), [0, 0x02, 0, 0]); // LShift
        assert_eq!(entry(&pages[0], FN_KEY), [0x0d, 0, 0, 0]);
        assert_eq!(entry(&pages[1], 12), [0x02, 0, 0x02, 0x23]); // Fn+F1: browser
        assert_eq!(entry(&pages[0], 6), [0; 4]); // a gap in the matrix
        for p in &pages {
            assert_eq!(&p[508..], &PAGE_TRAILER);
        }
        assert!(pages[2][..508].iter().all(|&b| b == 0));
        assert!(pages[3][..508].iter().all(|&b| b == 0));
    }

    #[test]
    fn a_change_moves_only_its_entry() {
        let factory = keymap_pages(&Keymap::default()).unwrap();
        let mut map = Keymap::default();
        map.base.insert(3, KeyAction::Key { usage: 0x29, mods: 0 }); // Caps -> Esc
        map.fn_layer.insert(9, KeyAction::Media { usage: 0xe2 });
        let pages = keymap_pages(&map).unwrap();
        let diff = |a: &[u8; PAGE_LEN], b: &[u8; PAGE_LEN]| (0..PAGE_LEN).filter(|&i| a[i] != b[i]).collect::<Vec<_>>();
        assert_eq!(diff(&factory[0], &pages[0]), vec![15]);
        assert_eq!(entry(&pages[0], 3), [0, 0, 0, 0x29]);
        assert_eq!(entry(&pages[1], 9), [0x02, 0, 0, 0xe2]);
        assert_eq!(diff(&factory[1], &pages[1]).len(), 2);
        assert_eq!(factory[2], pages[2]);
    }

    #[test]
    fn refuses_the_fn_key_unknown_keys_and_missing_macros() {
        let with = |key: u8, a: KeyAction| Keymap { base: BTreeMap::from([(key, a)]), ..Default::default() };
        assert!(keymap_pages(&with(FN_KEY, KeyAction::Disabled)).is_err());
        assert!(keymap_pages(&with(6, KeyAction::Disabled)).is_err());
        assert!(keymap_pages(&with(84, KeyAction::Disabled)).is_err(), "the knob");
        assert!(keymap_pages(&with(3, KeyAction::Macro { index: 0 })).is_err());
        // On the Fn layer the Fn key's slot may be used.
        let fn_layer = Keymap { fn_layer: BTreeMap::from([(FN_KEY, KeyAction::Disabled)]), ..Default::default() };
        assert!(keymap_pages(&fn_layer).is_ok());
    }

    #[test]
    fn macros_are_a_table_then_named_events() {
        let m = Macro { name: "Hi".into(), text: "Hi".into(), delay_ms: 10 };
        let blob = macro_blob(&[m]).unwrap();
        // table: offset 4, length
        assert_eq!(&blob[..2], &[4, 0]);
        let len = u16::from_le_bytes([blob[2], blob[3]]) as usize;
        assert_eq!(blob.len(), 4 + len);
        assert_eq!(blob[4], 4); // "Hi" in UTF-16LE
        assert_eq!(&blob[5..9], &[b'H', 0, b'i', 0]);
        let ev = &blob[9..];
        // H: shift down, h down, h up, shift up; i: down, up.
        assert_eq!(ev.len(), 6 * 4);
        assert_eq!(&ev[0..4], &[0x80 | 0x10, 0, 10, 0xe1]);
        assert_eq!(&ev[4..8], &[0x80, 0, 10, 0x0b]);
        assert_eq!(&ev[8..12], &[0x00, 0, 10, 0x0b]);
        assert_eq!(&ev[12..16], &[0x10, 0, 10, 0xe1]);
        assert_eq!(&ev[16..20], &[0x80, 0, 10, 0x0c]);
    }

    #[test]
    fn macros_must_fit_and_be_typeable() {
        let long = Macro { name: "x".into(), text: "a".repeat(100), delay_ms: 5 };
        assert!(macro_blob(&[long]).is_err());
        assert!(macro_blob(&[Macro { name: "x".into(), text: "é".into(), delay_ms: 5 }]).is_err());
        assert!(macro_blob(&[Macro { name: "x".into(), text: String::new(), delay_ms: 5 }]).is_err());
        assert_eq!(macro_bytes(&[]), Some(0));
    }
}
