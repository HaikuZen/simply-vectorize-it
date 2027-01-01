# Benchmark di vettorizzazione

- Modalità: completa
- Casi sintetici: 416
- Motori: svi, vector-magic, vtracer, vtracer-cutout
- Tempo: mediana di 3 esecuzioni, un motore alla volta

Salvo indicazione contraria i valori sono medie sui casi. Più basso è meglio, tranne SSIM. Le definizioni sono in `bench/README.md`.

## Insieme sintetico

| | Casi | ΔE medio | ΔE p95 | ΔE bordi | ΔE piatte | SSIM | Contorni persi, px (oltre 1 px) | Contorni spuri, px (oltre 1 px) | Nodi | Tracciati | Fessure px² | Trasparenza px² |
| --- | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: |
| svi | 416 | 0,51 | 1,78 | 1,61 | 0,21 | 0,9845 | 0,119 (0,6%) | 1,157 (6,4%) | 103 | 14 | 0,0 | 0,0 |
| vtracer | 416 | 1,82 | 7,11 | 6,41 | 0,89 | 0,9319 | 0,665 (5,7%) | 0,896 (22,3%) | 397 | 42 | 0,0 | 0,0 |
| vtracer-cutout | 416 | 1,72 | 6,74 | 5,28 | 0,93 | 0,9286 | 0,548 (3,5%) | 0,763 (20,8%) | 647 | 40 | 0,0 | 206,0 |

Gli SVG originali hanno in media 39 nodi.

### svi

Per variante di ingresso:

| | Casi | ΔE medio | ΔE p95 | ΔE bordi | ΔE piatte | SSIM | Contorni persi, px (oltre 1 px) | Contorni spuri, px (oltre 1 px) | Nodi | Tracciati | Fessure px² | Trasparenza px² |
| --- | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: |
| netto | 104 | 0,44 | 2,17 | 1,91 | 0,02 | 0,9791 | 0,158 (0,7%) | 1,206 (5,9%) | 63 | 11 | 0,0 | 0,1 |
| aa | 104 | 0,18 | 0,77 | 0,65 | 0,02 | 0,9905 | 0,060 (0,2%) | 1,124 (5,8%) | 87 | 12 | 0,0 | 0,0 |
| jpeg85 | 104 | 0,60 | 1,76 | 1,75 | 0,32 | 0,9848 | 0,123 (0,7%) | 1,124 (6,0%) | 102 | 13 | 0,0 | 0,0 |
| jpeg50 | 104 | 0,82 | 2,41 | 2,14 | 0,48 | 0,9835 | 0,133 (0,9%) | 1,173 (7,7%) | 160 | 19 | 0,0 | 0,0 |

Per dimensione:

| | Casi | ΔE medio | ΔE p95 | ΔE bordi | ΔE piatte | SSIM | Contorni persi, px (oltre 1 px) | Contorni spuri, px (oltre 1 px) | Nodi | Tracciati | Fessure px² | Trasparenza px² |
| --- | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: |
| 48 px | 104 | 1,18 | 4,55 | 2,22 | 0,43 | 0,9615 | 0,164 (1,6%) | 0,318 (5,4%) | 41 | 7 | 0,0 | 0,0 |
| 128 px | 104 | 0,42 | 1,34 | 1,61 | 0,14 | 0,9873 | 0,113 (0,5%) | 0,681 (6,3%) | 81 | 13 | 0,0 | 0,0 |
| 256 px | 104 | 0,26 | 0,76 | 1,37 | 0,13 | 0,9929 | 0,102 (0,2%) | 1,267 (6,9%) | 120 | 16 | 0,0 | 0,1 |
| 512 px | 104 | 0,19 | 0,46 | 1,26 | 0,13 | 0,9962 | 0,095 (0,2%) | 2,361 (7,0%) | 170 | 19 | 0,0 | 0,1 |

Per categoria:

| | Casi | ΔE medio | ΔE p95 | ΔE bordi | ΔE piatte | SSIM | Contorni persi, px (oltre 1 px) | Contorni spuri, px (oltre 1 px) | Nodi | Tracciati | Fessure px² | Trasparenza px² |
| --- | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: |
| adiacenza | 48 | 0,42 | 0,75 | 2,22 | 0,20 | 0,9830 | 0,143 (0,4%) | 0,147 (0,7%) | 66 | 7 | 0,0 | 0,4 |
| angoli | 32 | 0,23 | 0,79 | 0,79 | 0,11 | 0,9962 | 0,050 (0,0%) | 0,054 (0,2%) | 35 | 4 | 0,0 | 0,0 |
| contrasto | 32 | 0,34 | 0,63 | 0,57 | 0,31 | 0,9956 | 0,124 (0,1%) | 0,123 (0,0%) | 32 | 4 | 0,0 | 0,0 |
| curve | 32 | 0,23 | 0,48 | 1,23 | 0,10 | 0,9953 | 0,090 (0,1%) | 0,091 (0,2%) | 22 | 4 | 0,0 | 0,0 |
| fori | 32 | 0,46 | 1,45 | 1,16 | 0,24 | 0,9964 | 0,061 (0,0%) | 0,064 (0,2%) | 22 | 5 | 0,0 | 0,0 |
| lettere | 32 | 0,34 | 1,61 | 1,58 | 0,02 | 0,9926 | 0,101 (0,1%) | 0,168 (2,2%) | 144 | 22 | 0,0 | 0,0 |
| loghi | 32 | 0,61 | 1,94 | 1,69 | 0,27 | 0,9876 | 0,113 (0,3%) | 0,112 (0,3%) | 72 | 8 | 0,0 | 0,0 |
| primitive | 48 | 0,18 | 0,28 | 1,01 | 0,10 | 0,9969 | 0,081 (0,1%) | 0,084 (0,2%) | 12 | 2 | 0,0 | 0,0 |
| scritte | 32 | 1,96 | 9,06 | 3,83 | 0,44 | 0,9383 | 0,269 (5,3%) | 0,166 (1,5%) | 481 | 80 | 0,0 | 0,0 |
| sfumature | 32 | 0,77 | 2,77 | 2,24 | 0,53 | 0,9533 | 0,158 (0,2%) | 13,596 (72,8%) | 243 | 20 | 0,0 | 0,0 |
| trasparenza | 32 | 0,41 | 1,09 | 1,56 | 0,21 | 0,9850 | 0,145 (0,5%) | 0,163 (1,3%) | 76 | 6 | 0,0 | 0,0 |
| tratti | 32 | 0,37 | 1,75 | 1,51 | 0,06 | 0,9878 | 0,096 (0,7%) | 0,154 (2,9%) | 97 | 13 | 0,0 | 0,0 |

Casi peggiori per ΔE medio:

| | Casi | ΔE medio | ΔE p95 | ΔE bordi | ΔE piatte | SSIM | Contorni persi, px (oltre 1 px) | Contorni spuri, px (oltre 1 px) | Nodi | Tracciati | Fessure px² | Trasparenza px² |
| --- | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: |
| titoli@48-netto | 1 | 5,50 | 30,10 | 7,85 | 0,00 | 0,6715 | 0,914 (25,0%) | 0,197 (0,0%) | 105 | 27 | 0,0 | 0,0 |
| etichetta@48-jpeg50 | 1 | 5,28 | 17,34 | 6,34 | 2,77 | 0,8972 | 0,484 (13,7%) | 0,180 (0,2%) | 77 | 17 | 0,0 | 0,0 |
| etichetta@48-jpeg85 | 1 | 5,08 | 17,12 | 6,05 | 2,77 | 0,8868 | 0,486 (13,3%) | 0,165 (0,1%) | 79 | 17 | 0,0 | 0,0 |
| etichetta@48-netto | 1 | 5,07 | 27,37 | 7,19 | 0,00 | 0,7606 | 0,634 (17,4%) | 0,193 (0,1%) | 85 | 21 | 0,0 | 0,0 |
| scudo@48-jpeg50 | 1 | 4,18 | 15,08 | 5,96 | 2,29 | 0,9394 | 0,202 (2,4%) | 0,169 (0,6%) | 79 | 9 | 0,0 | 0,0 |

### vector-magic

Per variante di ingresso:

| | Casi | ΔE medio | ΔE p95 | ΔE bordi | ΔE piatte | SSIM | Contorni persi, px (oltre 1 px) | Contorni spuri, px (oltre 1 px) | Nodi | Tracciati | Fessure px² | Trasparenza px² |
| --- | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: |

Per dimensione:

| | Casi | ΔE medio | ΔE p95 | ΔE bordi | ΔE piatte | SSIM | Contorni persi, px (oltre 1 px) | Contorni spuri, px (oltre 1 px) | Nodi | Tracciati | Fessure px² | Trasparenza px² |
| --- | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: |

Per categoria:

| | Casi | ΔE medio | ΔE p95 | ΔE bordi | ΔE piatte | SSIM | Contorni persi, px (oltre 1 px) | Contorni spuri, px (oltre 1 px) | Nodi | Tracciati | Fessure px² | Trasparenza px² |
| --- | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: |

### vtracer

Per variante di ingresso:

| | Casi | ΔE medio | ΔE p95 | ΔE bordi | ΔE piatte | SSIM | Contorni persi, px (oltre 1 px) | Contorni spuri, px (oltre 1 px) | Nodi | Tracciati | Fessure px² | Trasparenza px² |
| --- | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: |
| netto | 104 | 1,39 | 5,89 | 5,16 | 0,61 | 0,9341 | 0,467 (5,8%) | 0,366 (3,2%) | 93 | 8 | 0,0 | 0,0 |
| aa | 104 | 1,69 | 6,33 | 5,87 | 0,84 | 0,9373 | 0,449 (4,7%) | 0,426 (3,6%) | 103 | 9 | 0,0 | 0,0 |
| jpeg85 | 104 | 1,91 | 7,33 | 6,78 | 0,93 | 0,9304 | 0,729 (5,4%) | 1,097 (33,2%) | 493 | 52 | 0,0 | 0,0 |
| jpeg50 | 104 | 2,27 | 8,89 | 7,82 | 1,19 | 0,9257 | 1,013 (6,9%) | 1,694 (49,2%) | 901 | 99 | 0,0 | 0,0 |

Per dimensione:

| | Casi | ΔE medio | ΔE p95 | ΔE bordi | ΔE piatte | SSIM | Contorni persi, px (oltre 1 px) | Contorni spuri, px (oltre 1 px) | Nodi | Tracciati | Fessure px² | Trasparenza px² |
| --- | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: |
| 48 px | 104 | 3,23 | 13,84 | 6,61 | 1,24 | 0,8409 | 0,586 (10,1%) | 0,875 (23,7%) | 103 | 12 | 0,0 | 0,0 |
| 128 px | 104 | 1,84 | 7,26 | 6,53 | 0,88 | 0,9351 | 0,502 (4,7%) | 0,910 (22,0%) | 265 | 28 | 0,0 | 0,0 |
| 256 px | 104 | 1,24 | 4,31 | 6,20 | 0,74 | 0,9687 | 0,668 (3,9%) | 0,888 (21,6%) | 451 | 48 | 0,0 | 0,0 |
| 512 px | 104 | 0,96 | 3,03 | 6,30 | 0,71 | 0,9829 | 0,903 (4,1%) | 0,909 (21,9%) | 771 | 81 | 0,0 | 0,0 |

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
| scritte | 32 | 4,15 | 17,80 | 8,49 | 1,46 | 0,8399 | 0,709 (16,1%) | 0,709 (17,0%) | 1821 | 194 | 0,0 | 0,0 |
| sfumature | 32 | 3,85 | 16,50 | 7,89 | 3,39 | 0,9146 | 0,318 (1,7%) | 1,706 (38,9%) | 309 | 31 | 0,0 | 0,0 |
| trasparenza | 32 | 2,62 | 10,79 | 7,72 | 1,73 | 0,9206 | 0,511 (5,0%) | 0,931 (26,1%) | 305 | 28 | 0,0 | 0,0 |
| tratti | 32 | 2,10 | 8,11 | 8,04 | 0,67 | 0,8566 | 0,853 (14,3%) | 0,609 (12,5%) | 327 | 32 | 0,0 | 0,0 |

Casi peggiori per ΔE medio:

| | Casi | ΔE medio | ΔE p95 | ΔE bordi | ΔE piatte | SSIM | Contorni persi, px (oltre 1 px) | Contorni spuri, px (oltre 1 px) | Nodi | Tracciati | Fessure px² | Trasparenza px² |
| --- | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: |
| titoli@48-netto | 1 | 11,11 | 38,92 | 13,04 | 6,57 | 0,0923 | 4,346 (93,0%) | 0,238 (0,0%) | 13 | 3 | 0,0 | 0,0 |
| etichetta@48-netto | 1 | 9,34 | 38,36 | 11,52 | 4,16 | 0,4401 | 2,486 (64,1%) | 0,190 (0,0%) | 39 | 7 | 0,0 | 0,0 |
| etichetta@48-jpeg50 | 1 | 9,14 | 33,70 | 10,21 | 6,59 | 0,7883 | 0,545 (16,5%) | 1,053 (36,8%) | 404 | 50 | 0,0 | 0,0 |
| bersaglio@48-jpeg50 | 1 | 8,73 | 30,09 | 11,24 | 2,72 | 0,7983 | 0,386 (4,5%) | 1,025 (37,1%) | 392 | 43 | 0,0 | 0,0 |
| vetri@48-aa | 1 | 8,26 | 27,74 | 14,88 | 3,71 | 0,6097 | 0,443 (2,1%) | 0,482 (4,1%) | 52 | 7 | – | – |

### vtracer-cutout

Per variante di ingresso:

| | Casi | ΔE medio | ΔE p95 | ΔE bordi | ΔE piatte | SSIM | Contorni persi, px (oltre 1 px) | Contorni spuri, px (oltre 1 px) | Nodi | Tracciati | Fessure px² | Trasparenza px² |
| --- | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: |
| netto | 104 | 1,29 | 5,51 | 4,16 | 0,61 | 0,9343 | 0,357 (3,8%) | 0,257 (1,3%) | 330 | 8 | 0,0 | 136,5 |
| aa | 104 | 1,55 | 5,82 | 4,66 | 0,84 | 0,9408 | 0,302 (2,3%) | 0,279 (1,4%) | 340 | 9 | 0,0 | 139,4 |
| jpeg85 | 104 | 1,78 | 6,80 | 5,43 | 0,98 | 0,9313 | 0,609 (3,0%) | 0,952 (32,3%) | 736 | 49 | 0,0 | 227,8 |
| jpeg50 | 104 | 2,24 | 8,83 | 6,89 | 1,30 | 0,9080 | 0,922 (5,1%) | 1,565 (48,2%) | 1182 | 94 | 0,0 | 315,2 |

Per dimensione:

| | Casi | ΔE medio | ΔE p95 | ΔE bordi | ΔE piatte | SSIM | Contorni persi, px (oltre 1 px) | Contorni spuri, px (oltre 1 px) | Nodi | Tracciati | Fessure px² | Trasparenza px² |
| --- | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: |
| 48 px | 104 | 3,06 | 12,82 | 6,02 | 1,31 | 0,8257 | 0,521 (7,7%) | 0,802 (22,3%) | 126 | 11 | 0,0 | 35,1 |
| 128 px | 104 | 1,71 | 6,92 | 5,39 | 0,92 | 0,9339 | 0,387 (2,7%) | 0,778 (20,6%) | 370 | 26 | 0,0 | 111,4 |
| 256 px | 104 | 1,16 | 4,23 | 4,94 | 0,77 | 0,9700 | 0,540 (2,1%) | 0,741 (20,5%) | 723 | 45 | 0,0 | 225,8 |
| 512 px | 104 | 0,92 | 2,99 | 4,79 | 0,74 | 0,9847 | 0,743 (1,7%) | 0,734 (19,9%) | 1369 | 77 | 0,0 | 451,9 |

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
| scritte | 32 | 4,21 | 18,09 | 8,32 | 1,56 | 0,8220 | 0,677 (14,3%) | 0,653 (15,8%) | 2392 | 181 | 0,0 | 548,7 |
| sfumature | 32 | 3,92 | 17,07 | 7,23 | 3,49 | 0,8977 | 0,234 (0,0%) | 1,660 (40,7%) | 452 | 30 | 0,0 | 147,6 |
| trasparenza | 32 | 2,46 | 10,00 | 6,50 | 1,74 | 0,9065 | 0,417 (1,5%) | 0,787 (22,6%) | 437 | 27 | 0,0 | 147,4 |
| tratti | 32 | 1,85 | 7,29 | 6,20 | 0,69 | 0,8711 | 0,733 (12,6%) | 0,460 (10,7%) | 630 | 31 | 0,0 | 232,9 |

Casi peggiori per ΔE medio:

| | Casi | ΔE medio | ΔE p95 | ΔE bordi | ΔE piatte | SSIM | Contorni persi, px (oltre 1 px) | Contorni spuri, px (oltre 1 px) | Nodi | Tracciati | Fessure px² | Trasparenza px² |
| --- | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: |
| titoli@48-netto | 1 | 10,95 | 37,96 | 12,83 | 6,57 | 0,0926 | 4,341 (92,2%) | 0,299 (0,0%) | 34 | 3 | 0,0 | 7,5 |
| etichetta@48-jpeg50 | 1 | 9,62 | 33,70 | 10,83 | 6,74 | 0,7249 | 0,533 (14,8%) | 0,926 (34,0%) | 426 | 46 | 0,0 | 64,6 |
| etichetta@48-netto | 1 | 9,24 | 38,23 | 11,38 | 4,16 | 0,4289 | 2,488 (61,2%) | 0,180 (0,0%) | 96 | 7 | 0,0 | 17,7 |
| etichetta@48-jpeg85 | 1 | 7,84 | 24,32 | 9,04 | 4,99 | 0,7392 | 0,546 (16,2%) | 0,651 (22,3%) | 322 | 32 | 1,0 | 56,3 |
| bersaglio@48-jpeg50 | 1 | 7,67 | 20,21 | 9,56 | 3,13 | 0,8891 | 0,228 (0,0%) | 0,902 (35,8%) | 386 | 45 | 0,0 | 98,6 |

## Immagini reali

Manca un SVG originale: niente distanza dei contorni. ΔE e SSIM si riferiscono all'immagine di ingresso, artefatti JPEG compresi.

| | Casi | ΔE medio | ΔE p95 | ΔE bordi | ΔE piatte | SSIM | Contorni persi, px (oltre 1 px) | Contorni spuri, px (oltre 1 px) | Nodi | Tracciati | Fessure px² | Trasparenza px² |
| --- | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: |
| re-bastoni · svi | 1 | 1,18 | 6,22 | 4,51 | 0,20 | 0,9807 | – | – | 11745 | 880 | 0,0 | 0,0 |
| re-denari · svi | 1 | 1,35 | 6,32 | 4,16 | 0,31 | 0,9829 | – | – | 9983 | 807 | 0,0 | 0,0 |
| san-gennaro-gravel · svi | 1 | 0,93 | 5,07 | 4,36 | 0,11 | 0,9819 | – | – | 13051 | 1371 | 0,0 | 0,0 |
| re-bastoni · vector-magic | 1 | 1,32 | 7,66 | 5,29 | 0,15 | 0,9623 | – | – | 10289 | 824 | 0,0 | 9147,1 |
| re-denari · vector-magic | 1 | 1,55 | 8,33 | 5,06 | 0,25 | 0,9610 | – | – | 8172 | 698 | 0,0 | 11043,3 |
| re-bastoni · vtracer | 1 | 1,74 | 7,61 | 6,52 | 0,33 | 0,9397 | – | – | 34191 | 2952 | 0,0 | 0,0 |
| re-denari · vtracer | 1 | 1,97 | 8,92 | 6,09 | 0,44 | 0,9405 | – | – | 29345 | 2409 | 0,0 | 0,0 |
| san-gennaro-gravel · vtracer | 1 | 2,25 | 8,84 | 8,88 | 0,66 | 0,9338 | – | – | 28898 | 2718 | 0,0 | 0,0 |
| re-bastoni · vtracer-cutout | 1 | 1,52 | 7,86 | 5,56 | 0,33 | 0,9468 | – | – | 32293 | 2804 | 0,0 | 10307,2 |
| re-denari · vtracer-cutout | 1 | 1,72 | 8,26 | 5,16 | 0,45 | 0,9506 | – | – | 29286 | 2300 | 0,0 | 8900,9 |
| san-gennaro-gravel · vtracer-cutout | 1 | 1,76 | 7,53 | 6,36 | 0,66 | 0,9594 | – | – | 28166 | 2671 | 0,0 | 8210,4 |

## Tempo e memoria

Dipendono dalla macchina: confrontare solo valori della stessa esecuzione.

| Motore | Ingresso | Tempo mediano, ms | Tempo massimo, ms | Picco di memoria massimo, MiB |
| --- | --- | --: | --: | --: |
| svi | 48 px | 1,8 | 10,4 | 0,3 |
| svi | 128 px | 8,2 | 47,5 | 0,8 |
| svi | 256 px | 29,7 | 116,0 | 3,0 |
| svi | 512 px | 119,7 | 268,3 | 12,0 |
| svi | reali | 777,6 | 793,1 | 47,6 |
| vtracer | 48 px | 0,5 | 2,6 | 0,8 |
| vtracer | 128 px | 2,0 | 16,5 | 3,2 |
| vtracer | 256 px | 6,1 | 49,1 | 6,9 |
| vtracer | 512 px | 19,4 | 149,0 | 27,3 |
| vtracer | reali | 620,0 | 742,4 | 61,4 |
| vtracer-cutout | 48 px | 0,6 | 2,3 | 0,8 |
| vtracer-cutout | 128 px | 2,1 | 13,5 | 3,2 |
| vtracer-cutout | 256 px | 6,1 | 44,1 | 6,9 |
| vtracer-cutout | 512 px | 20,0 | 144,4 | 27,3 |
| vtracer-cutout | reali | 532,4 | 655,1 | 61,4 |

## Confronto con vector-magic

Solo i casi disponibili per vector-magic.

| | Casi | ΔE medio | ΔE p95 | ΔE bordi | ΔE piatte | SSIM | Contorni persi, px (oltre 1 px) | Contorni spuri, px (oltre 1 px) | Nodi | Tracciati | Fessure px² | Trasparenza px² |
| --- | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: |
| svi | 2 | 1,26 | 6,27 | 4,34 | 0,25 | 0,9818 | – | – | 10864 | 844 | 0,0 | 0,0 |
| vector-magic | 2 | 1,44 | 8,00 | 5,17 | 0,20 | 0,9616 | – | – | 9230 | 761 | 0,0 | 10095,2 |
| vtracer | 2 | 1,85 | 8,27 | 6,31 | 0,39 | 0,9401 | – | – | 31768 | 2680 | 0,0 | 0,0 |
| vtracer-cutout | 2 | 1,62 | 8,06 | 5,36 | 0,39 | 0,9487 | – | – | 30790 | 2552 | 0,0 | 9604,1 |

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
