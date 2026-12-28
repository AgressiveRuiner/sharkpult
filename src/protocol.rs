//! Кадры управления BlackShark V3 Pro: 64 байта, отчёт 2, коллекция FF14:0001.
//!
//! ```text
//! [0]  2          номер отчёта
//! [1]  0 / 2      запрос / успешный ответ
//! [2]  0x60
//! [6]  4 + n
//! [9]  0x80       переслать наушникам по радио, 0 — донглу или по кабелю
//! [10] команда    запись = чтение | 0x80
//! [11] 0 / 1 / 2  запрос / ответ / событие с наушников
//! [12] n
//! [13..] данные
//! [62] XOR байтов 0..=61
//! ```

pub const LEN: usize = 64;
pub type Report = [u8; LEN];
const MAX_DATA: usize = 49;

/// Номера чтения. Запись добавляет старший бит.
pub mod cmd {
    pub const FIRMWARE: u8 = 0x02;
    pub const ANC: u8 = 0x12;
    pub const EQ_SLOT: u8 = 0x13;
    pub const EQ_BANDS: u8 = 0x15;
    pub const MIC_PRESET: u8 = 0x16;
    pub const MIC_BANDS: u8 = 0x17;
    pub const SIDETONE_ON: u8 = 0x18;
    pub const SIDETONE: u8 = 0x19;
    pub const LINK: u8 = 0x20;
    pub const BATTERY: u8 = 0x21;
    pub const CHARGING: u8 = 0x2A;
    pub const AUTO_OFF: u8 = 0x2C;
    pub const MIC_MUTE: u8 = 0x55;
    pub const BALANCE: u8 = 0x5C;
    pub const CALL_MIX: u8 = 0x5D;
    pub const LOW_LATENCY: u8 = 0x5F;
    pub const EQ_ORDER: u8 = 0x60;
    /// Начало (1) и конец (2) записи эквалайзера, только запись.
    pub const EQ_BATCH: u8 = 0x61;
    pub const PROMPTS: u8 = 0x65;
    pub const DONGLE_LED: u8 = 0x66;
    pub const WHEEL: u8 = 0x6A;
}

pub const fn set(read: u8) -> u8 {
    read | 0x80
}

/// Наушникам уходят только команды из этого списка. Прошивки и сброса здесь нет намеренно.
pub fn allowed(command: u8, len: usize) -> bool {
    use cmd::*;
    if command & 0x80 == 0 {
        return match command {
            EQ_BANDS | EQ_ORDER | PROMPTS => len == 1,
            FIRMWARE | ANC | EQ_SLOT | MIC_PRESET | MIC_BANDS | SIDETONE_ON | SIDETONE | LINK | BATTERY | CHARGING
            | AUTO_OFF | MIC_MUTE | BALANCE | CALL_MIX | LOW_LATENCY | DONGLE_LED | WHEEL => len == 0,
            _ => false,
        };
    }
    match command & 0x7F {
        ANC | PROMPTS => len == 2,
        EQ_BANDS => len == 11,
        MIC_BANDS => len == 10,
        EQ_ORDER => len == 6,
        MIC_PRESET | SIDETONE_ON | SIDETONE | AUTO_OFF | BALANCE | CALL_MIX | LOW_LATENCY | EQ_BATCH | DONGLE_LED
        | WHEEL => len == 1,
        _ => false,
    }
}

pub fn request(command: u8, route: u8, data: &[u8]) -> Report {
    assert!(data.len() <= MAX_DATA);
    let mut b = [0u8; LEN];
    b[0] = 2;
    b[2] = 0x60;
    b[6] = 4 + data.len() as u8;
    b[9] = route;
    b[10] = command;
    b[12] = data.len() as u8;
    b[13..13 + data.len()].copy_from_slice(data);
    b[62] = checksum(&b);
    b
}

fn checksum(b: &[u8]) -> u8 {
    b[..62].iter().fold(0, |a, x| a ^ x)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Request,
    Reply,
    Event,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub kind: Kind,
    pub status: u8,
    pub route: u8,
    pub command: u8,
    pub data: Vec<u8>,
}

pub fn parse(b: &[u8]) -> Option<Frame> {
    if b.len() != LEN || b[0] != 2 || b[2] != 0x60 || checksum(b) != b[62] || b[12] as usize > MAX_DATA {
        return None;
    }
    let kind = match b[11] {
        0 => Kind::Request,
        1 => Kind::Reply,
        2 => Kind::Event,
        _ => return None,
    };
    let data = b[13..13 + b[12] as usize].to_vec();
    Some(Frame { kind, status: b[1], route: b[9], command: b[10], data })
}

pub const BANDS: usize = 10;
pub const MAX_GAIN: i8 = 12;
pub type Bands = [i8; BANDS];
pub const FREQUENCIES: [&str; BANDS] = ["31", "63", "125", "250", "500", "1k", "2k", "4k", "8k", "16k"];

/// Усиление хранится как знак и модуль: −3 дБ это 0x83.
pub fn encode_bands(bands: &Bands) -> [u8; BANDS] {
    bands.map(|v| {
        let v = v.clamp(-MAX_GAIN, MAX_GAIN);
        if v < 0 { 0x80 | v.unsigned_abs() } else { v as u8 }
    })
}

pub fn decode_bands(bytes: &[u8]) -> Option<Bands> {
    let bytes: [u8; BANDS] = bytes.try_into().ok()?;
    let bands = bytes.map(|b| if b & 0x80 != 0 { -((b & 0x7F) as i8) } else { b as i8 });
    bands.iter().all(|v| (-MAX_GAIN..=MAX_GAIN).contains(v)).then_some(bands)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn capture(text: &str) -> Vec<(bool, Vec<u8>)> {
        let v: serde_json::Value = serde_json::from_str(text).unwrap();
        let messages = v["normalized_result"]["messages"].as_array().unwrap();
        messages
            .iter()
            .filter_map(|m| {
                let bytes = m["payload"]["bytes"].as_array()?;
                let bytes = bytes.iter().map(|b| b.as_u64().unwrap() as u8).collect();
                Some((m["payload"]["kind"] == "WriteFile", bytes))
            })
            .collect()
    }

    /// Записи обмена настоящих наушников, из проекта Scythe (MIT).
    #[test]
    fn real_traffic_parses_and_rebuilds() {
        let mut frames = capture(include_str!("../tests/fixtures/headset-reports.json"));
        frames.extend(capture(include_str!("../tests/fixtures/microphone-reports.json")));
        let mut rebuilt = 0;
        for (write, bytes) in frames {
            let f = parse(&bytes).expect("кадр должен разбираться");
            if write && bytes[6] == 4 + bytes[12] {
                assert_eq!(request(f.command, f.route, &f.data).as_slice(), bytes);
                rebuilt += 1;
            }
        }
        assert!(rebuilt > 50, "{rebuilt}");
    }

    #[test]
    fn damaged_frames_are_rejected() {
        let mut b = request(cmd::BATTERY, 0x80, &[]);
        assert!(parse(&b).is_some());
        assert!(parse(&b[..63]).is_none());
        b[13] ^= 1;
        assert!(parse(&b).is_none());
    }

    #[test]
    fn only_known_commands_pass() {
        assert!(allowed(cmd::BATTERY, 0));
        assert!(allowed(set(cmd::BALANCE), 1));
        assert!(!allowed(set(cmd::BALANCE), 2));
        assert!(!allowed(set(cmd::BATTERY), 1));
        assert!(!allowed(set(cmd::FIRMWARE), 1));
        assert!(!allowed(set(cmd::MIC_MUTE), 1), "прошивка отвергает программное выключение микрофона");
        let writable = (0x80..=0xFFu8).filter(|c| (0..=MAX_DATA).any(|n| allowed(*c, n))).count();
        assert_eq!(writable, 15);
    }

    #[test]
    fn bands_are_sign_magnitude() {
        let bands = [-12, -3, -1, 0, 1, 2, 3, 4, 5, 12];
        assert_eq!(encode_bands(&bands)[..3], [0x8C, 0x83, 0x81]);
        assert_eq!(decode_bands(&encode_bands(&bands)), Some(bands));
        assert_eq!(decode_bands(&[0x80; 10]), Some([0; 10]));
        assert_eq!(decode_bands(&[0xFF; 10]), None);
        assert_eq!(decode_bands(&[0; 9]), None);
    }
}
