//! Проверка на настоящих наушниках: каждую настройку меняем, перечитываем и возвращаем.

use std::time::Duration;

use serde_json::{Value, json};

use crate::headset::{Anc, AncMode, Change, Headset, Link};

pub fn run<L: Link>(h: &mut Headset<L>, write: bool) -> Value {
    if let Err(e) = h.refresh() {
        return json!({ "error": format!("{e:?}") });
    }
    let before = h.state.clone();
    if !write || before.linked != Some(true) {
        return json!({ "state": before });
    }
    let mut pairs: Vec<(&str, Change, Change)> = Vec::new();
    let mut add = |name, pair: Option<(Change, Change)>| {
        if let Some((test, back)) = pair {
            pairs.push((name, test, back));
        }
    };
    let s = &before;
    add("balance", s.balance.map(|v| (Change::Balance(if v == 12 { 8 } else { 12 }), Change::Balance(v))));
    let ambient = |a: Anc| if a.mode == AncMode::Ambient { AncMode::Off } else { AncMode::Ambient };
    add("anc", s.anc.map(|a| (Change::Anc(Anc { mode: ambient(a), ..a }), Change::Anc(a))));
    add("sidetone", s.sidetone.map(|v| (Change::Sidetone(if v == 1 { 2 } else { 1 }), Change::Sidetone(v))));
    add("auto_off", s.auto_off.map(|v| (Change::AutoOff(if v == 30 { 45 } else { 30 }), Change::AutoOff(v))));
    add("prompts", s.prompts.map(|v| (Change::Prompts(!v), Change::Prompts(v))));
    add("dongle_led", s.dongle_led.map(|v| (Change::DongleLed((v + 1) % 3), Change::DongleLed(v))));
    add("call_mix", s.call_mix.map(|v| (Change::CallMix((v + 1) % 3), Change::CallMix(v))));
    add("wheel", s.wheel.map(|v| (Change::Wheel((v + 1) % 4), Change::Wheel(v))));
    if let Some(p) = s.mic_preset.filter(|p| (32..=35).contains(p)) {
        add("mic_preset", Some((Change::MicPreset(if p == 33 { 34 } else { 33 }), Change::MicPreset(p))));
    }
    if let Some(active) = s.active_slot() {
        if let Some(other) = s.slots.iter().find(|x| x.enabled && !x.active) {
            add("select_slot", Some((Change::SelectSlot(other.index), Change::SelectSlot(active.index))));
        }
        let mut bands = active.bands;
        bands[0] += if bands[0] < 6 { 1 } else { -1 };
        add(
            "slot_bands",
            Some((Change::SlotBands(active.index, bands), Change::SlotBands(active.index, active.bands))),
        );
    }
    let mut results = serde_json::Map::new();
    for (name, test, back) in pairs {
        let changed = h.change(test);
        std::thread::sleep(Duration::from_millis(100));
        let restored = h.change(back.clone()).or_else(|_| h.change(back));
        let text = |r: Result<(), _>| r.map_or_else(|e: crate::headset::Error| format!("{e:?}"), |()| "ok".into());
        results.insert(name.into(), json!({ "changed": text(changed), "restored": text(restored) }));
    }
    let _ = h.refresh();
    let same = State::comparable(&h.state) == State::comparable(&before);
    json!({ "before": before, "results": results, "after": h.state, "everything_restored": same })
}

use crate::headset::State;

impl State {
    /// Заряд за время проверки мог измениться сам.
    fn comparable(&self) -> State {
        State { battery: None, charging: None, mic_muted: None, ..self.clone() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demo::FakeHeadset;

    #[test]
    fn check_restores_everything() {
        let mut h = Headset::new(FakeHeadset::new(), true);
        let report = run(&mut h, true);
        assert_eq!(report["everything_restored"], true, "{report:#}");
        let results = report["results"].as_object().unwrap();
        assert_eq!(results.len(), 11);
        assert!(results.values().all(|r| r["changed"] == "ok" && r["restored"] == "ok"), "{report:#}");
    }
}
