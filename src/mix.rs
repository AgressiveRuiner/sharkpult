//! Баланс «игра и чат» без донгла: программа сама меняет громкость приложений в микшере Windows.

use std::collections::HashMap;

/// Доли громкости игры и чата. В центре обе полные, к краю затихает противоположная — как у наушников.
pub fn levels(balance: u8) -> (f32, f32) {
    let b = balance.min(20) as f32 / 10.0;
    ((2.0 - b).min(1.0), b.min(1.0))
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Entry {
    /// Громкость, которую выбрал человек.
    base: f32,
    written: f32,
}

/// Помнит исходную громкость приложений, чтобы вернуть её.
#[derive(Debug, Default)]
pub struct Mixer {
    apps: HashMap<String, Entry>,
}

impl Mixer {
    /// Новая громкость приложения или `None`, если менять нечего.
    pub fn adjust(&mut self, key: &str, current: f32, factor: f32) -> Option<f32> {
        let known = self.apps.get(key).copied();
        let base = match known {
            Some(e) if (e.written - current).abs() < 0.005 => e.base,
            // Громкость тронули в микшере: пересчитываем исходную. У заглушённого в ноль её не узнать.
            Some(e) if factor < 0.05 => e.base,
            Some(_) => (current / factor).min(1.0),
            None => current,
        };
        let target = base * factor;
        self.apps.insert(key.to_string(), Entry { base, written: target });
        ((target - current).abs() >= 0.005).then_some(target)
    }

    pub fn base(&self, key: &str) -> Option<f32> {
        self.apps.get(key).map(|e| e.base)
    }

    pub fn forget(&mut self, key: &str) {
        self.apps.remove(key);
    }

    pub fn is_empty(&self) -> bool {
        self.apps.is_empty()
    }

    /// Исходные громкости: их вернёт следующий запуск, если программа упадёт.
    pub fn saved(&self) -> HashMap<String, f32> {
        self.apps.iter().map(|(k, e)| (k.clone(), e.base)).collect()
    }

    pub fn restored(saved: HashMap<String, f32>) -> Self {
        // `written` неизвестно, поэтому такое, которое ни с чем не совпадёт.
        Self { apps: saved.into_iter().map(|(k, base)| (k, Entry { base, written: -1.0 })).collect() }
    }
}

/// Какому выходу быть главным после того, как наушники сменили связь. Роли по порядку: обычная, мультимедиа, звонки.
/// `ours` выходы наушников, `wanted` те, что звучат сейчас, `before` то, что стояло до прошлого переключения.
/// Чужой выход, например колонки, не трогаем: его выбрал человек.
pub fn follow<T: PartialEq + Clone>(
    current: &[Option<T>; 3],
    ours: &[T],
    wanted: &[T; 3],
    before: Option<&[Option<T>; 3]>,
) -> [Option<T>; 3] {
    std::array::from_fn(|i| {
        let now = current[i].as_ref()?;
        if !ours.contains(now) || wanted.contains(now) {
            return None;
        }
        let old = before.and_then(|b| b[i].clone()).filter(|b| wanted.contains(b));
        Some(old.unwrap_or_else(|| wanted[i].clone()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn center_keeps_both_full() {
        assert_eq!(levels(10), (1.0, 1.0));
        assert_eq!(levels(0), (1.0, 0.0));
        assert_eq!(levels(20), (0.0, 1.0));
        assert_eq!(levels(5), (1.0, 0.5));
        assert_eq!(levels(200), (0.0, 1.0));
    }

    #[test]
    fn full_turn_returns_the_original_volume() {
        let mut m = Mixer::default();
        let mut v = 0.6;
        for b in [10, 14, 20, 15, 10] {
            if let Some(n) = m.adjust("game.exe", v, levels(b).0) {
                v = n;
            }
            assert!((v - 0.6 * levels(b).0).abs() < 0.01, "{b}: {v}");
        }
        assert!((v - 0.6).abs() < 0.005);
    }

    #[test]
    fn manual_volume_becomes_the_new_original() {
        let mut m = Mixer::default();
        assert_eq!(m.adjust("a", 1.0, 0.5), Some(0.5));
        assert_eq!(m.adjust("a", 0.5, 0.5), None);
        // Человек поставил 0.4 при половинной доле: исходная 0.8.
        assert_eq!(m.adjust("a", 0.4, 0.5), None);
        assert!((m.base("a").unwrap() - 0.8).abs() < 1e-6);
    }

    #[test]
    fn sound_follows_the_headset_but_not_the_speakers() {
        let ours = ["game", "chat", "bt"];
        let (dongle, bluetooth) = (["game", "game", "chat"], ["bt"; 3]);
        // Наушники ушли на Bluetooth, все роли стояли на Game.
        let start = [Some("game"); 3];
        assert_eq!(follow(&start, &ours, &bluetooth, None), [Some("bt"); 3]);
        // Вернулись на донгл: звонки снова на Game, как было, а не на Chat.
        assert_eq!(follow(&[Some("bt"); 3], &ours, &dongle, Some(&start)), start);
        assert_eq!(follow(&[Some("bt"); 3], &ours, &dongle, None), dongle.map(Some));
        assert_eq!(follow(&[Some("speakers"); 3], &ours, &bluetooth, None), [None; 3]);
        assert_eq!(follow(&start, &ours, &dongle, None), [None; 3]);
    }
}
