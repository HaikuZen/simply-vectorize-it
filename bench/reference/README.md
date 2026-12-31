# SVG di motori esterni

Un file per caso, in una cartella con il nome del motore:

```
bench/reference/vector-magic/cerchio@256-aa.svg
bench/reference/vector-magic/re-denari.svg
```

- Per i casi sintetici il nome è `<immagine>@<lato>-<variante>`, con lato 48, 128, 256 o 512 e variante `netto`, `aa`, `jpeg85` o `jpeg50`.
- Per le immagini reali il nome è l'`id` del manifest.
- I raster da convertire si ottengono con `cargo run --release -p svi-bench -- corpus --export bench/out/input`.

Il benchmark li misura con le stesse metriche e confronta tutti i motori sui soli casi presenti. Basta un sottoinsieme.

La cartella `esterno/` contiene gli SVG forniti dal proprietario del repository per le immagini reali. Il programma che li ha prodotti e le sue impostazioni non sono ancora annotati: non vanno presentati come risultati di Vector Magic.
