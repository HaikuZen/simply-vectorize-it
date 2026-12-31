# Corpus reale

Immagini di cui si possiedono i diritti, descritte in `manifest.json`.

- I file restano identici all'originale: non ricomprimerli e non rimuoverne i metadati. `sha256` ne verifica l'integrità.
- Non esiste un SVG di riferimento, quindi la distanza dei contorni non è calcolabile. ΔE e SSIM si misurano rispetto al JPEG, artefatti compresi.
- Prima di aggiungere un'immagine, indicarne origine e licenza nel manifest.
