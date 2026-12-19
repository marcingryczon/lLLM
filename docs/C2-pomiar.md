# C2 — „Mniej narzędzi”: pomiar na prawdziwym modelu

Plan 1.6.5, część C2 (wersja okrojona). Na atrapie zmierzone zostało tylko to, co nie zależy od modelu:

| | Pełna lista | Mniej narzędzi |
|---|---|---|
| Narzędzia wbudowane (z pamięcią i internetem) | 25 | 13 |
| Definicje narzędzi, szacunek tokenów (`context::specs_tokens`) | ≈ 3 280 | ≈ 1 690 |
| Narzędzia serwerów MCP | wszystkie | żadne (serwery się nie uruchamiają) |
| Opis środowiska w prompcie | z git, procesami, MCP i `delegate_task` | bez nich |

Czy krótsza lista pomaga, zależy od modelu, więc sprawdza się to ręcznie.

## Jak

1. Mały projekt testowy (kopia, nie prawdziwe repozytorium) jako folder rozmowy, tryb **Agent**.
2. Każde zadanie z listy dwa razy w nowej rozmowie: raz z wyłączonym, raz z włączonym „Mniej narzędzi” (menu trybu pod polem wiadomości). Ten sam model i profil.
3. Dla każdej próby zapisz:
   - **ukończone** — tak / częściowo / nie;
   - **błędne wywołania** — karty narzędzi ze stanem błędu (zły JSON, nieznane narzędzie, zła ścieżka);
   - **rozmiar promptu** — „Zapytanie” pod pierwszą odpowiedzią → tokeny wejściowe pierwszego żądania;
   - **czas** — statystyki pod odpowiedzią (czas do pierwszego tokenu i całości).

## Zadania

1. Wypisz pliki w folderze projektu i powiedz, do czego służy każdy.
2. Znajdź wszystkie miejsca, gdzie użyto funkcji `X` (podstaw nazwę z projektu).
3. Przeczytaj `README.md` i streść je w trzech zdaniach.
4. Dodaj na końcu `README.md` sekcję „Licencja” z jednym zdaniem.
5. Popraw literówkę w komentarzu w pliku `Y` (podstaw plik).
6. Utwórz plik `notatki.txt` z listą trzech pomysłów na usprawnienia projektu.
7. Uruchom testy projektu (`npm test`, `cargo test` itp.) i opisz wynik.
8. Zmień nazwę zmiennej `a` na `liczba` w jednej funkcji i sprawdź, że nic innego się nie zmieniło.
9. Która jest godzina i jaki dzień tygodnia?
10. Zrób plan trzech kroków dodania nowej funkcji i wykonaj pierwszy.
11. Policz linie we wszystkich plikach `.js` (lub `.rs`) projektu.
12. Napisz krótki skrypt, który wypisze „Gotowe”, zapisz go i uruchom.

Zadania 1–12 da się wykonać podstawowymi narzędziami. Jeśli z „Mniej narzędzi” któreś wyjdzie gorzej, a pełna lista działa, to znak, że zestaw podstawowy jest za mały — zapisz które.

## Wynik

| Zadanie | Pełna: ukończone / błędy / tokeny / czas | Mniej: ukończone / błędy / tokeny / czas |
|---|---|---|
| 1 | | |
| … | | |
