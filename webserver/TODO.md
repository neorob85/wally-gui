# wally-web — cose da fare

Stato al 21/12/2026: firmware **0.2.5**. Il pannello è completo e collaudato, quindi restano soprattutto rifiniture.

## Da sistemare

- [ ] **Timeout degli aggiornamenti dal server**: le richieste HTTP (`ureq` in `src/update.rs`) non hanno un timeout. Se il server accetta la connessione ma non risponde, il controllo resta appeso e la pagina mostra "Attendere…" a lungo. Aggiungere un timeout, per esempio 15 s per il manifest e 5 minuti per il pacchetto.
- [ ] **Ora di sistema**: la sincronizzazione NTP è disattivata. Attivarla dalla pagina *Data e ora*, o di default, altrimenti l'orologio deriva.

## Miglioramenti possibili

- [ ] **Firma dei pacchetti** con Ed25519 (vedi `docker/server-aggiornamenti.md`, sezione Sicurezza): chiave pubblica nel firmware, campo `signature` nel manifest.
- [ ] **Identificazione verso il server**: header `X-Wally-Device: <nome>/<versione>` nelle richieste di aggiornamento, utile per il registro dei dispositivi sul server.
- [ ] **Login facoltativo**: oggi non c'è, per scelta, perché la rete è isolata. Se il tablet dovesse finire su una rete condivisa, aggiungere una password (almeno per terminale, servizi e aggiornamenti).
- [ ] **Wi‑Fi**:
  - reti nascoste (connessione indicando il nome a mano);
  - reti 802.1X (aziendali), oggi non gestite;
  - nomi di rete con due spazi consecutivi, che vengono letti male dall'output di `iwctl`.
- [ ] **Backup**: le password degli utenti non sono incluse, ed è voluto. Valutare se aggiungere al backup anche `/etc/iwd/main.conf` e la regola udev del MAC (`/etc/udev/rules.d/70-wlan0-mac.rules`).
- [ ] **Pagina Schermo**: aggiornare lo stato "accesa/spenta" della retroilluminazione in tempo reale, senza ricaricare la pagina.

## Documentazione

- [ ] Pagina sulla **wiki** per il pannello web e l'app grafica, senza toccare le pagine Hardware ed eMMC.

## Dalla 0.6.0 (Wally)

- [ ] **Provare il passaggio da tab3 su un tablet vero** (0.5.x → 0.6.0): aggiornamento, `setup.sh --migrate` dopo 90 s, ritorno a tab3 se fallisce.
- [ ] **Pulizia dei file tab3** rimasti dopo il passaggio (`/etc/tab3`, `/home/user/.config/tab3-gui`, `/home/user/.cache/tab3-gui`, `/opt/tab3`, `/etc/init.d/tab3-*`): oggi a mano.
- [ ] **Pacchetti senza le copie tab3-gui e tab3-web** (`TAB3_COPIES=0`) quando nessun tablet usa più la 0.5.x; poi togliere il modo "legacy" da `gui/src/paths.rs`.
- [ ] **Altre lingue**: aggiungere la lingua a `LANGS` e a `DICT` in `web/i18n.js` e alla macro `tr!` in `src/util.rs`.
