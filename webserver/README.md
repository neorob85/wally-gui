# tab3-web — pannello web di configurazione del Samsung SM-T310

Server web in Rust (axum) che gira **come root** sul tablet e permette di configurarlo dal browser:
**http://xxx.xxx.xxx.xxx/** (porta in `/etc/tab3/web.toml`). Un solo programma di circa 3 MB:
le pagine web (`web/`) sono incorporate al momento della compilazione.

> ⚠️ **Nessun login**: chiunque raggiunga il tablet in rete può cambiarne le impostazioni e usare
> il terminale come root. Scelta voluta: il tablet sta su una rete senza accesso esterno.

## Pagine

| Pagina | Cosa fa |
|---|---|
| Panoramica | CPU, memoria, disco, batteria, rete, stato dell'app e di MQTT; riavvio e spegnimento |
| Rete | stato Wi‑Fi, ricerca e connessione, reti salvate, IP DHCP/statico, DNS, nome host |
| Schermo | luminosità fissa o automatica con il sensore di luce (si applica senza riavvio), spegnimento automatico, rotazione |
| Composer | schermate dell'app con il drag and drop, ricerca dei dispositivi MQTT, schermo reale |
| App grafica | stato dell'app, broker MQTT, dispositivi che chiedono conferma |
| Data e ora | fuso orario, NTP (servizio `ntpd`), data e ora manuali |
| Accesso | password di `user` e `root`, chiavi SSH autorizzate |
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
| `src/onvif.rs` | legge dalla telecamera i flussi disponibili (solo durante la configurazione) |
| `src/composer.rs` | layout, ricerca dei dispositivi e ascolto dei topic, screenshot |
| `src/update.rs` | pacchetti firmware, verifica SHA‑256, attivazione con ritorno automatico |
| `src/term.rs` | terminale web |
| `web/` | `index.html`, `app.css`, `app.js` (senza framework), `vendor/` xterm.js 6.0.0 |
| `deploy/` | servizio OpenRC `tab3-web.initd`, regola udev della retroilluminazione |
| `scripts/crea-pacchetto.sh` | compila app e pannello e crea il pacchetto firmware |

## Composer (dalla 0.3.0)

Pagina `web/composer.js`. Si trascinano elementi o dispositivi sullo schermo, si ridimensionano e si collegano
ai topic; «Salva sul tablet» scrive `layout.json` e l'app si aggiorna da sola. Il layout è incluso nel backup.

- **Cerca dispositivi**: solo quando si preme. Il pannello si collega al broker con un ID proprio, legge le
  configurazioni conservate, pubblica `online` su `homeassistant/status` (non *retained*) e dopo 12 s si
  scollega. Non pubblica mai `offline`. Il risultato resta in `/etc/tab3/devices.json`.
- **Topic cambiati**: se un dispositivo dichiara dati diversi da quando è stato scelto, il composer propone
  l'aggiornamento e non cambia nulla senza conferma.
- **Ascolta topic**: per i dispositivi senza discovery, mostra i topic in transito per 6 s.
- `src/main.rs` include `layout.rs` e `discovery.rs` da `../gui/src`, e icone e font da `../gui/assets`.

Prova sul PC: `TAB3_ROOT=/cartella/di/prova tab3-web` usa quella cartella come radice dei file di
configurazione e ascolta solo su 127.0.0.1.

## Firmware e aggiornamenti

Il "firmware" è formato da app grafica e pannello web:

```
/opt/tab3/releases/<versione>/{tab3-gui, tab3-web, manifest.json}
/opt/tab3/current   → releases/<versione in uso>   (usato da entrambi i servizi)
/opt/tab3/previous  → versione precedente
```

**Creare un pacchetto** (sul PC): alzare `version` in `webserver/Cargo.toml` (e in `gui/Cargo.toml`), poi

```sh
webserver/scripts/crea-pacchetto.sh        # → dist/tab3-<versione>.tar.gz + dist/manifest.json
```

**Manuale**: pagina Aggiornamenti → trascinare il `.tar.gz`.

**Dal server**: nella pagina si imposta l'IP del server (es. `xxx.xxx.xxx.xxx`, che diventa
`http://xxx.xxx.xxx.xxx:8090/tab3`) oppure un URL completo. Il server deve offrire:

```
<base>/manifest.json        {"version":"0.2.3","bundle":"tab3-0.2.3.tar.gz","sha256":"<sha256 del pacchetto>"}
<base>/tab3-0.2.3.tar.gz
```

Basta copiare i due file di `dist/` in una cartella servita via HTTP. Con l'installazione
automatica attiva il tablet controlla ogni N ore (primo controllo 2 minuti dopo l'avvio).

**Sicurezza dell'aggiornamento**: il pacchetto viene rifiutato se un hash SHA‑256 non corrisponde.
Dopo l'attivazione uno script separato (`/run/tab3-apply.sh`) aspetta 30 s: se il pannello non
risponde con la nuova versione su `127.0.0.1` o l'app grafica non resta avviata, torna da sola
alla versione precedente. Registro in `/var/log/tab3-update.log`.

Prove fatte il 21/12/2026: pacchetto manomesso rifiutato; 0.2.1 caricata a mano e attivata;
0.2.2 scaricata da un server di prova e attivata; ritorno automatico alla versione precedente
verificato (scattato per il problema del loopback, vedi sotto).

## Prima installazione sul tablet (già fatta)

```sh
# pacchetto in /opt/tab3/releases/<versione>, poi:
ln -sfn releases/<versione> /opt/tab3/current
install -m 755 deploy/tab3-web.initd /etc/init.d/tab3-web
install -m 644 deploy/71-backlight.rules /etc/udev/rules.d/
rc-update add loopback boot        # serve: postmarketOS non attiva 127.0.0.1 da solo
apk add mesa-dri-gallium mesa-egl mesa-gbm mesa-gles   # GPU per l'app grafica (dalla 0.2.4)
rc-update add tab3-web default && rc-service tab3-web start
```

Anche il servizio dell'app grafica (`deploy/tab3-gui.initd`, installato come `/etc/init.d/tab3-gui`) usa `/opt/tab3/current/tab3-gui`.

## Note

- `lo` (127.0.0.1) era spento: postmarketOS non aveva il servizio `loopback` all'avvio. Aggiunto al runlevel `boot`.
- Log del pannello: `/var/log/tab3-web.log` (ruotato a 1 MB all'avvio del servizio).
