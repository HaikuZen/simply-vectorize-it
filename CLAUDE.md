# Simply Vectorize It

`README.md` è la specifica: pipeline, metriche, tappe e vincoli. Si lavora una tappa alla volta, senza anticipare la successiva.

## Comandi

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --release --target wasm32-unknown-unknown -p svi-core -p svi-wasm
cargo deny check                                   # licenze e vulnerabilità

cd web && npm ci && npm run build                  # serve wasm-bindgen-cli, versione in Cargo.lock
npm run check && npm test && npm run e2e           # tipi, unità, Chromium (dopo build)
BROWSER=firefox npm run e2e                        # anche webkit; BROWSER_PATH per un eseguibile già installato
npm run dev                                        # http://127.0.0.1:8000/

cargo run --release -p svi-cli -- convert in.png out.svg
cargo run --release -p svi-bench -- run --quick    # pochi secondi
cargo run --release -p svi-bench -- run            # completo, circa un minuto
cargo run --release -p svi-bench -- compare bench/baseline/results.json bench/out/results.json
```

I controlli Rust e web, più il benchmark ridotto, sono gli stessi controlli della CI.

## Struttura

- `svi-core`: algoritmi puri. Nessun I/O, nessuna dipendenza dal browser, deve compilare in WASM.
  Passaggi: `mixture` (pixel di anti-aliasing) → `palette` → `regions` → `topology` → `edge` (posizione sub-pixel) → `fit` → `svg`, con `gradient` e `fusion` che danno i colori sfumati alle regioni. In `fit`, `primitive` prova prima cerchio, ellisse e rettangolo arrotondato sui contorni chiusi; altrimenti `best_breaks` sceglie insieme spigoli e curve con la programmazione dinamica. Con i bordi netti uno spigolo tra due lati esatti (`Corner::exact`) è certo: scavalcarlo con una curva costa quanto i segmenti risparmiati. Con i bordi sfumati `refine` verifica poi le forme chiuse fino a 96 pixel: confronta la copertura calcolata con quella osservata, pixel per pixel, sposta nodi e maniglie e sceglie tra la curva e una versione a spigoli. Lavora sempre sui contorni di partenza, anche quelli tolti da una modifica. Con artefatti JPEG (`denoise::estimate` > 0) `denoise` sostituisce `mixture` e `merge` fonde le regioni spurie, contando un costo fisso per regione oltre al confine e riducendo le differenze tra i colori scuri, che OKLab esagera (`even_darks`); le immagini pulite non passano mai di lì, quindi `netto` e `aa` non devono cambiare. Il JPEG conserva la tinta a metà risoluzione: `climb` ed `edge` la pesano meno della luminosità, altrimenti sposta i bordi. Nella divisione piatta `ink` dà a ogni scritta due soli colori, inchiostro e sfondo, scelti pixel per pixel sulla luminosità; `letters::find_faded` riconosce le lettere anche se sbiadite in misura diversa, ma una fila corta può essere un ornamento: ogni modifica va guardata su `re-denari` (mani e moneta) e `san-gennaro-gravel` (il Vesuvio). Il parametro `detail` abbassa le soglie di fusione e dà a ogni regione il proprio colore (volti e illustrazioni, più nodi); a zero restano zone piatte e lettere pulite. Se manca, `Noisy::divide_best` lo sceglie: 70 per le immagini dipinte, zero per le altre, che quindi non devono cambiare. `simplicity` toglie nodi solo con dettaglio maggiore di zero, per intero fino a 70 e per nulla a 100: alza il costo fisso delle regioni in `merge` e, in `Edges`, la tolleranza dei confini, di più tra colori simili; in `fit` pesa meno lo scarto. Con dettaglio maggiore di zero `letters` cerca le righe di testo nella divisione piatta e le riporta intere in quella dettagliata; lungo la riga sparisce dallo sfondo solo ciò che la riga racchiude, perché appiattirlo tutto lascerebbe un riquadro visibile: ogni modifica va controllata anche sui falsi positivi (volti, edifici: `via-di-citta` non ha testo). Con `noise` maggiore di zero `strand` unisce le catene che un confine debole divide in un nodo: si adattano come un solo filo, poi si dividono, e il confine debole finisce sul filo. Se due tratti proseguono dritti l'uno nell'altro (`departure`) decidono loro, non il contrasto: una lettera chiara sul cielo vi si distingue meno della propria ombra. Il terzo confine incontra il filo dove arriva la sua retta (`Meeting`). `halo` assorbe i filetti che il JPEG lascia accanto ai bordi netti, più scuri (o più chiari) dello sfondo: sono sottili in proporzione alla differenza di colore e lo sfondo è molto più esteso. Senza queste due condizioni sparirebbero dettagli veri (la neve di `montagna` a 48 pixel) e fasce di sfumature. Ogni confine è una sola catena, adattata e arrotondata una volta e usata nei due versi: non adattare mai i due lati separatamente. I tratti sotto le giunture hanno spessore fisso sullo schermo (`non-scaling-stroke`), altrimenti a scala ridotta le giunture riappaiono, e seguono esattamente il confine, altrimenti riappaiono ingrandendo: provare sempre entrambe. `path::Pen` scrive ogni comando in assoluto o relativo, come viene più corto, su coordinate intere già arrotondate; torna a valori assoluti almeno ogni 32 comandi, perché chi legge somma gli arrotondamenti e i due lati di un confine si scosterebbero. Nelle prove `path::absolute` riporta tutto in forma assoluta; `stats.ts` conta i nodi dai numeri, non dalle lettere.
  `Segmentation` tiene pixel, palette e regioni; `draw` applica `Edits` (colori della palette e delle regioni) e disegna. `regions::regroup` unisce le regioni vicine di colore uguale senza spezzarne nessuna; `edge` lavora sempre sulle regioni e sui colori di partenza, così una modifica non sposta i contorni. Senza modifiche `draw` deve dare lo stesso SVG di `vectorize`.
  `gradient` ricava una sfumatura lineare dai pixel interni di ogni regione, solo se spiega abbastanza variazione di colore; non tocca contorni né nodi, e una regione modificata la perde. Con artefatti JPEG e dettaglio zero ignora i pixel vicini ai bordi netti, altrimenti li scambia per sfumature: la grafica piatta pulita non deve cambiare. Le coordinate sono quelle dell'immagine (`userSpaceOnUse`), così il tratto sotto la giuntura e la forma hanno lo stesso colore. `fusion` unisce poi le fasce vicine che una sola sfumatura, fino a otto colori, descrive quasi bene quanto separate: prova la lineare e, se non basta, la radiale. `radial` ne cerca centro e schiacciamento ai minimi quadrati, e scarta subito i colori che non curvano, perché la ricerca è lenta. Un anello intero non ha una direzione e sembra una tinta uniforme: `gradient` gli dà una radiale propria, con soglie più severe nella grafica piatta JPEG, dove gli artefatti la imitano (`monogramma`, `foglia`). Una fusione non deve creare un gradino verso le regioni rimaste fuori (`around`): le medie non lo rivelano, quindi ogni modifica va guardata ingrandita sul cielo di `lago-sereno`. Ogni colore di una sfumatura è legato a quelli accanto (`TIE`), altrimenti un tratto senza pixel diventa nero. Nella grafica piatta due tinte uniformi non si fondono mai, anche se simili. Le regioni di `Segmentation` restano quelle divise, che servono senza sfumature: `draw` le raggruppa con `regroup`, e una modifica a una sola di loro scioglie il gruppo. Nell'editor `Sheet.join` ricolora quindi tutta la destinazione.
- `svi-decode`: decodifica dei file, usata da riga di comando, benchmark e browser. Non usare la decodifica del browser: darebbe pixel diversi.
- `svi-cli`: elenco dei motori (`Engine`), usato anche da `svi-bench`.
- `svi-bench`: corpus, metriche e report. Metodo e limiti in `bench/README.md`.
- `svi-wasm`: solo binding su `svi-decode` e `svi-core`.
- `web`: TypeScript senza framework. `main` (pagina) → `converter` (ciclo di vita del worker) → `worker` (WASM); `editor` è il pannello delle modifiche e tiene la cronologia; `edits`, `view` e `stats` non toccano la pagina. Il worker conserva la segmentazione finché non cambiano numero di colori, area minima o dettaglio; la pagina rimanda ogni volta tutte le modifiche, quindi un worker sostituito non perde nulla. Per interrompere una conversione si sostituisce il worker. I valori predefiniti dei parametri arrivano da `svi-core`. Le prove nel browser valgono su Chromium, Firefox e WebKit: in WebKit `naturalWidth` di un SVG cambia con la larghezza assegnata, e su canvas Firefox assottiglia i tratti, quindi le fessure si cercano nelle schermate. Con l'immagine intera nel riquadro (`fitted`) un dito scorre la pagina. Sotto i 560 pixel si vede un riquadro alla volta, e una scelta riporta al risultato. Il mouse prende la forma esatta; un dito, se quella è troppo piccola per mirarla, la più presente sotto il polpastrello (`Editor.#aim`): ingrandendo ogni forma deve restare raggiungibile. La CSP in `index.html` vieta connessioni verso altri siti: non allentarla. Nessuna dipendenza npm finisce nel sito. `licenses.mjs` raccoglie le note delle librerie nel WASM: se manca un testo la compilazione fallisce.

## Convenzioni

- Identificatori in inglese; commenti, messaggi, documentazione e commit in italiano.
- Un ingresso non valido produce un errore, mai un panic. Verificare i limiti prima di allocare.
- La velocità non deve cambiare i risultati: dopo un'ottimizzazione gli SVG vanno confrontati byte per byte. Nei passaggi lenti conta quindi anche l'ordine delle somme. `denoise::smooth` tiene i canali separati e lavora su quattro pixel insieme: con i canali alternati le istruzioni vettoriali del WASM (`.cargo/config.toml`) rallentano invece di accelerare. `RUSTFLAGS` nell'ambiente annulla quel file.
- Risultati deterministici: niente ordine di iterazione di `HashMap` né dipendenza dal numero di thread nell'output.
- `unsafe` è vietato, tranne nell'allocatore di misura di `svi-bench`.
- Nessuna affermazione sulla qualità senza i numeri del benchmark. Riportare anche i peggioramenti.
- Prima di aggiungere una dipendenza verificarne la licenza; `deny.toml` elenca quelle ammesse.
- Non copiare né tradurre codice da Potrace (GPL). VTracer e open-vectorizer sono solo riferimenti.

## Linea di base e corpus

- `bench/baseline/` si rigenera solo quando cambiano metriche, corpus, versione di VTracer o, a fine lavoro, i risultati di `svi`. I numeri di VTracer non devono cambiare insieme a quelli di `svi`. Spiegare il motivo nel commit, con miglioramenti e peggioramenti:
  `cargo run --release -p svi-bench -- run --out bench/baseline`
- Dopo una modifica al corpus sintetico: `cargo run --release -p svi-bench -- corpus --update`.
- Le immagini in `bench/corpus/real/` non vanno ricompresse: il manifest ne contiene l'impronta.
