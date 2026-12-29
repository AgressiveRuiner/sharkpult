# SharkPult

**Русский** · [English](README.en.md) · [Română](README.ro.md)

Управляет наушниками Razer BlackShark V3 Pro в Windows 10/11 без Razer Synapse. Один exe на Rust, без драйвера и прав администратора.

Проверено на имитации наушников. Проверка на настоящих ещё идёт.

![SharkPult](docs/sound.png)

![SharkPult](docs/panel.png)

## Что умеет

- Окошко у значка или на [панели WinRust](https://github.com/HuhDept/WinRust): баланс, шумоподавление и громкость каждой программы вместо микшера Windows
- Баланс игры и чата, тот же, что крутит колесо, и плашка на экране при повороте
- Шумоподавление и прозрачность, самопрослушивание
- Эквалайзер: ячейки в наушниках и автоматический выбор под игру
- Микрофон: громкость и звучание
- Заряд в трее, автовыключение, голосовые подсказки, индикатор донгла, функция колеса
- Клавиши: Ctrl+Alt+PageUp, PageDown, Home (баланс), N (шумоподавление), M (микрофон)

## 2,4 ГГц и Bluetooth

| Функция | 2,4 ГГц или кабель | Bluetooth |
|---|---|---|
| Громкость, заряд | да | да |
| Баланс игры и чата | в наушниках, работает колесо | в программе: ползунок и клавиши, без колеса |
| Шумоподавление, эквалайзер, микрофон, остальные настройки | да | нет |
| THX, улучшения голоса (их считает драйвер Razer) | нет | нет |

## Как запустить

Закройте Synapse (иначе он может перезаписать настройки) и запустите `sharkpult.exe`. Закрытое окно остаётся в трее.

## Проверка наушников

`--status файл.json` только читает настройки. `--selftest файл.json` меняет каждую и возвращает обратно.

## Безопасность

Наушникам уходят только 15 известных команд настроек. Команд прошивки и сброса в программе нет.

## Благодарности

Протокол известен благодаря [Scythe](https://github.com/havioo/scythe), [BalanceWatchdog](https://github.com/bp2008/Razer_Blackshark_V3_Pro_GameChatBalance_Watchdog), [occam](https://github.com/dappermint/occam), [SharkBar](https://github.com/lucasmonteiro58/SharkBar), [blackshark-v3-pro-xbox-linux](https://github.com/AlpSha/blackshark-v3-pro-xbox-linux), [OpenSynapse](https://github.com/A1mAssist/OpenSynapse), [blackshark-linux](https://github.com/RiskRunner0/blackshark-linux). Проект не связан с Razer. Лицензия MIT.
