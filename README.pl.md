<p align="center">
  <a href="https://github.com/external-user-84/FotoMarker/releases">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset=".github/img/banner-pl-dark.webp">
      <img src=".github/img/banner-pl-light.webp" alt="FotoMarker - tysiące zdjęć z wydarzenia, zostaw te najlepsze" width="100%">
    </picture>
  </a>
</p>

<p align="center">
  <a href="https://github.com/external-user-84/FotoMarker/actions/workflows/ci.yml"><img src="https://github.com/external-user-84/FotoMarker/actions/workflows/ci.yml/badge.svg" alt="Sprawdzanie kodu"></a>
  <a href="CHANGELOG.md"><img src="https://img.shields.io/github/v/tag/external-user-84/FotoMarker?label=wersja&color=2ea556" alt="Najnowsza wersja"></a>
  <img src="https://img.shields.io/badge/Windows-10_%7C_11-0078d4" alt="Windows 10, 11">
  <img src="https://img.shields.io/badge/Rust-2024-b7410e?logo=rust&logoColor=white" alt="Rust">
  <a href="LICENSE"><img src="https://img.shields.io/badge/licencja-GPL--3.0--or--later-5f5356" alt="Licencja GPL-3.0 lub nowsza"></a>
</p>

<p align="center">
  <a href="https://github.com/external-user-84/FotoMarker/releases/download/v0.2.1/FotoMarker.exe"><b>Pobierz program</b></a> &nbsp;|&nbsp;
  <a href="#jak-to-działa"><b>Jak to działa</b></a> &nbsp;|&nbsp;
  <a href="#formaty"><b>Formaty</b></a> &nbsp;|&nbsp;
  <a href="CHANGELOG.md"><b>Co nowego</b></a> &nbsp;|&nbsp;
  <a href="README.md"><b>In English</b></a>
</p>

# FotoMarker

**FotoMarker** to mała przeglądarka zdjęć dla Windows z jednym zadaniem: przejrzeć tysiące zdjęć z wydarzenia, oznaczyć te dobre i skopiować je do dalszej obróbki. To jeden plik `.exe`, bez instalacji.

Program powstał z powodu jednego folderu, w którym było ponad 3500 zdjęć. Inne przeglądarki nie pozwalały mi po drodze oznaczać tych najlepszych.

## Jak to wygląda

![Miniatury zdjęć z folderu, oznaczone mają zieloną ramkę i gwiazdkę](.github/img/window-grid-pl.webp)

| Pełny ekran, zdjęcie oznaczone spacją | Po Esc: tylko oznaczone zdjęcia |
|:---:|:---:|
| ![Zdjęcie na całym ekranie z zieloną ramką i gwiazdką](.github/img/full-screen-pl.webp) | ![Okno z siedmioma oznaczonymi zdjęciami](.github/img/window-marked-pl.webp) |

<p align="center"><sub>Krajobrazy na zrzutach to wygenerowane obrazki przykładowe.</sub></p>

## Jak to działa

1. **Otwórz folder** pokazuje miniatury zdjęć z wybranego folderu.
2. **Dwuklik** otwiera zdjęcie na pełnym ekranie.
3. Dalej wystarczy klawiatura:

   | Klawisz | Co robi |
   |:---:|---|
   | <kbd>←</kbd> <kbd>→</kbd> | poprzednie, następne zdjęcie |
   | <kbd>Spacja</kbd> | oznacza zdjęcie albo cofa oznaczenie |
   | <kbd>Esc</kbd> | zamyka pełny ekran i pokazuje tylko oznaczone zdjęcia |

4. **Kopiuj oznaczone** albo **Przenieś oznaczone** umieszcza zdjęcia w wybranym folderze.

**Wszystkie** przywraca wszystkie zdjęcia, w miejscu ostatnio oglądanego.

## Warto wiedzieć

- **Możesz przerwać w dowolnej chwili.** Oznaczenia zapisują się po każdym naciśnięciu spacji, w małym pliku `fotomarker.txt` w folderze ze zdjęciami. Wystarczy otworzyć ten folder ponownie. Plik znika, gdy nic nie jest oznaczone.
- **Nic nie zostanie nadpisane.** Jeśli w folderze docelowym jest już inne `IMG_1.jpg`, nowe dostanie nazwę `IMG_1 (2).jpg`. Ponowne kopiowanie pomija zdjęcia, które już tam są.
- **Duże foldery to nie problem.** Najpierw powstają miniatury widoczne na ekranie, reszta w tle, więc można zacząć od razu. Sąsiednie zdjęcia wczytują się z wyprzedzeniem. Przy 3600 zdjęciach po 24 megapiksele program zajmował około 160 MB pamięci.
- **Po polsku i po angielsku.** Na polskim Windows program uruchamia się po polsku, na każdym innym po angielsku. Język można zmienić na liście u dołu okna, a program zapamięta wybór.
- **Prywatność.** Bez konta i statystyk, a zdjęcia zostają na Twoim komputerze.

## Formaty

JPG, PNG, WebP, GIF (pierwsza klatka), BMP i TIFF. HEIC i AVIF otwierają się, gdy Windows ma odpowiednie rozszerzenia ze sklepu Microsoft Store. Zdjęcia są obracane tak, jak zapisał to aparat.

**Czego jeszcze nie ma:** plików RAW, podfolderów i profili kolorów (zdjęcia w Adobe RGB lub Display P3 mogą wyglądać trochę blado).

## Instalacja

Pobierz **[FotoMarker.exe](https://github.com/external-user-84/FotoMarker/releases/download/v0.2.1/FotoMarker.exe)** i uruchom z dowolnego folderu. Możesz też upuścić folder ze zdjęciami na ten plik. Wszystkie wersje są w [Releases](https://github.com/external-user-84/FotoMarker/releases), pod rozwijaną listą **Assets**.

Potrzebny jest 64-bitowy Windows 10 lub 11.

> [!IMPORTANT]
> Program nie jest podpisany cyfrowo, więc przy pierwszym uruchomieniu Windows może pokazać ostrzeżenie „System Windows ochronił ten komputer” („Więcej informacji” → „Uruchom mimo to”). Suma SHA-256 jest przy każdym wydaniu.

## Budowanie ze źródeł

Potrzebne: [Rust](https://rustup.rs/) i narzędzia kompilacji C++ z Visual Studio.

```powershell
git clone https://github.com/external-user-84/FotoMarker.git
cd FotoMarker
cargo build --release
```

Program pojawi się w `target/release/FotoMarker.exe`. Testy uruchamia `cargo test`.

## Pomoc i współpraca

Coś nie działa albo czegoś brakuje? [Załóż zgłoszenie](https://github.com/external-user-84/FotoMarker/issues/new/choose). Nie trzeba być programistą: dobry opis tego, co poszło nie tak, jest równie cenny.

## Licencja

[GPL-3.0-or-later](LICENSE), © 2026 Jakub Górny. Program działa bez gwarancji.
