# Simply Vectorize It!

Applicazione web in Rust e WebAssembly che converte immagini raster (PNG, JPEG, BMP, GIF) in SVG. L'elaborazione avviene interamente nel browser: nessuna immagine viene inviata a un server.

## Obiettivo di qualità

Il riferimento è Vector Magic Desktop. La parità è un obiettivo da misurare, non un presupposto: si considera raggiunta, per una categoria di immagini, solo quando i criteri della sezione "Misura della qualità" sono soddisfatti.

Ordine di priorità delle categorie:

1. Loghi, icone e grafica piatta con anti-aliasing
2. Gli stessi soggetti a bassa risoluzione o con artefatti JPEG
3. Illustrazioni con molti colori e sfumature
4. Fotografie (nessun obiettivo di parità nella prima versione)

## Architettura

Repository: `simply-vectorize-it`. Workspace Cargo, con crate dal prefisso `svi-`:

| Componente | Responsabilità |
| --- | --- |
| `crates/svi-core` | Algoritmi puri: da pixel RGBA a SVG. Nessun I/O, nessuna dipendenza dal browser |
| `crates/svi-decode` | Decodifica dei file, uguale nel browser e da riga di comando |
| `crates/svi-cli` | Conversione da riga di comando, usata anche per test e benchmark |
| `crates/svi-wasm` | Binding `wasm-bindgen` su `svi-decode` e `svi-core` |
| `crates/svi-bench` | Confronto della qualità tra motori e versioni |
| `web` | Interfaccia TypeScript; il WASM gira in un Web Worker |

## Pipeline

1. **Pre-elaborazione**: gestione dell'alfa, conversione in uno spazio colore percettivo (OKLab), riduzione degli artefatti JPEG che preservi i bordi.
2. **Palette**: stima automatica del numero di colori, con possibilità di fissarlo. I pixel di anti-aliasing non devono generare colori propri.
3. **Segmentazione**: regioni connesse, fusione delle regioni spurie, classificazione dei pixel di bordo come miscela di due regioni.
4. **Contorni sub-pixel**: la posizione del bordo si ricava dalla copertura dei pixel misti, non dalla griglia dei pixel.
5. **Topologia condivisa**: ogni confine tra due regioni è una sola curva, usata da entrambe. Evita fessure e sovrapposizioni.
6. **Angoli e curve**: rilevamento degli angoli, poi fitting ai minimi quadrati con Bézier cubiche e numero minimo di nodi entro una tolleranza.
7. **Primitive**: riconoscimento di rette, cerchi, ellissi e rettangoli quando l'errore lo consente.
8. **Output SVG**: tracciati compatti, precisione configurabile, raggruppamento per colore opzionale.

I passaggi da 3 a 6 determinano gran parte della qualità percepita e hanno la precedenza sull'interfaccia.

## Misura della qualità

Corpus con due insiemi:

- **Sintetico**: SVG con licenza libera, rasterizzati a più risoluzioni, con e senza anti-aliasing e compressione JPEG. L'SVG originale è la verità di riferimento.
- **Reale**: immagini di cui si possiedono i diritti, con l'eventuale output di Vector Magic aggiunto manualmente in `bench/reference/`.

Metriche, calcolate rasterizzando il risultato:

- differenza colore media e al 95° percentile (ΔE)
- SSIM
- distanza tra contorni ottenuti e originali, in pixel (solo insieme sintetico)
- numero di nodi e di tracciati
- fessure tra regioni adiacenti
- tempo e memoria

Parità per una categoria: errore di contorno e ΔE non peggiori del riferimento, con un numero di nodi non superiore al 110%, su almeno l'80% delle immagini. Le soglie sono iniziali e vanno riviste dopo le prime misure. A queste si aggiunge un confronto visivo alla cieca.

## Tappe

- [x] **M0** Workspace, CI, corpus, benchmark e linea di base con VTracer
- [x] **M1** Pipeline completa su immagini piatte senza anti-aliasing, con confini condivisi tra regioni
- [x] **M2** Anti-aliasing e contorni sub-pixel
- [x] **M3** Angoli, fitting ottimale e primitive
- [x] **M4** Interfaccia web: caricamento, anteprima affiancata, zoom, parametri, download
- [x] **M5** Robustezza JPEG e bassa risoluzione
- [x] **M6** Editor della segmentazione: unione regioni e modifica della palette
- [x] **M7** Sfumature lineari dentro le regioni
- [x] **M8** Fusione delle fasce di una stessa sfumatura
- [x] **M9** Lettere più pulite nelle illustrazioni: giunture con l'ombra, aloni JPEG, sfondo dietro il testo
- [x] **M10** Prove su Firefox, WebKit e telefono simulato
- [x] **M11** Scritte piccole più leggibili nei JPEG: un solo inchiostro per riga, bordi dalla luminosità
- [x] **M12** Selezione facile col dito e di più forme insieme
- [x] **M13** SVG più leggeri, con lo stesso disegno
- [x] **M14** Meno nodi nelle illustrazioni dipinte
- [x] **M15** Sfumature radiali, anche ovali
- [x] **M16** Conversione più veloce, con gli stessi risultati
- [x] **M17** Bordi puliti nella grafica piatta salvata in JPEG
- [x] **M18** Icone lucide: sfumature anche su uno sfondo uniforme
- [x] **M19** Stampe a pochi inchiostri: tratteggi a colore pieno
- [x] **M20** Foto di disegni su carta: via luce, ombre e tavolo
- [x] **M21** Ritaglio, raddrizzamento e rotazione
- [x] **M22** Tratteggio fitto nelle foto di disegni
- [x] **M23** Scritte e disegni a matita nelle foto
- [x] **P1** Sole linee per un plotter a penna

Fuori ambito iniziale: EPS, PDF, AI, DXF, G-code, elaborazione in batch.

## Vincoli

- Il core deve compilare per `wasm32-unknown-unknown` e per target nativi.
- Risultati deterministici a parità di input e parametri.
- Limiti espliciti su dimensioni e memoria; un file malformato produce un errore, non un panic.
- L'SVG generato non contiene script né riferimenti esterni.
- Licenza di ogni dipendenza verificata prima dell'adozione. Potrace è GPL: non copiarne né tradurne il codice senza una scelta esplicita sulla licenza del progetto.

## Uso

Interfaccia web, su `http://127.0.0.1:8000/`. Servono Node 22.18 o successivo e `wasm-bindgen-cli` della versione indicata in `Cargo.lock`:

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.132 --locked
cd web
npm ci
npm run dev
```

"Ritaglia" sceglie una parte dell'immagine con quattro angoli da trascinare e la raddrizza in un rettangolo; se si riconosce un foglio fotografato gli angoli partono da lì. Il pulsante accanto gira l'immagine di 90 gradi.

Dopo la conversione si può toccare una forma, o un colore nel pannello, per unirla a un'altra, cambiare il colore o renderlo trasparente, con annulla e ripeti. I contorni che restano non si spostano. Ritaglio, rotazione, disegno su carta o per plotter, numero di colori, area minima e dettaglio ridividono l'immagine, quindi si bloccano finché ci sono modifiche; le modifiche non si salvano tra una visita e l'altra.

Servono Chrome o Edge 91, Firefox 114, Safari 16.4 o successivi: il WASM usa le istruzioni vettoriali.

`npm run build` produce in `web/dist/` un sito statico, con le note di licenza delle librerie incluse. A ogni aggiornamento di `main` la CI lo pubblica su <https://haikuzen.github.io/simply-vectorize-it/>, se tutti i controlli passano.

Riga di comando e benchmark:

```sh
cargo run --release -p svi-cli -- convert logo.png logo.svg
cargo run --release -p svi-cli -- convert logo.png linee.svg --plotter --hatch lines
cargo run --release -p svi-bench -- run
```

Il motore del progetto è pensato, per ora, per grafica piatta, con o senza anti-aliasing. Gli artefatti JPEG sono riconosciuti dai pixel e ridotti prima della segmentazione. Nelle illustrazioni e nelle fotografie `--detail`, da 0 a 100, regola il compromesso: valori bassi danno lettere pulite e pochi nodi, valori alti volti e colori più fedeli; se manca dipende dall'immagine. Nelle illustrazioni i contorni si semplificano, soprattutto tra colori simili, e le macchie più piccole si fondono: si perdono riflessi e particolari tenui di pochi pixel, che `--detail 100` conserva. Le righe di testo orizzontali, alte fino a 48 pixel, si riconoscono e restano pulite anche con dettaglio alto. Dove il colore cambia gradualmente le regioni ricevono una sfumatura, lineare o radiale, e le fasce di una stessa sfumatura diventano una forma sola; `--no-gradients` lascia un colore solo per forma, per esempio per taglio o stampa, e una forma modificata nell'interfaccia torna di un colore solo. Restano due limiti: le sfumature irregolari, e quelle radiali nei JPEG piccoli o molto compressi, restano divise in fasce; in un JPEG piccolo i dettagli di uno o due pixel e i colori molto vicini possono andare persi. `--paper`, nell'interfaccia "Foto di un disegno su carta", serve per un disegno fotografato: toglie luce, ombre e ciò che sta attorno al foglio, e lascia fino a sette inchiostri pieni sul bianco. Il foglio deve essere più chiaro del disegno; gli acquerelli diventano zone piatte, e si perde una striscia di qualche pixel lungo il bordo del foglio. Un tratteggio fitto si disegna a dimensione doppia (l'SVG conserva larghezza e altezza della foto): sotto i 3 pixel tra un tratto e l'altro la foto non li distingue, e incroci e tratti diventano punti o piccole macchie. I tratti a matita si riconoscono dalla grana e si disegnano continui, in un solo grigio: si perdono la pressione e il chiaroscuro sfumato col dito, e dove due tratti quasi si toccano resta qualche macchia; nelle foto oltre i 1.500 pixel le punte dei tratti, ingrandite, sono un po' sfrangiate. In una foto grande conviene prima ritagliare il foglio: se resta un pezzo di tavolo colorato la matita non si riconosce. Matite colorate, e matita insieme a inchiostri colorati o a un tratteggio fitto, seguono invece la strada degli inchiostri, con tratti interrotti. `--crop auto` cerca il foglio nella foto e lo raddrizza, `--crop x1,y1,…,x4,y4` usa gli angoli indicati, `--rotate 90` gira: valgono per qualsiasi immagine. Con più fogli nella foto `auto` ne sceglie uno; le curve e le pieghe della carta restano, e le proporzioni suppongono l'obiettivo di un telefono, con errori fino a circa il 6% se la foto è molto inclinata. `--engine vtracer` usa VTracer; `svi convert --help` elenca i parametri.

`--plotter`, nell'interfaccia "Per plotter a penna", dà un SVG di sole linee, in millimetri, con un livello per penna, pronto per un programma che ne ricavi il G-code:

| Opzione | Significato | Predefinito |
| --- | --- | --: |
| `--width-mm` | Larghezza del disegno | 200 |
| `--pen` | Spessore della penna, in mm | 0,5 |
| `--max-line` | Larghezza massima della linea, in mm | 1,5 |
| `--hatch` | Retinatura delle zone larghe: `none`, `lines`, `cross` | `none` |
| `--hatch-step` | Passo del retino per il colore più scuro, in mm; nei chiari si allarga | 1,5 |
| `--hatch-angle` | Angolo del retino, in gradi; ogni penna lo gira di altri 15 | 45 |

Fino alla larghezza massima un tratto è una linea sola lungo il centro, oltre è il suo contorno, con il retino se richiesto: si decide punto per punto. Un confine tra due colori si disegna una volta sola e il colore del foglio non si disegna. Le curve sono semplificate entro un quinto della penna e ordinate per accorciare gli spostamenti a penna alzata. Se non si indicano, il dettaglio è zero e i colori sono al massimo otto, foglio compreso; se bastano meno penne si usa `--colors`. Sul foglio si perde lo spessore variabile dei tratti; linee più vicine di una penna si uniscono, e un tratto largo circa quanto la soglia può passare da linea a contorno: conviene allora spostare `--max-line`. Foto e illustrazioni dipinte danno migliaia di linee. Il retino è solo a linee.

Metodo e limiti delle misure sono in [`bench/README.md`](bench/README.md), la linea di base in [`bench/baseline/report.md`](bench/baseline/report.md).

## Licenza

A scelta [MIT](LICENSE-MIT) o [Apache-2.0](LICENSE-APACHE). Salvo indicazione contraria, ogni contributo è rilasciato con la stessa doppia licenza.
