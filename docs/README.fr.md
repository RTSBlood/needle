[English](../README.md) · **Français** · [Español](README.es.md) · [Português](README.pt.md) · [Deutsch](README.de.md) · [Italiano](README.it.md) · [العربية](README.ar.md) · [简体中文](README.zh-Hans.md) · [हिन्दी](README.hi.md) · [Русский](README.ru.md) · [Türkçe](README.tr.md) · [Nederlands](README.nl.md) · [日本語](README.ja.md)

# Needle

**Un compteur de vitesse GPS pour Android qui garde tout pour lui : sans publicité, sans traqueur, sans télémétrie, sans compte. Tout se passe sur votre téléphone.**

Needle est écrit en Rust avec [Slint](https://slint.dev) et publié sous licence MIT.

<p align="center">
  <img src="../app/android/app/src/main/fastlane/metadata/android/en-US/images/phoneScreenshots/1.png" width="240" alt="Écran principal">
  <img src="../app/android/app/src/main/fastlane/metadata/android/en-US/images/phoneScreenshots/2.png" width="240" alt="Paramètres">
  <img src="../app/android/app/src/main/fastlane/metadata/android/en-US/images/phoneScreenshots/3.png" width="240" alt="Données hors ligne">
</p>

## Ce qu'il fait

- Affiche votre vitesse sur un cadran et en chiffres, en km/h, mph, m/s ou nœuds, avec une seconde vitesse dans une autre unité.
- Garde sous les yeux la vitesse maximale, la distance parcourue (si vous activez le compteur) et la précision du GPS.
- Nomme la rue où vous êtes, à partir de données stockées sur le téléphone. Aucune carte n'est jamais dessinée.
- Vous avertit au-dessus d'une limite de vitesse, saisie à la main ou propre à la rue, par la couleur, le son et la vibration, au choix.
- Mode HUD : la vitesse seule, en miroir, à lire dans son reflet sur le pare-brise.
- Thèmes clair et sombre, fond noir pur pour les écrans OLED, six couleurs d'accent, portrait et paysage.
- Parle 13 langues et suit la langue et la taille de texte du téléphone.

## Vie privée

- Votre position est lue sur le GPS du téléphone, sert à calculer ce qui est affiché, puis est oubliée. Elle n'est jamais enregistrée ni envoyée où que ce soit.
- La seule chose que l'application peut garder de vos trajets est le compteur de distance, et seulement si vous l'activez.
- Rien n'est journalisé, rien ne tourne en arrière-plan, et la sauvegarde dans le cloud d'Android est désactivée pour l'application.
- Autorisations : la position, et l'accès à Internet pour un seul usage : télécharger les données de rues hors ligne que vous demandez, depuis les publications de ce projet sur GitHub. Comme tout site web, GitHub voit alors votre adresse IP ; rien sur vous ni sur votre position n'est envoyé.
- Une seconde variante de l'application, `offline`, n'a ni l'autorisation Internet ni le moindre code réseau.

## Noms de rues hors ligne

Les noms de rues et les limites de vitesse viennent d'[OpenStreetMap](https://www.openstreetmap.org/copyright). Dans l'application, vous choisissez les zones voulues (un continent, un pays, une région ou un département) et elle les télécharge une seule fois ; les zones qui se recouvrent partagent leurs fichiers. Les données sont © les contributeurs d'OpenStreetMap, sous licence Open Database License. [tools/README.md](../tools/README.md) décrit comment elles sont produites et publiées.

## L'obtenir

Téléchargez l'APK de la dernière publication de ce dépôt, ou compilez-le vous-même. Cette commande lance l'application sur un ordinateur, avec un trajet simulé à la place du GPS :

```sh
cargo run -p needle-app
```

Pour compiler les APK Android, une fois installés le SDK Android, le NDK, le JDK 21, Gradle et `cargo-ndk` :

```sh
gradle -p app/android :app:assembleFullRelease :app:assembleOfflineRelease
```

[CONTRIBUTING.md](../CONTRIBUTING.md) donne les versions exactes, explique la signature et indique comment ajouter une langue.

## Comment il est construit

- `core/` : la logique, indépendante d'Android et testée sur n'importe quel ordinateur (unités, filtrage, distance, recherche de rue, données hors ligne).
- `app/` : l'interface Slint, ses traductions, le petit pont vers Android et le simulateur de bureau.
- `tools/` : le générateur des données hors ligne.

Chaque dépendance a une raison d'être là :

| Crate | Pourquoi |
|---|---|
| `slint`, `slint-build` | L'interface utilisateur et son compilateur. |
| `jni` | Appelle les services Android que Slint ne couvre pas : position, autorisation, son, vibration, langue. |
| `serde`, `serde_json` | Les réglages et la liste des zones téléchargeables sont en JSON. |
| `memmap2` | Lit les données de rues sur le disque sans charger des fichiers entiers. |
| `ruzstd` | Décompresse les données de rues, en Rust pur. |
| `sha2` | Vérifie qu'un fichier téléchargé est bien celui qui a été publié. |
| `ureq`, `rustls` | Téléchargements HTTPS depuis GitHub ; absents de la variante `offline`. |
| `i-slint-backend-testing`, `png` | Rendent des écrans en images, pour le simulateur et les tests ; jamais dans l'application. |
| `osmpbf`, `rayon`, `zstd` | Lisent les extraits OpenStreetMap et compressent les données, dans le générateur uniquement. |

## Licence

Le code est sous [licence MIT](../LICENSE). Les composants avec lesquels l'application est construite, Slint en tête, sont listés dans [THIRD_PARTY_LICENSES.md](../THIRD_PARTY_LICENSES.md). Les données de rues sont sous licence Open Database License.

---

Développée avec le modèle Claude Fable 5.2 (effort max, ultracode).
