# wally-gui — cose da fare

Stato al 23/12/2026: firmware **0.5.0** (schermate HUD dal composer, telecamere), installato sul tablet.
Prima, al 21/12/2026: firmware **0.2.5**. GPU attiva, schermo ruotato di 90° con touch calibrato, schede,
spegnimento automatico dello schermo.

## Dalla 0.3.0

- [x] Prova sul tablet: aspetto e fluidità con la GPU, screenshot con schermo ruotato, CPU e RAM.
- [ ] Nuovi elementi del composer: luci (con luminosità), tapparelle, cronotermostato.
- [x] (0.4.x) Telecamere RTSP con audio, dal vivo o a intervalli.
- [x] (0.5.0) Telecamere configurate con ONVIF.
- [ ] Telecamere: prova con la Reolink RLC-840A vera, giudizio sull'audio, vista verticale.
- [ ] Tablet a 64 bit: seconda compilazione e pacchetti di aggiornamento distinti per architettura.

## Priorità alta

- [ ] **Video da Neolink.NET**
  - Stream RTSP (substream) mostrato in una scheda o a schermo intero.
  - Decodifica hardware con il codec MFC dell'Exynos (`s5p-mfc-dec`, `/dev/video2`), via GStreamer (`v4l2h264dec`) o FFmpeg. Fotogrammi passati alla GPU come texture.
  - Da verificare: quale stream offre Neolink.NET, risoluzione e codec del substream, latenza.
- [ ] **Riproduzione degli eventi** di Neolink.NET (`/api/events/{id}/preview`): elenco degli eventi e riproduzione della clip.
- [x] (0.3.0) **Impaginazione orizzontale**: lo schermo ora è ruotato di 90° (1280×800), ma l'interfaccia è pensata in verticale.
  - Fancoil e interruttori su due colonne, schede più compatte.
  - Scegliere l'impaginazione in base alla larghezza della finestra.

## Home Assistant / MQTT

- [ ] **Modi dei fancoil**: i dispositivi non dichiarano `modes` né `fan_modes`, quindi si usano i valori predefiniti di Home Assistant (auto/off/cool/heat/dry/fan_only e auto/low/medium/high). Verificare quali accettano davvero gli Aermec e, se serve, sovrascriverli da configurazione.
- [ ] **Componenti non ancora gestiti**: `binary_sensor`, `light`, `cover`, `fan`, `number`, `select`, `text`. Oggi non ce ne sono sul broker, ma arriveranno con nuovi dispositivi.
- [ ] **Template**: `value_template` e `command_template` (Jinja) vengono ignorati. Oggi nessun dispositivo li usa, a parte i `tag`. Valutare un supporto minimo, per esempio `{{ value_json.x }}`.
- [ ] **Disponibilità multipla** (`availability: [...]`, `availability_mode`): oggi si legge solo `availability_topic`.
- [ ] **Aggiornamento ottimistico** anche per interruttori e modi (oggi solo per la temperatura dei fancoil), con ritorno indietro se il dispositivo non conferma.
- [ ] **Area con errore di battitura**: il Sonoff dichiara `Interraato` invece di `Interrato`, e così nasce una scheda in più. Correggerlo sul dispositivo, oppure aggiungere in configurazione una mappa per rinominare le aree.
- [ ] **Eventi Frigate** (`frigate/reolink/...`): avviso a schermo per persona o auto rilevata, con istantanea. L'istantanea è già su MQTT: `frigate/reolink/person/snapshot`.
- [ ] **Il tablet come dispositivo di Home Assistant**: pubblicare con la discovery batteria, stato dello schermo, luminosità e versione del firmware, più un comando per accendere o spegnere lo schermo.

## Schermo e touch

- [ ] **Primo tocco dopo l'avvio**: la calibrazione del touch viene applicata insieme al primo evento di libinput, quindi quel primo tocco può finire nel punto sbagliato.
  - Di solito non si nota, perché il primo tocco serve a riaccendere lo schermo.
  - Soluzione definitiva: impostare la calibrazione prima che arrivi qualsiasi evento.
- [x] (0.5.7: a schermo spento il pannello non tocca più la retroilluminazione) **Riaccensione dal pannello web**: se dal pannello si cambia la luminosità mentre lo schermo è spento, la retroilluminazione si riaccende ma l'app crede che sia ancora spento, e il velo nero resta finché non si tocca lo schermo.
- [x] (0.5.7) **Luminosità automatica** con il sensore di luce `cm3323` (IIO), con un minimo e un massimo configurabili.
- [ ] **Avviso `Could not open /dev/tty0`** nel log: innocuo, perché la console la spegne il servizio. Valutare se dare all'utente l'accesso a `tty0` o silenziarlo.

## Prestazioni

- [ ] **GPU**: a riposo usa più CPU (1,85% contro 1,50%) e più RAM (55 MB contro 11 MB) del disegno software, perché FemtoVG ridisegna tutto lo schermo a ogni cambiamento.
  - Ridurre i ridisegni: aggiornare il modello solo quando cambia un valore visibile nella scheda attiva.
  - Rallentare l'orologio quando lo schermo è spento.
- [ ] **MT-101: solo 6 disegni al secondo** con un video in un riquadro (qualunque telecamera). La GPU va a 100 MHz: valutare
  nel kernel una frequenza più alta, controllando la tensione.
- [ ] **Misurare scorrimento e animazioni** in entrambi i renderer (fotogrammi al secondo) per confermare il vantaggio della GPU.
- [ ] **Schermo spento**: non ridisegnare finché c'è il velo nero.

## Codice

- [x] (0.3.0) Togliere gli avvisi del compilatore: campi mai letti `Kind::Switch::state_off` e `Entity::payload_available`.
- [x] (0.3.0) La feature `desktop` (finestra sul PC con winit) non è mai stata provata.
- [x] (0.3.0) I test della discovery si eseguono solo sul tablet, perché Slint senza backend non compila sul PC. Spostare il parser in un crate separato, testabile sul PC.
- [ ] La funzione `unstable-libinput-09` di Slint può cambiare nelle prossime versioni: ricontrollarla quando si aggiorna Slint.
