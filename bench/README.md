# Benchmark

- `corpus/synthetic/`: 33 SVG originali. I raster non sono nel repository: si rigenerano e `hashes.json` ne verifica i pixel.
- `corpus/real/`: immagini reali, senza SVG originale. Comprende quattro illustrazioni dipinte, una senza testo per scoprire le lettere riconosciute dove non ci sono.
- `corpus/photo/`: 12 SVG originali, da cui si generano finte foto di disegni su carta. `gatto` e `casa` sono serviti a scegliere le soglie, `tazza` e `foglie` solo a verificarle. Per il tratteggio fitto servono alle soglie `tratteggio` (riquadri a tratti paralleli e incrociati, con passo di 3, 4, 5, 6 e 8 pixel) e `colline`, alla verifica `sfera` e `vaso`. Per la matita (`"matita": true` nel manifest) servono alle soglie `appunti` e `mela`, alla verifica `ricetta` e `barca`. Quelli di verifica vanno guardati dopo, mai durante le regolazioni.
- `corpus/plotter/`: 4 SVG originali misurati in millimetri, per i disegni a sole linee. `larghezze` e `insegna` servono alle soglie, `mappa` e `fiore` alla verifica.
- `reference/`: SVG prodotti da motori esterni, aggiunti a mano. `vector-magic/` copre `re-bastoni` e `re-denari`.
- `baseline/`: risultati di VTracer e di `svi` all'ultima tappa, da confrontare con ogni versione successiva.

## Casi

Ogni SVG diventa un'immagine quadrata di 48, 128, 256 e 512 px in quattro varianti: 33 × 4 × 4 = 528 casi.

| Variante | Ingresso |
| --- | --- |
| `netto` | Senza anti-aliasing |
| `aa` | Con anti-aliasing |
| `jpeg85`, `jpeg50` | Con anti-aliasing, poi JPEG 4:2:0 a qualità 85 o 50 |

Il riferimento è sempre l'SVG originale, mai l'ingresso degradato. JPEG non ha trasparenza, quindi in quelle varianti il riferimento sta su sfondo bianco. Per le immagini reali il riferimento è l'ingresso stesso.

Le finte foto sono 12 × 2 = 24 casi da 768 px: `finestra` ha un'ombra fredda e sfumata, `lampada` una luce calda che cala lontano dal centro e più grana. Attorno al foglio c'è un tavolo; poi sfocatura, rumore e JPEG 4:2:0 a qualità 90. Il riferimento è il disegno su bianco. Nei disegni a matita il tono cambia con la pressione e con la grana della carta, e una cancellatura lascia un alone; il riferimento ha un grigio solo, quindi una parte del ΔE non può sparire: contano di più distanza dei contorni, nodi e tracciati. Il motore `svi-carta` è `svi` con `--paper`. Queste foto non entrano nelle medie degli altri casi.

Le stesse 24 scene ci sono anche di sbieco (`…-sbieco`, 1216 px), viste da un telefono inclinato di circa 27 gradi e girato di 16. Si raddrizzano con gli angoli giusti, che si conoscono, e si convertono con `svi-carta`: la differenza dalle foto dritte è il costo del raddrizzamento. Il tempo non comprende il ritaglio, e le misure adattano l'SVG al riferimento, quindi non vedono un errore di proporzioni: lo controllano le prove di `svi-core`. Le prove di `svi-bench` verificano che gli angoli proposti distino meno di 10 pixel da quelli veri.

I disegni per plotter sono 4 × 2 = 8 casi da 800 px (`aa` e `jpeg85`) con il motore `svi-plotter`, e le 16 finte foto dritte senza tratteggio fitto con `svi-carta-plotter`, che ha una larghezza massima di 2 mm. In entrambi il foglio è largo 200 mm, la penna è da 0,5 mm e il retino è a linee. Non entrano nelle medie degli altri casi.

## Metriche

- **ΔE**: CIEDE2000 tra riferimento e risultato, entrambi rasterizzati con anti-aliasing alla dimensione dell'ingresso. Con la trasparenza si misura su bianco e su nero. "Bordi" comprende i pixel entro un pixel da un salto di almeno 8/255; "piatte" tutti gli altri.
- **SSIM**: sulla luminanza, finestra gaussiana 11×11 con σ 1,5.
- **Gradini**: quota di coppie di pixel vicini, lontane dai bordi, in cui il risultato salta di almeno 1 in CIELAB oltre la pendenza del riferimento, stimata su quattro pixel per lato. Rivela le fasce dove il riferimento sfuma. Va letta insieme a ΔE: un solo colore piatto al posto di una sfumatura non ha gradini, ma è sbagliato.
- **Contorni**: i disegni sono rasterizzati a 8 campioni per pixel senza anti-aliasing. Un contorno è un salto di almeno 8/255 tra campioni vicini. *Persi* misura dal riferimento al risultato, *spuri* dal risultato al riferimento. Tra parentesi la quota di contorno oltre 1 px.
- **Nodi e tracciati**: contati sulla geometria normalizzata da usvg, con la stessa regola per tutti. Un cerchio vale 4 nodi, comunque sia scritto.
- **Fessure**: area scoperta dove il riferimento è opaco, misurata a 4 campioni per pixel senza anti-aliasing. Rivela i buchi nella geometria.
- **Trasparenza**: alfa mancante con l'anti-aliasing. È maggiore di zero anche senza fessure, quando due forme si toccano senza sovrapporsi: molti visualizzatori mostrano lì una linea sottile.
- **Disegni per plotter**: distanza, in millimetri, tra le linee disegnate e quelle originali: la linea centrale dei tratti fino alla larghezza massima, il contorno degli altri. Tra parentesi la parte oltre 0,5 mm, cioè una penna. Poi lunghezza rispetto all'originale, linee staccate (ognuna è un'alzata della penna), segmenti, e quota del retino che cade sullo sfondo. Quest'ultima si legge su una griglia da 0,2 mm: qualche millesimo indica un retino appoggiato al bordo, non fuori.
- **Tempo e memoria**: mediana di più esecuzioni e picco dell'heap, un motore alla volta.

## Limiti

- La distanza dei contorni sottostima leggermente gli spostamenti: il report riporta la misura su spostamenti noti.
- Le distanze sono limitate al 10% del lato. Un contorno perso del tutto pesa quindi di più nelle immagini grandi: guardare anche la quota oltre 1 px.
- Un salto inferiore a 8/255 non conta come contorno, né nel riferimento né nel risultato.
- Sulle immagini reali, riprodurre gli artefatti JPEG migliora ΔE e SSIM. Lì vanno letti insieme al numero di nodi. Nei tratteggi il ΔE premia addirittura le toppe grigie, o l'assenza del tratto, rispetto a un tratto sottile a colore pieno: per quelli decidono `marina` e `pera`, di cui si conosce il disegno esatto.
- Le medie delle immagini reali si confrontano solo a parità di corpus: cinque sono state aggiunte dopo la tappa M6, quattro (`verdechiaro`, `volpe-cuoca`, `birra-del-molo`, `icone-lucide`) nella M17. Lo stesso vale per i casi sintetici: `bottone`, `pillola` e `biglia` ci sono dalla tappa M15, `anelli` e `strisce` dalla M18. Questi due sono tinte uniformi in ordine: non devono diventare una sfumatura. `marina` e `pera`, disegni a tratteggio, ci sono dalla M19.
- Nelle finte foto il ΔE senza `--paper` è alto soprattutto perché il foglio non è bianco: per giudicare i tratti guardare ΔE sui bordi e distanza dei contorni. Sono comunque foto finte: mancano pieghe, curve della carta, sfocatura irregolare. La matita in particolare è una simulazione, mai confrontata con foto vere.
- I disegni per plotter si misurano sul tracciato: nessuno è stato eseguito con una macchina vera, e il tempo di disegno non si stima. L'originale di un tratto largo quasi quanto la soglia è incerto: nel corpus le larghezze vicine alla soglia sono evitate.
- Il corpus sintetico è geometrico e scritto per questo progetto: non rappresenta da solo i loghi reali.

I JPEG del corpus sono prodotti con `jpeg-encoder`. This software is based in part on the work of the Independent JPEG Group.
