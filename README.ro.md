# SharkPult

[Русский](README.md) · [English](README.en.md) · **Română**

Controlează căștile Razer BlackShark V3 Pro în Windows 10/11 fără Razer Synapse. Un singur exe în Rust, fără driver și fără drepturi de administrator.

Testat pe căști reale (dongle 2,4 GHz, firmware 1.4.4.0): 11 setări se schimbă și revin la valorile inițiale. Latența redusă și benzile microfonului au fost testate doar pe căști simulate.

![SharkPult](docs/sound.png)

![SharkPult](docs/panel.png)

## Funcții

- Panou lângă pictogramă sau pe [bara WinRust](https://github.com/HuhDept/WinRust): balans, anularea zgomotului și volumul fiecărui program în locul mixerului Windows
- Balansul joc/chat, același pe care îl rotește rotița, cu panou pe ecran
- Anularea zgomotului, modul ambiental, auzirea propriei voci
- Sunetul Windows urmează căștile între dongle și Bluetooth
- Egalizator: sloturi păstrate în căști, alese automat pentru fiecare joc
- Microfon: nivel și sunet
- Baterie în bara de sistem, oprire automată, mesaje vocale, lumina dongle-ului, funcția rotiței
- Taste: Ctrl+Alt+PageUp, PageDown, Home (balans), N (anulare zgomot), M (microfon)

## 2,4 GHz și Bluetooth

| Funcție | 2,4 GHz sau cablu | Bluetooth |
|---|---|---|
| Volum, baterie | da | da |
| Balansul joc/chat | în căști, rotița funcționează | în program: cursor și taste, fără rotiță |
| Anulare zgomot, egalizator, microfon, alte setări | da | nu |
| THX, îmbunătățirea vocii (făcute de driverul Razer) | nu | nu |

## Pornire

Închideți Synapse (poate suprascrie setările) și porniți `sharkpult.exe`. Fereastra închisă rămâne în bara de sistem. Pictograma poate fi ascunsă din setările programului, dacă deschideți panoul din bara WinRust.

## Verificarea căștilor

`--status fisier.json` doar citește setările. `--selftest fisier.json` schimbă fiecare setare și o readuce.

## Siguranță

Căștile primesc doar 15 comenzi de setări cunoscute. Programul nu are comenzi de firmware sau resetare.

## Mulțumiri

Protocolul este cunoscut datorită [Scythe](https://github.com/havioo/scythe), [BalanceWatchdog](https://github.com/bp2008/Razer_Blackshark_V3_Pro_GameChatBalance_Watchdog), [occam](https://github.com/dappermint/occam), [SharkBar](https://github.com/lucasmonteiro58/SharkBar), [blackshark-v3-pro-xbox-linux](https://github.com/AlpSha/blackshark-v3-pro-xbox-linux), [OpenSynapse](https://github.com/A1mAssist/OpenSynapse), [blackshark-linux](https://github.com/RiskRunner0/blackshark-linux). Fără legătură cu Razer. Licență MIT.
