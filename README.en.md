# SharkPult

[Русский](README.md) · **English** · [Română](README.ro.md)

Controls the Razer BlackShark V3 Pro headset on Windows 10/11 without Razer Synapse. One Rust exe, no driver, no admin rights.

Tested on a real headset (2.4 GHz dongle, firmware 1.4.4.0): 11 settings change and return to their old values. Low latency and the microphone bands were tested only on a simulated one.

![SharkPult](docs/sound.png)

![SharkPult](docs/panel.png)

## Features

- A panel by the tray icon or on the [WinRust bar](https://github.com/HuhDept/WinRust): balance, noise cancelling and the volume of every program instead of the Windows mixer
- Game/chat balance, the same one the wheel turns, with an on-screen panel
- Noise cancelling, ambient mode, sidetone
- Windows sound follows the headset between the dongle and Bluetooth
- Equalizer: slots stored in the headset, chosen automatically per game
- Microphone: level and sound preset
- Battery in the tray, auto power-off, voice prompts, dongle light, wheel function
- Keys: Ctrl+Alt+PageUp, PageDown, Home (balance), N (noise cancelling), M (microphone)

## 2.4 GHz and Bluetooth

| Feature | 2.4 GHz or cable | Bluetooth |
|---|---|---|
| Volume, battery | yes | yes |
| Game/chat balance | in the headset, the wheel works | in the program: slider and keys, no wheel |
| Noise cancelling, equalizer, microphone, other settings | yes | no |
| THX, voice enhancements (done by Razer's driver) | no | no |

## Running

Close Synapse (it may overwrite the settings) and start `sharkpult.exe`. A closed window stays in the tray. The icon can be hidden in the app section of the settings if you open the panel from the WinRust bar.

## Checking the headset

`--status file.json` only reads the settings. `--selftest file.json` changes each one and puts it back.

## Safety

The headset only ever gets 15 known settings commands. There are no firmware or reset commands in the program.

## Credits

The protocol is known thanks to [Scythe](https://github.com/havioo/scythe), [BalanceWatchdog](https://github.com/bp2008/Razer_Blackshark_V3_Pro_GameChatBalance_Watchdog), [occam](https://github.com/dappermint/occam), [SharkBar](https://github.com/lucasmonteiro58/SharkBar), [blackshark-v3-pro-xbox-linux](https://github.com/AlpSha/blackshark-v3-pro-xbox-linux), [OpenSynapse](https://github.com/A1mAssist/OpenSynapse), [blackshark-linux](https://github.com/RiskRunner0/blackshark-linux). Not affiliated with Razer. MIT licence.
