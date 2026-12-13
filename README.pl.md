# Rustamp

[English](README.md) · **Polski**

![Rustamp](docs/screenshot.png)

Odtwarzacz muzyki i wideo dla Linuksa w klasycznym układzie znanym z Winampa 2.x: okno główne,
korektor i playlista.

## Instalacja (Omarchy i Ubuntu)

```sh
./install.sh            # dla bieżącego użytkownika
./install.sh --system   # dla wszystkich (/usr/local)
./install.sh --uninstall
```

W paczce z [Releases](https://github.com/seekator/rustamp/releases) (gdy wydanie zostanie
opublikowane) jest gotowy program; z katalogu
źródeł instalator sam go zbuduje (doinstaluje pakiety i w razie potrzeby Rust przez rustup, po zapytaniu).

Opcje: `--tiled` (Hyprland: nie wymuszaj pływającego okna), `--no-hypr`, `--no-deps`,
`--build`, `-y`.

## Okno

- Trzy panele 275 px szerokości, domyślnie w oryginalnym rozmiarze (1:1). Większy kafelek
  wydłuża tylko playlistę, mniejszy pomniejsza całość; proporcje zostają, a niezajęte miejsce
  jest przezroczyste.
- Korektor i playlistę chowasz przyciskami **EQ** / **PL** (Alt+G / Alt+E) albo ✖ na ich belce.
  Okno pływające od razu się kurczy.
- Na Omarchy okno domyślnie pływa; **Super+T** przełącza je na kafelek i z powrotem. Do pływania
  przywraca je też opcja **Pływające okno** w menu (lewy górny róg lub prawy przycisk myszy).
- **AUTO** w korektorze wczytuje ustawienie zapisane dla utworu (PRESETS → „Zapisz dla tego
  utworu”). Pozostałe utwory grają z Twoim zwykłym ustawieniem. Zmiany suwaków przy wczytanym
  ustawieniu utworu są chwilowe, dopóki nie zapiszesz ich ponownie.
- Przesuwanie: za belkę lub tło (albo Super + lewy przycisk). Rozmiar: róg playlisty,
  Ctrl + / Ctrl − (co pół rozmiaru), Ctrl+D (podwójny).

## Skórki

Domyślna grafika jest własna. Klasyczne skórki `.wsz` (Winamp 2.x) wczytasz z menu
(przycisk w lewym górnym rogu lub prawy klik) → *Wczytaj skórkę*, Alt+S albo
`rustamp --skin plik.wsz`. `rustamp --export-skin moja.wsz` zapisuje domyślną jako szablon.
Tryb zwinięty (windowshade) i skórki „modern” `.wal` nie są obsługiwane.

## Formaty

- **Dźwięk wbudowany:** MP3, MP2, FLAC, Ogg Vorbis, Opus, WAV, AIFF, M4A (AAC, ALAC), AAC, MKA, CAF.
- **Dźwięk przez FFmpeg:** WMA, APE, WavPack, Musepack, AC3, DTS, AMR, TTA, DSD i inne.
- **Wideo:** MP4, MKV, WebM, AVI, MOV, WMV, FLV, MPEG, TS, 3GP, OGV. Otwiera się w osobnym oknie:
  `F` lub podwójny klik to pełny ekran, `W` chowa i pokazuje. Dźwięk z filmu idzie przez korektor.
- **Playlisty:** M3U, M3U8, PLS, XSPF.

Wideo i rzadsze formaty wymagają **FFmpeg** (instalator go doda). Obraz jest dekodowany
programowo; nie ma napisów ani wyboru ścieżki dźwiękowej.

## Skróty

| Klawisz | Akcja | Klawisz | Akcja |
|---|---|---|---|
| Z / X / C / V / B | poprzedni / play / pauza / stop / następny | ← → ↑ ↓ | przewijanie, głośność |
| S / R | losowo / powtarzanie | J | skocz do utworu |
| L / Shift+L | pliki / folder | Ctrl+L / Ctrl+S | wczytaj / zapisz playlistę |
| Del, Ctrl+↑↓ | usuń, przesuń | W / F | okno wideo / pełny ekran |

Ustawienia i playlista: `~/.config/rustamp/config.json`.

## Paczka przenośna

`packaging/build-portable.sh` (cargo-zigbuild + zig) tworzy `dist/*.tar.gz`, glibc ≥ 2.31.

## Licencja

MIT, zobacz [LICENSE](LICENSE). Rustamp nie jest związany z właścicielami marek Winamp
i nie zawiera ich grafik.
