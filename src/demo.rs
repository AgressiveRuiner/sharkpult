//! Ненастоящие наушники: для тестов и окна без устройства (`--demo`).

use std::collections::{HashMap, VecDeque};
use std::time::Duration;

use crate::headset::Link;
use crate::protocol::{self, Report, cmd};

pub struct FakeHeadset {
    values: HashMap<u8, Vec<u8>>,
    orders: Vec<[u8; 6]>,
    bands: Vec<Vec<u8>>,
    queue: VecDeque<Report>,
    pub off: bool,
    pub sent: usize,
    pub silent: Vec<u8>,
    pub break_next_bands: bool,
    pub batch_open: bool,
}

fn answer(command: u8, route: u8, kind: u8, data: &[u8]) -> Report {
    let mut b = protocol::request(command, route, data);
    b[1] = 2;
    b[11] = kind;
    b[62] ^= 2 ^ kind;
    b
}

impl FakeHeadset {
    pub fn new() -> Self {
        let values = HashMap::from([
            (cmd::FIRMWARE, vec![1, 4, 4, 0]),
            (cmd::BATTERY, vec![76]),
            (cmd::CHARGING, vec![0]),
            (cmd::BALANCE, vec![10]),
            (cmd::ANC, vec![1, 3]),
            (cmd::MIC_PRESET, vec![34]),
            (cmd::MIC_BANDS, vec![5, 4, 3, 1, 0x81, 0, 2, 3, 4, 4]),
            (cmd::MIC_MUTE, vec![0]),
            (cmd::SIDETONE_ON, vec![1]),
            (cmd::SIDETONE, vec![5]),
            (cmd::AUTO_OFF, vec![15]),
            (cmd::LOW_LATENCY, vec![0]),
            (cmd::PROMPTS, vec![0, 1]),
            (cmd::DONGLE_LED, vec![1]),
            (cmd::CALL_MIX, vec![0]),
            (cmd::WHEEL, vec![0]),
        ]);
        let bands = [
            [0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
            [2, 2, 5, 5, 1, -1, 2, 3, 3, 3],
            [3, 3, 3, -1, -4, -4, 2, 3, 3, 3],
            [2, 2, 0, 0, 1, -1, -1, 3, 3, 3],
            [1, 1, -1, 0, 2, 0, 4, 4, 4, -3],
            [0; 10],
        ];
        Self {
            values,
            orders: (0..6).map(|i| [i, i, 1, u8::from(i == 1), i, 0]).collect(),
            bands: bands.iter().map(|b| protocol::encode_bands(b).to_vec()).collect(),
            queue: VecDeque::new(),
            off: false,
            sent: 0,
            silent: Vec::new(),
            break_next_bands: false,
            batch_open: false,
        }
    }

    #[cfg(test)]
    pub fn push(&mut self, command: u8, data: &[u8]) {
        self.queue.push_back(answer(command, 0x80, 2, data));
    }

    fn reply(&mut self, command: u8, data: &[u8]) -> Vec<u8> {
        if command & 0x80 == 0 {
            return match command {
                cmd::EQ_ORDER => self.orders.get(data[0] as usize).map_or(vec![0xFF; 6], |o| o.to_vec()),
                cmd::EQ_BANDS => {
                    let mut out = vec![data[0]];
                    out.extend(&self.bands[data[0] as usize]);
                    out
                }
                _ => self.values[&command].clone(),
            };
        }
        match command & 0x7F {
            cmd::EQ_BATCH => self.batch_open = data[0] == 1,
            cmd::EQ_ORDER if self.batch_open => self.orders[data[0] as usize] = data.try_into().unwrap(),
            cmd::EQ_BANDS if self.batch_open => {
                let mut bands = data[1..].to_vec();
                if std::mem::take(&mut self.break_next_bands) {
                    bands[0] = 0;
                }
                self.bands[data[0] as usize] = bands;
            }
            cmd::EQ_ORDER | cmd::EQ_BANDS => return vec![1],
            read => {
                self.values.insert(read, data.to_vec());
            }
        }
        vec![0]
    }
}

impl Link for FakeHeadset {
    fn send(&mut self, report: &Report) -> Result<(), String> {
        self.sent += 1;
        let f = protocol::parse(report).ok_or("битый кадр")?;
        if self.silent.contains(&(f.command & 0x7F)) {
            return Ok(());
        }
        let data = match (f.command, self.off) {
            (cmd::LINK, off) => vec![u8::from(!off), 0],
            (_, true) => vec![0xFF],
            _ => self.reply(f.command, &f.data),
        };
        self.queue.push_back(answer(f.command, f.route, 1, &data));
        Ok(())
    }

    fn recv(&mut self, wait: Duration) -> Result<Option<Report>, String> {
        if self.queue.is_empty() {
            std::thread::sleep(wait);
        }
        Ok(self.queue.pop_front())
    }
}
