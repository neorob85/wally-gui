# wally-web — pannello web di configurazione dei tablet Wally

Server web in Rust (axum) che gira **come root** sul tablet e permette di configurarlo dal browser:
**http://<ip del tablet>/** (porta in `/var/lib/wally/config/web.toml`). Un solo programma di circa
3 MB: le pagine web (`web/`) sono incorporate al momento della compilazione.

**Lingua**: l'interfaccia è in inglese o in italiano; si sceglie in basso nella barra laterale e la
scelta resta nel browser (la prima volta vale la lingua del browser). Il browser manda la lingua
nell'header `X-Lang` e anche i messaggi del server arrivano tradotti. I testi sono in inglese nel
codice; le traduzioni italiane stanno in `web/i18n.js` (lato browser) e nelle macro `tr!` (lato
server, `src/util.rs`).

> ⚠️ **Nessun login**: chiunque raggiunga il tablet in rete può cambiarne le impostazioni e usare
> il terminale come root. Scelta voluta: il tablet sta su una rete senza accesso esterno.

## Pagine

| Pagina | Cosa fa |
|---|---|
| Panoramica | CPU, memoria, disco, batteria, rete, stato dell'app e di MQTT; riavvio e spegnimento |
| Rete | stato Wi‑Fi, ricerca e connessione, reti salvate, IP DHCP/statico, DNS, nome host |
| Schermo | luminosità fissa o automatica con il sensore di luce (si applica senza riavvio), spegnimento automatico, rotazione |
| Composer | schermate dell'app con il drag and drop, ricerca dei dispositivi MQTT, schermo reale |
| MQTT | stato dell'app, broker MQTT, dispositivi che chiedono conferma |
| Webcam | fotocamera e microfono del tablet come flusso RTSP: login facoltativo, qualità, rotazione, foto di prova |
| NukiHUB | serratura Nuki e keypad via Bluetooth, con le entità in Home Assistant |
| Data e ora | fuso orario, NTP (servizio `ntpd`), data e ora manuali |
| Accesso | password di `user` (SSH) e `root`, chiavi SSH autorizzate di `user` |
| Servizi | servizi OpenRC: stato, avvio/arresto/riavvio, avvio automatico |
| Registri | app, pannello, aggiornamenti, sistema (`logread`), kernel, pacchetti |
| Aggiornamenti | firmware manuale (caricamento) o dal server, ritorno alla versione precedente |
| Backup | esporta/ripristina la configurazione in JSON (contiene password Wi‑Fi e MQTT) |
| Terminale | shell di root (xterm.js + WebSocket + pseudo-terminale) |

## Struttura

| File | Contenuto |
|---|---|
| `src/main.rs` | percorsi delle API e pagine incorporate |
| `src/sys.rs` | stato, alimentazione, nome, ora, schermo, password, SSH, servizi, log, backup |
| `src/wifi.rs` | Wi‑Fi tramite `iwctl`, IP statico nei file di iwd, DNS |
| `src/gui.rs` | configurazione dell'app grafica (TOML ↔ JSON) |
| `src/cameras_api.rs` | elenco e prova delle telecamere; la password non viene mai restituita |
| `src/webcam_api.rs` | impostazioni della webcam (il flusso lo fa l'app, `gui/src/rtsp.rs`); la password non viene mai restituita |
| `src/onvif.rs` | legge dalla telecamera i flussi disponibili (solo durante la configurazione) |
| `src/composer.rs` | layout, ricerca dei dispositivi e ascolto dei topic, screenshot |
| `src/nuki/` | NukiHUB: `proto.rs` messaggi e cifratura, `ble.rs` Bluetooth (BlueZ), `mod.rs` collegamento e API, `ha.rs` MQTT e discovery |
| `src/update.rs` | pacchetti firmware, verifica SHA‑256, attivazione con ritorno automatico |
| `src/term.rs` | terminale web |
| `src/util.rs` | scrittura atomica dei file, lingua delle risposte (`tr!`) |
| `web/` | `index.html`, `app.css`, `app.js` (senza framework), `composer.js`, `nuki.js`, `webcam.js`, `i18n.js` (traduzioni), `vendor/` xterm.js 6.0.0 |
| `deploy/` | `setup.sh` (installazione e passaggio da tab3), servizi OpenRC `wally-web.initd` e `wally-gui.initd`, regola udev della retroilluminazione |
| `scripts/crea-pacchetto.sh` | compila app e pannello e crea il pacchetto firmware |

## Composer (dalla 0.3.0)

Pagina `web/composer.js`. Si trascinano elementi o dispositivi sullo schermo, si ridimensionano e si collegano
ai topic; «Salva sul tablet» scrive `layout.json` e l'app si aggiorna da sola. Il layout è incluso nel backup.

- **Cerca dispositivi**: solo quando si preme. Il pannello si collega al broker con un ID proprio, legge le
  configurazioni conservate, pubblica `online` su `homeassistant/status` (non *retained*) e dopo 12 s si
  scollega. Non pubblica mai `offline`. Il risultato resta in `/var/lib/wally/state/devices.json`.
- **Topic cambiati**: se un dispositivo dichiara dati diversi da quando è stato scelto, il composer propone
  l'aggiornamento e non cambia nulla senza conferma.
- **Ascolta topic**: per i dispositivi senza discovery, mostra i topic in transito per 6 s.
- `src/main.rs` include `paths.rs`, `layout.rs`, `cameras.rs`, `webcam.rs` e `discovery.rs` da `../gui/src`, e icone e font da `../gui/assets`.

Prova sul PC: `WALLY_DATA=/cartella/di/prova wally-web` mette in quella cartella configurazione, dati,
file temporanei e log, e ascolta solo su 127.0.0.1.

## NukiHUB (dalla 0.7.0)

Porting della parte di [Nuki Hub](https://github.com/technyon/nuki_hub) (licenza MIT) che gestisce la
serratura e il keypad. Senza una serratura associata non fa nulla e non usa il Bluetooth.

- **Associazione**: dalla pagina, con il pulsante della serratura. Modelli fino al 4.0 (associazione
  classica) e Ultra/Go/5.0 Pro (con il PIN a 6 cifre). Il tablet si registra come *bridge*; se la
  serratura usa già un Nuki Bridge o il suo Wi‑Fi/Thread si registra come *app*.
- **PIN di sicurezza**: serve per keypad, impostazioni e registro accessi. Se la serratura lo rifiuta
  non viene riprovato, perché dopo alcuni errori la serratura si blocca.
- **Stato**: la serratura segnala i cambiamenti nei suoi annunci Bluetooth; in più viene letta ogni
  30 minuti (configurazione ogni ora). Il tablet si collega solo per il tempo necessario.
- **Porta**: un comando già inviato non viene mai ripetuto; se la serratura non si raggiunge entro
  20 secondi il comando è annullato; i comandi MQTT *retained* sono ignorati.
- **Sblocca e Apri**: *Sblocca* gira solo la chiave; *Apri porta* tira anche lo scrocco, e serve se
  fuori non c'è la maniglia. Il widget della serratura sul tablet ha i pulsanti Apri, Sblocca e Blocca: dal
  composer si scelgono quelli da mostrare e il loro testo (*Apri* solo se il dispositivo dichiara
  `payload_open`); in Home Assistant è il comando *Apri* dell'entità.
- **Orari**: la serratura li tiene in UTC; pagina e MQTT usano il fuso orario del tablet.
- **Keypad**: codici (aggiunta, modifica, giorni e orari, eliminazione), nomi ed eliminazione delle
  impronte, impostazioni. Chiavi NFC e nuove impronte si aggiungono solo con l'app Nuki. Le cifre dei
  codici non arrivano mai al browser, a MQTT o ai registri.
- **MQTT**: broker e prefisso della pagina *MQTT*. Topic `wally/<nome tablet>/nuki/<dato>`, comandi in
  `wally/<nome tablet>/nuki/set/<dato>`, disponibilità in `…/available`. Le entità si creano da sole;
  spariscono quando si elimina un codice o si dissocia la serratura.
- **File**: chiavi e PIN in `/var/lib/wally/secrets/nuki.json` (solo root, **non** entra nel backup);
  elenco dei topic pubblicati in `/var/lib/wally/state/nuki-topics.json`.
- Prova del solo collegamento sul tablet, senza comandi:
  `NUKI=<indirizzo> <programma di prova> --ignored --nocapture real_lock`.

> ⚠️ Il pannello non ha login: chiunque sia nella rete può aprire la porta da questa pagina.

## Firmware e aggiornamenti

Il "firmware" è formato da app grafica e pannello web:

```
/opt/wally/releases/<versione>/{wally-gui, wally-web, setup.sh, *.initd, 71-backlight.rules, manifest.json}
/opt/wally/current   → releases/<versione in uso>   (usato da entrambi i servizi)
/opt/wally/previous  → versione precedente
```

**Creare un pacchetto** (sul PC): alzare `version` in `webserver/Cargo.toml` (e in `gui/Cargo.toml`), poi

```sh
webserver/scripts/crea-pacchetto.sh        # → dist/wally-<versione>.tar.gz + dist/manifest.json
```

**Manuale**: pagina Aggiornamenti → trascinare il `.tar.gz`.

**Dal server**: nella pagina si imposta l'IP del server (es. `xxx.xxx.xxx.xxx`, che diventa
`http://xxx.xxx.xxx.xxx:8090/wally`; se lì non trova nulla prova anche `/tab3`) oppure un URL completo.
Il server deve offrire:

```
<base>/manifest.json        {"version":"0.6.0","bundle":"wally-0.6.0.tar.gz","sha256":"<sha256 del pacchetto>"}
<base>/wally-0.6.0.tar.gz
```

Basta copiare i due file di `dist/` in una cartella servita via HTTP. Con l'installazione
automatica attiva il tablet controlla ogni N ore (primo controllo 2 minuti dopo l'avvio).

**Sicurezza dell'aggiornamento**: il pacchetto viene rifiutato se un hash SHA‑256 non corrisponde.
Dopo l'attivazione uno script separato (`/run/wally-apply.sh`) esegue `setup.sh --refresh` della nuova
versione (servizi, regola udev e regola sudo aggiornati) e aspetta 30 s: se il pannello non risponde
con la nuova versione su `127.0.0.1` o l'app grafica non resta avviata, torna da solo alla versione
precedente. Registro in `/var/log/wally/update.log`.

**Passaggio da tab3 (0.5.x)**: vedi `LEGGIMI.md`. Il pacchetto contiene anche le copie `tab3-gui` e
`tab3-web` perché i tablet 0.5.x controllano quei nomi; `TAB3_COPIES=0` le toglie.

Prove fatte il 21/12/2026: pacchetto manomesso rifiutato; 0.2.1 caricata a mano e attivata;
0.2.2 scaricata da un server di prova e attivata; ritorno automatico alla versione precedente
verificato (scattato per il problema del loopback, vedi sotto).

## Prima installazione sul tablet

Da root, con il pacchetto scompattato (vedi `LEGGIMI.md`):

```sh
sh setup.sh                         # utente wally, cartelle, /opt/wally, servizi, udev, sudo
rc-update add loopback boot        # serve: postmarketOS non attiva 127.0.0.1 da solo
apk add mesa-dri-gallium mesa-egl mesa-gbm mesa-gles   # GPU per l'app grafica
```

I servizi sono `/etc/init.d/wally-web` (root) e `/etc/init.d/wally-gui` (utente `wally`); entrambi
usano `/opt/wally/current`.

## Note

- `lo` (127.0.0.1) era spento: postmarketOS non aveva il servizio `loopback` all'avvio. Aggiunto al runlevel `boot`.
- Log: `/var/log/wally/web.log` e `gui.log` (ruotati a 1 MB all'avvio del servizio), `update.log`.
