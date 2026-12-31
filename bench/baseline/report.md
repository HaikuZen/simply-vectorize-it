# Benchmark di vettorizzazione

- Modalità: completa
- Casi sintetici: 384
- Motori: vtracer, vtracer-cutout
- Tempo: mediana di 3 esecuzioni, un motore alla volta

Salvo indicazione contraria i valori sono medie sui casi. Più basso è meglio, tranne SSIM. Le definizioni sono in `bench/README.md`.

## Insieme sintetico

| | Casi | ΔE medio | ΔE p95 | ΔE bordi | ΔE piatte | SSIM | Contorni persi, px (oltre 1 px) | Contorni spuri, px (oltre 1 px) | Nodi | Tracciati | Fessure px² | Trasparenza px² |
| --- | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: |
| vtracer | 384 | 1,62 | 6,22 | 6,23 | 0,85 | 0,9395 | 0,661 (4,8%) | 0,911 (22,7%) | 279 | 29 | 0,0 | 0,0 |
| vtracer-cutout | 384 | 1,51 | 5,79 | 5,03 | 0,88 | 0,9375 | 0,537 (2,6%) | 0,773 (21,2%) | 502 | 28 | 0,0 | 176,9 |

Gli SVG originali hanno in media 16 nodi.

### vtracer

Per variante di ingresso:

| | Casi | ΔE medio | ΔE p95 | ΔE bordi | ΔE piatte | SSIM | Contorni persi, px (oltre 1 px) | Contorni spuri, px (oltre 1 px) | Nodi | Tracciati | Fessure px² | Trasparenza px² |
| --- | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: |
| netto | 96 | 1,15 | 4,80 | 4,91 | 0,52 | 0,9495 | 0,397 (3,9%) | 0,374 (3,4%) | 59 | 4 | 0,0 | 0,0 |
| aa | 96 | 1,54 | 5,61 | 5,74 | 0,82 | 0,9433 | 0,435 (3,8%) | 0,436 (3,8%) | 63 | 4 | 0,0 | 0,0 |
| jpeg85 | 96 | 1,73 | 6,47 | 6,62 | 0,90 | 0,9351 | 0,751 (4,9%) | 1,116 (33,6%) | 331 | 36 | 0,0 | 0,0 |
| jpeg50 | 96 | 2,07 | 8,00 | 7,66 | 1,14 | 0,9302 | 1,062 (6,8%) | 1,719 (50,1%) | 662 | 74 | 0,0 | 0,0 |

Per dimensione:

| | Casi | ΔE medio | ΔE p95 | ΔE bordi | ΔE piatte | SSIM | Contorni persi, px (oltre 1 px) | Contorni spuri, px (oltre 1 px) | Nodi | Tracciati | Fessure px² | Trasparenza px² |
| --- | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: |
| 48 px | 96 | 2,86 | 12,59 | 6,38 | 1,06 | 0,8593 | 0,518 (7,7%) | 0,905 (24,6%) | 93 | 11 | 0,0 | 0,0 |
| 128 px | 96 | 1,59 | 5,91 | 6,23 | 0,85 | 0,9427 | 0,486 (3,5%) | 0,930 (22,5%) | 196 | 20 | 0,0 | 0,0 |
| 256 px | 96 | 1,12 | 3,55 | 6,07 | 0,75 | 0,9715 | 0,691 (3,8%) | 0,897 (21,9%) | 302 | 32 | 0,0 | 0,0 |
| 512 px | 96 | 0,92 | 2,83 | 6,27 | 0,73 | 0,9847 | 0,949 (4,3%) | 0,912 (22,0%) | 523 | 54 | 0,0 | 0,0 |

Per categoria:

| | Casi | ΔE medio | ΔE p95 | ΔE bordi | ΔE piatte | SSIM | Contorni persi, px (oltre 1 px) | Contorni spuri, px (oltre 1 px) | Nodi | Tracciati | Fessure px² | Trasparenza px² |
| --- | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: |
| adiacenza | 48 | 1,10 | 4,17 | 6,67 | 0,41 | 0,9487 | 0,434 (5,1%) | 1,103 (29,2%) | 320 | 32 | 0,0 | 0,0 |
| angoli | 32 | 1,30 | 4,57 | 6,08 | 0,51 | 0,9383 | 0,381 (2,7%) | 0,817 (18,8%) | 264 | 25 | 0,0 | 0,0 |
| contrasto | 32 | 0,70 | 1,60 | 1,45 | 0,63 | 0,9753 | 3,364 (17,7%) | 0,475 (8,7%) | 48 | 3 | 0,0 | 0,0 |
| curve | 32 | 1,00 | 3,71 | 5,68 | 0,43 | 0,9576 | 0,349 (1,7%) | 0,983 (25,4%) | 231 | 28 | 0,0 | 0,0 |
| fori | 32 | 1,97 | 8,05 | 6,61 | 0,66 | 0,9349 | 0,315 (0,9%) | 0,900 (24,1%) | 489 | 61 | 0,0 | 0,0 |
| lettere | 32 | 1,48 | 5,40 | 6,84 | 0,40 | 0,9543 | 0,350 (2,1%) | 0,598 (12,5%) | 175 | 20 | 0,0 | 0,0 |
| loghi | 32 | 1,73 | 6,53 | 6,05 | 0,62 | 0,9429 | 0,343 (2,3%) | 0,868 (22,5%) | 496 | 49 | 0,0 | 0,0 |
| primitive | 48 | 0,71 | 2,06 | 5,65 | 0,33 | 0,9709 | 0,332 (1,5%) | 0,902 (25,6%) | 146 | 17 | 0,0 | 0,0 |
| sfumature | 32 | 3,85 | 16,50 | 7,89 | 3,39 | 0,9146 | 0,318 (1,7%) | 1,706 (38,9%) | 309 | 31 | 0,0 | 0,0 |
| trasparenza | 32 | 2,62 | 10,79 | 7,72 | 1,73 | 0,9206 | 0,511 (5,0%) | 0,931 (26,1%) | 305 | 28 | 0,0 | 0,0 |
| tratti | 32 | 2,10 | 8,11 | 8,04 | 0,67 | 0,8566 | 0,853 (14,3%) | 0,609 (12,5%) | 327 | 32 | 0,0 | 0,0 |

Casi peggiori per ΔE medio:

| | Casi | ΔE medio | ΔE p95 | ΔE bordi | ΔE piatte | SSIM | Contorni persi, px (oltre 1 px) | Contorni spuri, px (oltre 1 px) | Nodi | Tracciati | Fessure px² | Trasparenza px² |
| --- | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: |
| bersaglio@48-jpeg50 | 1 | 8,73 | 30,09 | 11,24 | 2,72 | 0,7983 | 0,386 (4,5%) | 1,025 (37,1%) | 392 | 43 | 0,0 | 0,0 |
| vetri@48-aa | 1 | 8,26 | 27,74 | 14,88 | 3,71 | 0,6097 | 0,443 (2,1%) | 0,482 (4,1%) | 52 | 7 | – | – |
| scudo@48-jpeg50 | 1 | 7,62 | 24,60 | 11,93 | 3,02 | 0,8366 | 0,290 (1,4%) | 1,338 (46,9%) | 302 | 34 | 0,0 | 0,0 |
| vetri@48-netto | 1 | 6,99 | 25,49 | 11,76 | 3,72 | 0,7108 | 0,224 (1,6%) | 0,259 (3,2%) | 50 | 7 | – | – |
| bersaglio@48-jpeg85 | 1 | 6,99 | 26,74 | 9,24 | 1,59 | 0,8611 | 0,338 (2,0%) | 0,763 (29,9%) | 277 | 36 | 0,0 | 0,0 |

### vtracer-cutout

Per variante di ingresso:

| | Casi | ΔE medio | ΔE p95 | ΔE bordi | ΔE piatte | SSIM | Contorni persi, px (oltre 1 px) | Contorni spuri, px (oltre 1 px) | Nodi | Tracciati | Fessure px² | Trasparenza px² |
| --- | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: |
| netto | 96 | 1,04 | 4,39 | 3,85 | 0,53 | 0,9500 | 0,281 (1,8%) | 0,258 (1,4%) | 266 | 4 | 0,0 | 118,9 |
| aa | 96 | 1,38 | 5,00 | 4,44 | 0,82 | 0,9482 | 0,279 (1,4%) | 0,279 (1,5%) | 269 | 4 | 0,0 | 121,2 |
| jpeg85 | 96 | 1,58 | 5,89 | 5,17 | 0,93 | 0,9376 | 0,624 (2,5%) | 0,968 (33,0%) | 557 | 34 | 0,0 | 194,5 |
| jpeg50 | 96 | 2,03 | 7,90 | 6,66 | 1,23 | 0,9140 | 0,964 (4,8%) | 1,586 (49,1%) | 915 | 71 | 0,0 | 268,1 |

Per dimensione:

| | Casi | ΔE medio | ΔE p95 | ΔE bordi | ΔE piatte | SSIM | Contorni persi, px (oltre 1 px) | Contorni spuri, px (oltre 1 px) | Nodi | Tracciati | Fessure px² | Trasparenza px² |
| --- | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: |
| 48 px | 96 | 2,67 | 11,43 | 5,72 | 1,11 | 0,8454 | 0,451 (5,4%) | 0,830 (23,2%) | 116 | 10 | 0,0 | 34,5 |
| 128 px | 96 | 1,44 | 5,50 | 4,98 | 0,89 | 0,9445 | 0,361 (1,5%) | 0,790 (21,0%) | 295 | 19 | 0,0 | 98,4 |
| 256 px | 96 | 1,04 | 3,47 | 4,72 | 0,77 | 0,9735 | 0,554 (1,9%) | 0,743 (20,8%) | 550 | 31 | 0,0 | 192,8 |
| 512 px | 96 | 0,88 | 2,78 | 4,70 | 0,75 | 0,9864 | 0,781 (1,7%) | 0,730 (19,9%) | 1045 | 52 | 0,0 | 381,8 |

Per categoria:

| | Casi | ΔE medio | ΔE p95 | ΔE bordi | ΔE piatte | SSIM | Contorni persi, px (oltre 1 px) | Contorni spuri, px (oltre 1 px) | Nodi | Tracciati | Fessure px² | Trasparenza px² |
| --- | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: |
| adiacenza | 48 | 0,95 | 3,56 | 5,16 | 0,44 | 0,9359 | 0,249 (1,0%) | 0,906 (26,2%) | 519 | 31 | 0,0 | 172,9 |
| angoli | 32 | 1,10 | 3,82 | 4,32 | 0,53 | 0,9573 | 0,232 (1,2%) | 0,660 (17,7%) | 506 | 24 | 0,0 | 177,5 |
| contrasto | 32 | 0,73 | 1,62 | 1,69 | 0,63 | 0,9498 | 3,227 (13,2%) | 0,301 (2,8%) | 135 | 3 | 0,0 | 53,5 |
| curve | 32 | 0,91 | 3,55 | 4,54 | 0,45 | 0,9614 | 0,216 (0,3%) | 0,831 (24,6%) | 459 | 27 | 0,0 | 158,9 |
| fori | 32 | 1,75 | 6,74 | 5,25 | 0,72 | 0,9508 | 0,210 (0,0%) | 0,793 (24,4%) | 941 | 59 | 0,0 | 327,8 |
| lettere | 32 | 1,30 | 4,95 | 5,05 | 0,43 | 0,9651 | 0,252 (0,6%) | 0,493 (11,0%) | 432 | 19 | 0,0 | 163,3 |
| loghi | 32 | 1,61 | 6,25 | 4,88 | 0,69 | 0,9300 | 0,227 (0,8%) | 0,743 (22,0%) | 824 | 47 | 0,0 | 286,7 |
| primitive | 48 | 0,69 | 1,92 | 4,63 | 0,35 | 0,9707 | 0,214 (0,0%) | 0,761 (24,8%) | 283 | 16 | 0,0 | 106,8 |
| sfumature | 32 | 3,92 | 17,07 | 7,23 | 3,49 | 0,8977 | 0,234 (0,0%) | 1,660 (40,7%) | 452 | 30 | 0,0 | 147,6 |
| trasparenza | 32 | 2,46 | 10,00 | 6,50 | 1,74 | 0,9065 | 0,417 (1,5%) | 0,787 (22,6%) | 437 | 27 | 0,0 | 147,4 |
| tratti | 32 | 1,85 | 7,29 | 6,20 | 0,69 | 0,8711 | 0,733 (12,6%) | 0,460 (10,7%) | 630 | 31 | 0,0 | 232,9 |

Casi peggiori per ΔE medio:

| | Casi | ΔE medio | ΔE p95 | ΔE bordi | ΔE piatte | SSIM | Contorni persi, px (oltre 1 px) | Contorni spuri, px (oltre 1 px) | Nodi | Tracciati | Fessure px² | Trasparenza px² |
| --- | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: |
| bersaglio@48-jpeg50 | 1 | 7,67 | 20,21 | 9,56 | 3,13 | 0,8891 | 0,228 (0,0%) | 0,902 (35,8%) | 386 | 45 | 0,0 | 98,6 |
| scudo@48-jpeg50 | 1 | 7,37 | 20,02 | 10,89 | 3,61 | 0,8075 | 0,256 (0,6%) | 1,279 (47,4%) | 345 | 34 | 0,0 | 85,1 |
| vetri@48-aa | 1 | 6,93 | 25,25 | 11,62 | 3,71 | 0,6555 | 0,281 (0,0%) | 0,283 (0,1%) | 59 | 7 | – | – |
| linee@48-jpeg85 | 1 | 6,82 | 27,59 | 15,58 | 3,05 | 0,2601 | 4,800 (100,0%) | – | 4 | 1 | 0,0 | 0,0 |
| linee@48-aa | 1 | 6,66 | 27,79 | 15,52 | 2,84 | 0,2602 | 4,800 (100,0%) | – | 4 | 1 | 0,0 | 0,0 |

## Immagini reali

Manca un SVG originale: niente distanza dei contorni. ΔE e SSIM si riferiscono all'immagine di ingresso, artefatti JPEG compresi.

| | Casi | ΔE medio | ΔE p95 | ΔE bordi | ΔE piatte | SSIM | Contorni persi, px (oltre 1 px) | Contorni spuri, px (oltre 1 px) | Nodi | Tracciati | Fessure px² | Trasparenza px² |
| --- | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: |
| figura-blu-coppa · vtracer | 1 | 1,13 | 4,43 | 6,69 | 0,32 | 0,9636 | – | – | 17839 | 1492 | 0,0 | 0,0 |
| figura-ocra-clava · vtracer | 1 | 1,44 | 6,18 | 6,64 | 0,31 | 0,9448 | – | – | 22393 | 1911 | 0,0 | 0,0 |
| figura-rossa-disco · vtracer | 1 | 1,23 | 5,54 | 6,41 | 0,29 | 0,9594 | – | – | 20325 | 1758 | 0,0 | 0,0 |
| figura-verde-spada · vtracer | 1 | 1,26 | 4,93 | 7,33 | 0,35 | 0,9598 | – | – | 16165 | 1349 | 0,0 | 0,0 |
| figura-blu-coppa · vtracer-cutout | 1 | 0,98 | 4,50 | 5,55 | 0,32 | 0,9682 | – | – | 17851 | 1445 | 0,0 | 5363,6 |
| figura-ocra-clava · vtracer-cutout | 1 | 1,23 | 6,27 | 5,43 | 0,31 | 0,9568 | – | – | 23195 | 1835 | 0,0 | 7301,2 |
| figura-rossa-disco · vtracer-cutout | 1 | 1,11 | 5,75 | 5,56 | 0,29 | 0,9595 | – | – | 21432 | 1704 | 0,0 | 6892,4 |
| figura-verde-spada · vtracer-cutout | 1 | 1,04 | 4,87 | 5,73 | 0,34 | 0,9677 | – | – | 16716 | 1319 | 0,0 | 5007,0 |

## Tempo e memoria

Dipendono dalla macchina: confrontare solo valori della stessa esecuzione.

| Motore | Ingresso | Tempo mediano, ms | Tempo massimo, ms | Picco di memoria massimo, MiB |
| --- | --- | --: | --: | --: |
| vtracer | 48 px | 0,5 | 2,6 | 0,4 |
| vtracer | 128 px | 1,9 | 11,8 | 3,2 |
| vtracer | 256 px | 5,8 | 23,7 | 6,9 |
| vtracer | 512 px | 19,8 | 68,8 | 10,1 |
| vtracer | reali | 306,8 | 471,7 | 37,8 |
| vtracer-cutout | 48 px | 0,5 | 2,1 | 0,4 |
| vtracer-cutout | 128 px | 1,9 | 10,0 | 3,2 |
| vtracer-cutout | 256 px | 5,8 | 21,3 | 6,9 |
| vtracer-cutout | 512 px | 19,7 | 60,8 | 10,1 |
| vtracer-cutout | reali | 267,7 | 421,2 | 37,8 |

## Precisione della distanza dei contorni

Cerchio di raggio 45,2 px traslato di una quantità nota, confrontato con sé stesso.

| Traslazione, px | Distanza media attesa | Misurata |
| --: | --: | --: |
| 0,00 | 0,000 | 0,000 |
| 0,05 | 0,032 | 0,029 |
| 0,10 | 0,064 | 0,060 |
| 0,25 | 0,159 | 0,144 |
| 0,50 | 0,318 | 0,293 |
| 1,00 | 0,637 | 0,605 |
