# wall-gui — Wally, app grafica e pannello web per tablet a parete

Questa cartella contiene il codice di due programmi:

- **`wally-gui`**: l'app grafica a schermo intero (Rust + Slint), in `gui/`;
- **`wally-web`**: il pannello web di configurazione e aggiornamento, in `webserver/`.

Insieme formano il firmware "Wally" (fino alla 0.5.x si chiamava "tab3"). Lo stesso codice gira su
più tablet: oggi su smt310 (Samsung SM-T310), su MT-101 (Miia, RK3066) e su TB-7305X (Lenovo Tab M7,
`~/tb7305x`). La cartella non dipende da nessuno di quei progetti: contiene anche gli strumenti e le
librerie che servono per compilare.

Origine: copiata il 27/12/2026 da `~/smt310/{gui,webserver}`, versione 0.5.11. Dalla 0.6.0 il nome è
Wally, l'interfaccia è in inglese (il pannello web anche in italiano) e i dati stanno in un'unica
cartella, uguale su tutti i tablet.

## Struttura

| Percorso | Contenuto |
|---|---|
| `gui/` | sorgenti di wally-gui (vedi `gui/README.md`) |
| `webserver/` | sorgenti di wally-web (vedi `webserver/README.md`); `deploy/` ha `setup.sh`, i servizi OpenRC e la regola udev |
| `dist/` | pacchetto di aggiornamento pubblicato e `manifest.json` |
| `strumenti/` | `prepara-sysroot.sh`, `apk.static`, le chiavi pubbliche dei pacchetti, i comandi `clang-armv7` e `pkg-config-armv7` |
| `sysroot/` | librerie armv7 del tablet per compilare; si crea con `strumenti/prepara-sysroot.sh`, non è nel git |
| `compila.sh` | compila tutto e crea il pacchetto in `dist/` |

Il pannello web usa cinque file della gui (`gui/src/paths.rs`, `cameras.rs`, `discovery.rs`,
`layout.rs`, `webcam.rs`) e le sue icone e i font (`gui/assets/`): per questo `gui/` e `webserver/` devono restare
una accanto all'altra.

## Dove stanno i file sul tablet

Tutti i percorsi sono scritti in un solo file, **`gui/src/paths.rs`**, usato da entrambi i programmi
(e ripetuti in `deploy/setup.sh` e nei servizi `deploy/*.initd`). Non dipendono dal nome
dell'utente del tablet.

| Percorso | Contenuto | Proprietario |
|---|---|---|
| `/opt/wally/releases/<versione>/`, `/opt/wally/current`, `previous` | programmi | root |
| `/var/lib/wally/config/` | `gui.toml` (app, compresa la password MQTT), `layout.json`, `web.toml` (pannello) | root, gruppo wally, 0640 (`web.toml` 0600) |
| `/var/lib/wally/secrets/` | `cameras.json` (telecamere con password), `webcam.json` (webcam del tablet, con password) | root, gruppo wally, 0640 |
| | `nuki.json` (chiavi e PIN della serratura Nuki) | solo root, 0600 |
| `/var/lib/wally/state/` | stato dell'app, dispositivi trovati, tempi e volumi; anche la cache dei caratteri (`cache/`) | wally |
| `/run/wally/` | file di comando temporanei tra pannello e app (screenshot, immagini di prova…) | wally, 0770 |
| `/var/log/wally/` | `gui.log`, `web.log`, `update.log` | — |

L'app grafica gira con l'utente di sistema **`wally`** (senza password né shell, gruppi video, input,
audio, render) e può solo leggere la configurazione; il pannello web gira come root. L'utente `user`
resta quello per SSH. Un backup del pannello contiene tutto ciò che sta in `config/` e `secrets/`, tranne `nuki.json`.

## Compilare

Sul PC, una volta sola:

```sh
rustup target add armv7-unknown-linux-musleabihf
sudo apt install clang lld pkg-config
strumenti/prepara-sysroot.sh        # crea sysroot/ (circa 480 MB, non serve pmbootstrap né root)
```

Poi:

```sh
./compila.sh                        # → dist/wally-<versione>.tar.gz e dist/manifest.json
```

Oppure, per un programma solo: `cd gui && cargo build --release` (oppure `cd webserver`).

- **Prima di creare un pacchetto, alza la versione** in `gui/Cargo.toml` e `webserver/Cargo.toml`.
  Ricompilare una versione già pubblicata produce un pacchetto con un altro sha256 e riscrive
  `dist/manifest.json`.
- La sysroot è di Alpine/postmarketOS v26.12, come i tablet. Per un sistema più recente, cambia
  `PMOS` e `ALPINE` in `strumenti/prepara-sysroot.sh`, cancella `sysroot/` e rieseguilo.
- I percorsi si calcolano a partire dalla cartella stessa, quindi `wall-gui` si può spostare dove
  si vuole. Per usare una sysroot che sta altrove: `WALL_SYSROOT=/percorso ./compila.sh`.

## Installare su un tablet nuovo

Requisiti del tablet: Alpine o postmarketOS v26.12, armv7, con OpenRC; display via DRM/KMS, tocco
via libinput, retroilluminazione in `/sys/class/backlight`.

Come root, dopo aver copiato il pacchetto sul tablet:

```sh
mkdir /tmp/wally && tar -xzf wally-<versione>.tar.gz -C /tmp/wally
sh /tmp/wally/setup.sh
```

`setup.sh` crea l'utente `wally` e le cartelle, copia i programmi in `/opt/wally`, installa i servizi
`wally-gui` e `wally-web`, la regola udev e la regola sudo per riavvio e spegnimento, e avvia tutto.
Si può rieseguire quando si vuole: non sovrascrive i dati che ci sono già. Poi si configura tutto dal
pannello web, `http://<ip del tablet>/`: finché manca `gui.toml` l'app parte lo stesso, senza MQTT, e
mostra sullo schermo l'indirizzo da aprire. Le altre cose da fare a mano (servizio `loopback`, pacchetti
mesa per la GPU) sono in `webserver/README.md`.

## Tablet con la versione "tab3" (0.5.x)

Si aggiornano come sempre dal pannello (pacchetto o server). Il pacchetto 0.6 contiene anche le copie
`tab3-gui` e `tab3-web`, così il vecchio meccanismo di aggiornamento lo accetta. Poi il passaggio è
automatico:

1. la 0.6 parte ancora con i vecchi nomi e percorsi (`/opt/tab3`, `/etc/tab3`, utente `user`);
2. dopo 90 s, se è ancora la versione in uso, esegue `setup.sh --migrate`: copia configurazione,
   layout, telecamere e stato in `/var/lib/wally`, attiva `wally-gui` e `wally-web` e disattiva
   `tab3-gui` e `tab3-web`;
3. se i nuovi servizi non funzionano torna a tab3 da solo, sposta la cartella in
   `/var/lib/wally.failed-<data>` e scrive `/etc/tab3/migration-failed`, così non ci riprova
   (per riprovare: cancellare quel file e riavviare `tab3-web`).

I file vecchi (`/etc/tab3`, `/home/user/.config/tab3-gui`, `/home/user/.cache/tab3-gui`, `/opt/tab3`,
`/etc/init.d/tab3-*`) restano dove sono, disattivati: si possono cancellare a mano quando tutto
funziona. Quando nessun tablet usa più la 0.5.x, i pacchetti si possono creare senza le copie:
`TAB3_COPIES=0 ./compila.sh`.

## Cosa NON mettere qui

Password, configurazioni reali (`gui.toml`, `config.toml`, `cameras.json`, `webcam.json`), `wpa_supplicant.conf`,
chiavi private: restano sui tablet. Qui c'è solo `gui/config.example.toml`, che non contiene dati
personali.
