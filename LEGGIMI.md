# wall-gui — app grafica e pannello web per tablet a parete

Questa cartella contiene il codice di due programmi:

- **`tab3-gui`**: l'app grafica a schermo intero (Rust + Slint), in `gui/`;
- **`tab3-web`**: il pannello web di configurazione e aggiornamento, in `webserver/`.

Insieme formano il firmware "tab3". Lo stesso codice gira su più tablet: oggi su smt310 (Samsung
SM-T310), su MT-101 (Miia, RK3066) e su TB-7305X (Lenovo Tab M7, `~/tb7305x`). La cartella non dipende da nessuno dei due progetti: contiene
anche gli strumenti e le librerie che servono per compilare.

Origine: copiata il 27/12/2026 da `~/smt310/{gui,webserver}`, versione 0.5.11, quella pubblicata.
Ricompilata da qui, dà programmi equivalenti a quelli pubblicati: stessa dimensione e stesse librerie;
cambiano solo i percorsi di compilazione contenuti nel binario.

## Struttura

| Percorso | Contenuto |
|---|---|
| `gui/` | sorgenti di tab3-gui (vedi `gui/README.md`) |
| `webserver/` | sorgenti di tab3-web (vedi `webserver/README.md`); `deploy/` ha i servizi OpenRC e la regola udev |
| `dist/` | pacchetto di aggiornamento pubblicato (`tab3-<versione>.tar.gz`) e `manifest.json` |
| `strumenti/` | `prepara-sysroot.sh`, `apk.static`, le chiavi pubbliche dei pacchetti, i comandi `clang-armv7` e `pkg-config-armv7` |
| `sysroot/` | librerie armv7 del tablet per compilare; si crea con `strumenti/prepara-sysroot.sh`, non è nel git |
| `compila.sh` | compila tutto e crea il pacchetto in `dist/` |

Il pannello web usa tre file della gui (`gui/src/cameras.rs`, `discovery.rs`, `layout.rs`) e le sue
icone e i font (`gui/assets/`): per questo `gui/` e `webserver/` devono restare una accanto all'altra.

## Compilare

Sul PC, una volta sola:

```sh
rustup target add armv7-unknown-linux-musleabihf
sudo apt install clang lld pkg-config
strumenti/prepara-sysroot.sh        # crea sysroot/ (circa 480 MB, non serve pmbootstrap né root)
```

Poi:

```sh
./compila.sh                        # → dist/tab3-<versione>.tar.gz e dist/manifest.json
```

Oppure, per un programma solo: `cd gui && cargo build --release` (oppure `cd webserver`).

- **Prima di creare un pacchetto, alza la versione** in `gui/Cargo.toml` e `webserver/Cargo.toml`.
  Ricompilare una versione già pubblicata produce un pacchetto con un altro sha256 e riscrive
  `dist/manifest.json`.
- La sysroot è di Alpine/postmarketOS v26.12, come i tablet. Per un sistema più recente, cambia
  `PMOS` e `ALPINE` in `strumenti/prepara-sysroot.sh`, cancella `sysroot/` e rieseguilo.
- I percorsi si calcolano a partire dalla cartella stessa, quindi `wall-gui` si può spostare dove
  si vuole. Per usare una sysroot che sta altrove: `WALL_SYSROOT=/percorso ./compila.sh`.

## Installare su un altro tablet

Requisiti del tablet:

- sistema Alpine o postmarketOS v26.12, armv7, con OpenRC;
- l'utente `user`, che esegue la gui;
- il display via DRM/KMS e il tocco via libinput;
- la retroilluminazione in `/sys/class/backlight`.

Per la prima installazione segui `webserver/README.md` ("Prima installazione sul tablet"):

1. scompatta il pacchetto in `/opt/tab3/releases/<versione>`;
2. crea il collegamento `/opt/tab3/current`;
3. installa `deploy/tab3-web.initd`, `deploy/tab3-gui.initd` e `deploy/71-backlight.rules`.

Dopo, gli aggiornamenti si fanno dal pannello web (pagina **Aggiornamenti**), caricando il pacchetto
oppure dal server indicato nelle impostazioni.

I nomi `tab3-gui`, `tab3-web` e `/opt/tab3` restano questi, perché li usa il meccanismo di
aggiornamento dei tablet già installati. Cambiarli richiede una versione di passaggio.

## Cosa NON mettere qui

Password, `config.toml` reali, `wpa_supplicant.conf`, chiavi private: restano nelle cartelle
private di ogni tablet. Qui c'è solo `gui/config.example.toml`, che non contiene dati personali.
