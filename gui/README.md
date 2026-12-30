# wally-gui — pannello HUD per MQTT/Home Assistant (tablet a parete)

> **Dalla versione 0.3.0** le schermate si disegnano con il **Composer** del pannello web e la
> discovery non gira più nell'app. Vedi la sezione «Schermate (dalla 0.3.0)»; dove le sezioni più
> vecchie dicono altro (schede automatiche, entità nascoste, discovery nell'app), vale quella.

Interfaccia in inglese. App Rust + [Slint](https://slint.dev) 1.19 che disegna **direttamente su DRM/KMS** (nessun server grafico) e legge il touch con libinput. Gira su postmarketOS (Nura v26.12, armv7, musl).

## Struttura

| File | Contenuto |
|---|---|
| `ui/app.slint` | aspetto degli elementi HUD |
| `src/main.rs` | stato, valori degli elementi, comandi, ricarica del layout, screenshot |
| `src/layout.rs` | formato di `layout.json` (**usato anche dal pannello web**) |
| `src/discovery.rs` | parser della MQTT discovery (**usato solo dal pannello web**) |
| `src/hud.rs` | cornici luminose e indicatori, generati all'avvio nel colore scelto; icone |
| `src/mqtt.rs` | client MQTT (rumqttc) in un thread separato |
| `src/paths.rs` | **tutti i percorsi** dei file dell'app e del pannello web (vedi `../LEGGIMI.md`) |
| `src/config.rs` | lettura di `/var/lib/wally/config/gui.toml` (se manca: valori predefiniti, senza MQTT) |
| `src/cameras.rs` | formato di `cameras.json` (**usato anche dal pannello web**) |
| `src/camera.rs` | telecamere: RTSP, immagine singola HTTP, nuovi tentativi, prova dal pannello |
| `src/capture.rs` | fotocamere del tablet (V4L2 e media controller): per ora `rockchip-cif` della Miia MT-101; rotazione delle immagini |
| `src/local.rs` | un solo lettore della fotocamera, condiviso tra gli elementi sullo schermo e la webcam |
| `src/webcam.rs` | formato di `webcam.json` (**usato anche dal pannello web**) |
| `src/rtsp.rs` | webcam: server RTSP (TCP e UDP, login Digest), compressione H.264 e AAC con `ffmpeg` |
| `src/mfc.rs` | decodifica H.264 con il chip video, V4L2: decoder *stateful* (`s5p-mfc` del SM-T310) o *stateless* (Hantro dei Rockchip, Miia MT-101; request API), scelto da solo |
| `src/ffmpeg.rs`, `src/decoder.rs` | decodifica H.264 con la CPU (programma `ffmpeg`), sul PC e sui tablet senza decoder hardware (Lenovo TB-7305X); `decoder.rs` sceglie tra i due |
| `src/h264.rs` | intestazioni H.264: SPS riscritto per il video senza ritardo; per i decoder stateless SPS, PPS, fette, POC e riferimenti |
| `src/ages.rs` | da quanto tempo un valore è aggiornato o non cambia (orari in `/var/lib/wally/state/ages.json`) |
| `src/audio.rs` | uscita audio e microfono ALSA senza librerie, regolatori presi dal profilo UCM |
| `src/screen.rs` | retroilluminazione, tocchi, calibrazione del touch |
| `src/offscreen.rs` | prova sul PC senza finestra (feature `desktop`) |
| `assets/` | icone e font, condivisi con l'anteprima del composer |

## Schermate (dalla 0.3.0)

`/var/lib/wally/config/layout.json`, scritto dal composer: schede, elementi (`panel`, `button`, `switch`,
`sensor`, `climate`, `lock`, `camera`, `tabletcam`), posizioni e collegamenti MQTT. L'app controlla il file ogni secondo e lo
ricarica senza riavviarsi; se è sbagliato tiene quello precedente e segnala l'errore al pannello web.

- Posizioni in celle, separate per schermo orizzontale (`land`, 48×24) e verticale (`port`, 32×44):
  lo stesso layout si adatta a risoluzioni diverse.
- L'app si iscrive **solo** ai topic del layout.
- `client_id` predefinito (`wally-gui`, o il vecchio `tab3-gui`): si aggiungono le ultime 6 cifre del MAC, così due tablet non si
  scollegano a vicenda.
- Clima: lo stato «riscaldamento attivo» compare solo se il dispositivo ha un `action_topic`;
  altrimenti si mostra il modo scelto.
- Screenshot: creando `/run/wally/shot.request` l'app scrive `shot.png` accanto.

Per aggiungere un tipo di elemento: `KINDS` in `src/layout.rs`, `live_tile` in `src/main.rs`, il disegno in
`ui/app.slint`; nel pannello web `WIDGETS`, `FIELDS` e `drawTile` in `web/composer.js`.

### Provare sul PC

```sh
WALLY_DATA=/tmp/prova WALLY_OFFSCREEN=1280x800 wally-gui config.toml   # compilata con la feature desktop
echo "640 400" > /tmp/prova/run/tap        # simula un tocco
touch /tmp/prova/run/shot.request          # crea shot.png
```

Nella compilazione `desktop` riavvio e spegnimento sono disattivati. Le librerie del tablet valgono solo per
il target armv7 (`.cargo/config.toml`), quindi per il PC si usano quelle di sistema senza altro.

## Compilare (sul PC)

Prerequisiti, una volta sola:

```sh
# Rust con il target del tablet
rustup target add armv7-unknown-linux-musleabihf
sudo apt install clang lld pkg-config
```

Le librerie del tablet (sysroot) sono in `../sysroot`: se manca, si crea con
`../strumenti/prepara-sysroot.sh` (pacchetti Alpine/postmarketOS v26.12, circa 480 MB,
non serve pmbootstrap). Vedi `../LEGGIMI.md`.

Compilazione per il tablet (circa 3 minuti la prima volta, poi pochi secondi):

```sh
cargo build --release
# → target/armv7-unknown-linux-musleabihf/release/wally-gui  (~11 MB)
```

Provare l'interfaccia sul PC in una finestra (non ancora provato):

```sh
cargo run --release --target x86_64-unknown-linux-gnu --no-default-features --features desktop
```

## Installare e avviare sul tablet

Si installa con il pacchetto e `setup.sh` (vedi `../LEGGIMI.md`). Librerie necessarie sul tablet:

```sh
sudo apk add libinput libxkbcommon fontconfig font-dejavu libgcc
```

Per una prova rapida di un binario appena compilato, sul tablet già installato:

```sh
scp target/armv7-unknown-linux-musleabihf/release/wally-gui <tablet>:/tmp/
ssh <tablet> 'sudo rc-service wally-gui stop; sudo -u wally /tmp/wally-gui'
```

## Risultati della prima prova (21/12/2026)

- `Using Software renderer`, `Rendering at 800x1280`: avvio in **0,55 s**.
- RAM: circa **10 MB**. CPU a riposo: **0%**.
- Touch: funziona (tocchi registrati nel log).
- Avviso: `Could not prepare the virtual console: Could not open /dev/tty0: Permission denied`. Senza accesso a `tty0` Slint non può spegnere la console di testo del kernel, che potrebbe ricomparire sopra l'app. Da sistemare quando l'app diventerà un servizio all'avvio.

## Pannello MQTT (21/12/2026)

L'app si configura da sola come Home Assistant:

1. si iscrive a `homeassistant/+/+/config` e `homeassistant/+/+/+/config` (le configurazioni sono *retained*, quindi arrivano subito);
2. per ogni configurazione crea l'entità (abbreviazioni come `stat_t`, `cmd_t`, `~` espanse) e si iscrive ai topic di stato e di disponibilità;
3. se un dispositivo pubblica una nuova configurazione (per esempio dopo `homeassistant/status` = `online`) o la cancella (payload vuoto), l'elenco si aggiorna da solo.

Componenti gestiti: `switch`, `sensor`, `climate` (temperatura ±, modo, ventola), `button`, `lock`. I `tag` vengono ignorati.

Nel file di configurazione, `confirm_devices` elenca i dispositivi (per inizio del nome) che chiedono conferma prima di agire: per default il quadro elettrico (`EE_`) e il garage (`HK-`). `hide_devices` nasconde dispositivi.

Test della discovery (vanno eseguiti sul tablet, perché sul PC Slint non compila senza backend):

```sh
cargo test --release --no-run   # stampa il percorso del binario di test
scp <binario> <tablet>:/tmp/t && ssh <tablet> /tmp/t
```

Misure: RAM circa 11 MB; CPU 0% a riposo, picchi del 10-50% su un core quando arrivano valori (ridisegno software).

## Spegnimento e riavvio

Nel composer, alla voce *Sistema*, ci sono i pulsanti **Riavvia** e **Spegni** da mettere in una scheda: entrambi chiedono sempre conferma. L'app esegue `sudo -n /usr/sbin/reboot` o `sudo -n /usr/sbin/poweroff`, permessi senza password solo per questi due comandi:

```sh
# /etc/sudoers.d/wally (root:root, 0440), scritto da setup.sh
wally ALL=(root) NOPASSWD: /usr/sbin/poweroff, /usr/sbin/reboot
```

## Avvio automatico (OpenRC)

Il servizio `webserver/deploy/wally-gui.initd` viene installato da `setup.sh` come `/etc/init.d/wally-gui`:

- gira come utente di sistema `wally` (cache dei caratteri in `/var/lib/wally/state/cache`) sotto `supervise-daemon`, che lo
  riavvia dopo 3 s se termina;
- prima di partire crea `/run/wally` e scollega la console di testo del kernel (fbcon,
  `/sys/class/vtconsole/vtcon1/bind` = 0); allo stop la ricollega;
- log in `/var/log/wally/gui.log`.

L'avviso `Could not open /dev/tty0` nel log è innocuo: la console viene già spenta dal servizio.

## Batteria, Wi‑Fi e Bluetooth

Nella barra in alto, aggiornati ogni 5 s:

- **batteria** (da `/sys/class/power_supply`): icona con la percentuale all'interno, **verde** al 100%, **arancio** in
  carica, **rossa** se non si sta caricando. Se il kernel ne elenca più di una (TB-7305X, tastiere Bluetooth) vale
  quella del tablet con la percentuale, come nel pannello web;
- **Wi‑Fi**: quattro livelli (da −55, −65 e −75 dBm in su, come nel pannello web); rossa e barrata se non è collegato,
  assente se il tablet non ha il Wi‑Fi;
- **Bluetooth**: l'icona compare solo quando c'è almeno un dispositivo collegato.

Wi‑Fi e Bluetooth si leggono dal kernel (`src/radio.rs`): il segnale con nl80211, le connessioni aperte da BlueZ da
`/sys/class/bluetooth` (voci come `hci0:11`). Non servono altri pacchetti né permessi per l'utente `wally`.
Il segnale si chiede per il solo access point in uso: l'elenco delle stazioni con `brcmfmac` (SM-T310) può restare
vuoto anche a Wi‑Fi collegato. Per controllare i valori letti su un tablet: `<binario di test> --ignored --nocapture real_values`.

## Dalla versione 0.2: firmware e pannello web

L'app fa parte del **firmware Wally** insieme al pannello web (`../webserver`): si installa e si
aggiorna dalla pagina **Updates** del pannello (vedi `../webserver/README.md`).
Il programma è in `/opt/wally/current/wally-gui`; il servizio è `webserver/deploy/wally-gui.initd`.

Novità della 0.2 (impostabili dal pannello web, sezioni *MQTT* e *Schermo*):

- **schede**: automatiche (una per area della discovery) o personalizzate (`[[ui.tabs]]`), scheda «Altro»;
- **entità nascoste** (`ui.hidden_entities`) e **nomi personalizzati** (`ui.names`);
- **schermo**: spegnimento dopo `display.screen_off_secs` senza tocchi, riaccensione al tocco (il
  primo tocco non attiva comandi) o con il tasto di accensione, che lo spegne anche subito. Touchscreen e tasti si riconoscono
  dalle capacità dichiarate in `/sys/class/input` (multitocco, accensione, volume) oltre che dal nome (dalla 0.5.13);
  luminosità `display.brightness`, rotazione `display.rotation` (0/90/180/270);
- file `/var/lib/wally/state/state.json` con entità e stato MQTT, letto dal pannello web.

Permessi della retroilluminazione: regola udev `webserver/deploy/71-backlight.rules` (gruppo `video`).

### Luminosità automatica (dalla 0.5.8)

`src/light.rs` legge il sensore di luce (IIO, `cm3323`) ogni 300 ms, solo a schermo acceso. In `[display]`:
`auto_brightness` (predefinito `false`), `auto_min`/`auto_max` (1–255) e `light_dark`/`light_bright`, cioè le letture
grezze (non lux) da considerare «buio» e «piena luce». Tra i due valori la luminosità cresce per rapporti, con una
media di circa un secondo e passaggi graduali (circa 3 secondi in tutto). All'accensione dello schermo si parte subito dal valore giusto.
Si regola dalla pagina *Schermo* del pannello e si applica senza riavvio; senza sensore vale `brightness`.

## Accelerazione hardware (dalla 0.2.4)

L'app usa la GPU **Mali-400** (driver Mesa `lima`, OpenGL ES 2.0) tramite il renderer **FemtoVG** di
Slint; il display Exynos e la GPU sono uniti dal driver Mesa `exynos_dri.so` (kmsro).
Se la GPU non parte, Slint passa da solo al renderer software. Nel pannello web, pagina *Schermo*,
si può forzare il software (`display.renderer = "software"`) e vedere quale renderer è in uso.

Pacchetti necessari sul tablet (l'app ora è collegata a `libgbm.so.1`):

```sh
sudo apk add mesa-dri-gallium mesa-egl mesa-gbm mesa-gles
```

Prova della GPU: `kmscube -D /dev/dri/card0` (a app ferma) → «renderer: Mali400», «OpenGL ES 2.0 Mesa 26.3.2».

Misure a schermo acceso, senza tocchi, solo aggiornamenti MQTT e orologio (60 s ciascuna):

| Renderer | CPU (un core) | RAM |
|---|---|---|
| Software | 1,50 % | 11 MB |
| GPU (FemtoVG) | 1,85 % | 55 MB |

A riposo la GPU non fa risparmiare: FemtoVG ridisegna tutto lo schermo a ogni cambiamento, il
software solo le zone cambiate. Il vantaggio è nello scorrimento, nelle animazioni e soprattutto
nel video (scalatura e composizione dei fotogrammi fatte dalla GPU).

## Rotazione e touch (dalla 0.2.5)

Slint ruota il disegno (`SLINT_KMS_ROTATION`) ma non le coordinate del touch. L'app imposta quindi
in libinput la **matrice di calibrazione** del touchscreen (funzione `screen::touch_matrix`), tramite
`slint::BackendSelector::with_libinput_event_hook` (feature `unstable-libinput-09`, crate `input` 0.10):

| Rotazione | Matrice |
|---|---|
| 90° | `0 1 0  -1 0 1` |
| 180° | `-1 0 1  0 -1 1` |
| 270° | `0 -1 1  1 0 0` |

La matrice si applica all'evento «dispositivo aggiunto», che libinput consegna insieme al primo
tocco dopo l'avvio dell'app: quel primo tocco può non essere ancora corretto. Nel log compare
`touch: calibrazione di «MELFAS MMS114 Touchscreen» …`.

## Telecamere

Indirizzi, utente e password stanno in `/var/lib/wally/secrets/cameras.json` (root, gruppo wally, permessi 0640: l'app la legge soltanto), separati dal layout.
Ogni riquadro sceglie: dal vivo o un'immagine ogni N secondi, audio (mai / solo a schermo intero / sempre),
volume e tempo massimo a schermo intero. Il volume si regola anche dallo schermo: la scelta resta in
`/var/lib/wally/state/volumes.json` e vale finché non lo si cambia nel composer.
Il guadagno (`[audio] gain_db`, 0–24, predefinito 12) si regola dalla pagina «Audio» del pannello e si applica
senza riavvio; un limitatore tiene a bada i picchi. Le connessioni si chiudono in standby e cambiando scheda; a schermo
intero resta attiva solo la telecamera ingrandita.

- Solo **H.264**: il chip video non decodifica l'H.265. Con ONVIF il pannello propone da solo il flusso adatto (di solito quello secondario).
- Dopo una password rifiutata si aspettano 2 minuti prima di riprovare, per non farsi bloccare dalla telecamera.
- Misure sull'SM-T310, 640×360 a 15 fps: un video dal vivo circa 85% di un core su due, due video circa 105%,
  un'immagine ogni 5 s circa 2%; RAM 55–72 MB.
- Con un file `perf` in `/run/wally/` l'app scrive nel log la velocità di disegno.
- Ritardo del video: molte telecamere non dichiarano che le immagini arrivano in ordine, e il decoder ne tratteneva 16
  (un secondo a 15 fps). `src/h264.rs` completa l'intestazione e ne resta in sospeso una sola; se arrivano immagini B
  si torna all'intestazione originale. `examples/prova_ritardo.rs` misura il ritardo di decoder, rete e telecamera.
- Con il renderer software e lo schermo a 90° o 270° l'immagine dello schermo nel pannello non è disponibile (limite di Slint 1.19.1).
- Senza decoder hardware (dalla 0.5.14, Lenovo TB-7305X) serve il pacchetto `ffmpeg` (`apk add ffmpeg`): un processo per
  telecamera. Misure sul TB-7305X (Cortex-A53 a 950 MHz, un core): 640×360 ~72 immagini al secondo, 720p ~19, 1080p ~12.
  Usare il flusso secondario.
- Prove sul tablet: `examples/prova_mfc.rs` (decodifica) e `examples/prova_audio.rs` (altoparlante).
- Decoder stateless (26/12, Miia MT-101, RK3066): il kernel non legge il flusso, quindi `h264.rs`
  gli passa SPS, PPS, i campi della fetta, l'ordine delle immagini (POC, tipi 0/1/2) e
  l'elenco dei riferimenti (finestra scorrevole e operazioni MMCO). Provato bit per bit contro
  ffmpeg (`prova_mfc video.h264 0 tutte.rgba`) con baseline, main a 4 fette, high con CABAC e
  8×8, immagini B con piramide e MMCO, matrici di scala predefinite ed esplicite, 720p e 1080p.
  Non gestiti: video interlacciato (a campi) e FMO. Velocità sul RK3066: 640×360 ~70/s,
  1280×720 ~25/s, 1920×1080 ~11/s, limitata dalla conversione NV12→RGBA sulla CPU, non dal
  decoder. Le immagini B si riordinano secondo `max_num_reorder_frames` della VUI.

## Fotocamera del tablet e webcam (dalla 0.8.0)

Elemento `tabletcam` («Fotocamera del tablet» nel composer): `bind.camera` = `front` o `rear`, `rotate`
(0/90/180/270, in senso orario) e `mirror`. Sul PC (feature `desktop`) ci sono due fotocamere finte.

La **webcam** offre fotocamera e microfono come flusso RTSP, `rtsp://<tablet>:8554/webcam`, H.264 (baseline,
un'immagine completa ogni 2 s) e AAC mono a 16 kHz. Si configura dalla pagina «Webcam» del pannello, che scrive
`/var/lib/wally/secrets/webcam.json`; l'app lo rilegge senza riavviarsi. **È spenta finché non la si attiva.**
Lo stato (per il pannello) è in `/run/wally/webcam.json`.

- **Login**: Digest, oppure nessuno se lo si toglie nella pagina. L'RTSP non è cifrato: video e audio viaggiano
  in chiaro anche con la password. Non aprire la porta sul router.
- Il pannello web non ha login: chi è nella rete può cambiare queste impostazioni o scattare una foto.
- Fotocamera, microfono e `ffmpeg` sono accesi solo mentre qualcuno guarda, più 8 s; intanto nella barra in alto c'è una
  telecamera rossa. Serve il pacchetto `ffmpeg` (il pannello può installarlo). Al massimo 6 connessioni.
- I due sensori della MT-101 condividono il bus: ne funziona **uno alla volta**. La webcam ha la precedenza; un
  elemento con l'altra fotocamera scrive che è in uso.
- Se le impostazioni sono sbagliate la webcam si spegne, invece di tenere quelle precedenti come fanno layout e telecamere.
- Il primo secondo di audio è muto: l'ingresso del WM8960 si assesta con un forte colpo.
- Un altro Wally può mostrare questa webcam come telecamera RTSP normale.
- Perché non il chip video: con il kernel attuale quello dell'RK3066 comprime solo JPEG.

Misure sulla MT-101 (due Cortex-A9, 29/12/2026, di sera con luce artificiale), CPU in percento di un core:

| Webcam | Immagini/s | app | video | audio |
|---|---|---|---|---|
| anteriore 640×480, 10/s | 10 | 18% | 69% | 10% |
| posteriore 800×600, 12/s | 7–8 (limite della fotocamera con poca luce) | 57% | 120% | 12% |
| posteriore 1600×1200 | 2 | 55% | 122% | 16% |

Il solo elemento sullo schermo, senza webcam: circa 40% di un core.

### Lenovo TB-7305X (dalla 0.8.1)

Due GC2375H, driver `tb7305x-cam` (moduli del port, non di questo progetto). Il kernel dà l'immagine grezza del
sensore, 1600×1200 a 10 bit; colori, bilanciamento del bianco ed esposizione li fa `src/gc2375h.rs`, che produce
800×600 o 400×300, al massimo circa 18 immagini al secondo. Anche qui funziona **una telecamera alla volta**.
L'esposizione è a passi di 10 ms, contro lo sfarfallio delle lampade a 50 Hz.

### Samsung SM-T310 (dalla 0.8.2)

Sony ISX012 (posteriore) e SiliconFile SR130PC20 (anteriore), con i driver del kernel
[samsung-smt310-linux-alpine](https://github.com/neorob85/samsung-smt310-linux-alpine) (Linux 7.2.9). Tutti e due
hanno un ISP proprio e danno già l'immagine finita. Il kernel usa l'interfaccia fotocamere degli Exynos
(`s5p-fimc-md`): per ogni sensore `src/capture.rs` segue il collegamento sensore → ricevitore MIPI (`s5p-mipi-csis.N`)
→ `FIMC.N` → `fimc.N.capture`, lo attiva e imposta lo stesso formato su tutti i pezzi; FIMC converte in NV12 da solo.
Davanti o dietro lo dice il device tree (`orientation`) se c'è, altrimenti il nome del sensore (`sr130pc20` è
l'anteriore). Risoluzioni: posteriore da 320×240 a 1280×720 (800×480 se non se ne chiede una), anteriore da 320×240
a 640×480. Ogni sensore ha il suo percorso, ma Wally ne usa comunque **uno alla volta**.
