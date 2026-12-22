# PRD: lLLM

Dokument wymagań produktu. Stan na 2026-12-22, wersja w repozytorium 1.9.0 (jeszcze niewydana).
Oznaczenia: **Działa** = jest w kodzie; **Plan** = do zrobienia; P0/P1/P2 = priorytet.

## 1. Cel i problem

lLLM to lekki desktopowy klient czatu i agenta dla modeli lokalnych (i każdego serwera z API zgodnym z OpenAI): rozmowy, praca na plikach i poleceniach, serwery MCP, zawsze ze zgodą użytkownika na ryzykowne działania. Problem: narzędzia agentowe zwykle zakładają model w chmurze i gorzej radzą sobie z mniejszymi modelami na własnym sprzęcie.

## 2. Użytkownicy i sposoby użycia

| Scenariusz | Przebieg |
| --- | --- |
| Czat | Profil połączenia, rozmowa z załącznikami, porównanie modeli, eksport. |
| Agent w projekcie | Folder lub worktree, tryb i uprawnienia, narzędzia i MCP, diff i cofanie zmian. |
| Z innymi programami | Klient dowolnych serwerów MCP, w tym lMock i lTask. |
| We flocie (plan) | Przyjmuje delegowane zlecenie od lOrchestra i zwraca pytania oraz wynik. |

## 3. Ustalenia wspólne dla zestawu

Ten rozdział i rozdział 4 są takie same w PRD wszystkich programów (lLLM, lMock, lTask, lOrchestra, lStudio). Zmiana w jednym wymaga zmiany we wszystkich.

| ID | Ustalenie |
| --- | --- |
| U1 | Użytkownik wybiera: cztery programy (lLLM, lMock, lTask, lOrchestra) osobno, razem albo w dowolnej konfiguracji z innymi narzędziami, **albo** lStudio, czyli cały ekosystem w jednym programie, z tych samych modułów. |
| U2 | lStudio powstaje na końcu, gdy cztery programy są stabilne osobno. Funkcja dostępna w programie samodzielnym nie może zniknąć w lStudio. |
| U3 | Kolejność prac: 1) wspólne zasady wymiany danych i stylu, 2) mała użyteczna wersja lTask z lLLM, 3) cienka próba lOrchestra na jednym zadaniu, 4) stabilny lTask, 5) pełna lOrchestra, 6) lStudio. |
| U4 | Modele lokalne domyślnie. Chmura tylko jako jawnie skonfigurowany profil. Programy muszą działać także z małymi modelami (np. `qwen3.5:9b`). |
| U5 | Człowiek zatwierdza plan i odbiór. Po zatwierdzeniu planu zadania startują same, bez klikania „Uruchom” przy każdym. Dodatkowe punkty akceptacji można włączyć w przepływie projektu. Publikacja wydania to osobna decyzja człowieka. |
| U6 | Windows i macOS z jednego kodu. Rust, Tauri 2, Angular, SQLite. Wspólny styl i ikony (wzorcem jest lLLM). |
| U7 | Licencja MIT, wydania przez GitHub Releases, budowane lokalnie. Bez GitHub Actions i funkcji płatnych. Osobny klucz podpisu aktualizacji na program, poza repozytorium. |
| U8 | Local-first: bez konta i bez wysyłanej telemetrii. Interfejs po polsku i angielsku. |
| U9 | Każdy program działa sam i jest właścicielem swoich danych. Inne programy korzystają z publicznego kontraktu (MCP, pliki wymiany), nigdy z cudzej bazy. |

**lTest** to krok sprawdzający w lOrchestra, a nie osobny program.

## 4. Jak programy współpracują

| Klient → serwer | Do czego | Stan |
| --- | --- | --- |
| lOrchestra → lTask (MCP stdio, `--mcp --profile <nazwa>`) | Główne zadania, wyniki prób, prośba o odbiór. | Serwer lTask działa. Klient w lOrchestra: zaplanowany. |
| lOrchestra → lMock (MCP stdio, `--mcp-project`) | Wstępne i szczegółowe makiety, rewizje, specyfikacja. | Serwer lMock działa. Klient w lOrchestra: zaplanowany. |
| lOrchestra → lLLM (`--execute`, docelowo MCP `--mcp-executor`) | Delegowanie próby: start, stan, zdarzenia, anulowanie, wynik. | Działa jedno zlecenie przez `--execute`; MCP zaplanowany. |
| lLLM → lMock (MCP stdio) | Odczyt i edycja makiet. We flocie odczyt przypiętej rewizji, a zmiana tylko za zgodą. | Działa (ogólny klient MCP lLLM i serwer lMock). |
| lLLM → lOrchestra (MCP) | Odczyt briefu, pytania, zgłoszenie wyniku. | Zaplanowane. |
| lLLM → lTask (MCP, osobny profil `planning`) | Tylko ręczna praca użytkownika poza automatycznym przepływem. | Działa w lTask; próby z lLLM były częściowe. |
| Inny klient MCP → lTask lub lMock | Claude, Codex i inne narzędzia. | Działa. |

Zasady współpracy:

- W automatycznym przepływie floty zapisy w lTask wykonuje tylko lOrchestra. Profil lLLM w tym przepływie nie ma połączenia, tokena ani narzędzi lTask.
- Status „Gotowe” w lTask nadaje wyłącznie człowiek w oknie lTask.
- lOrchestra sama zbiera dowody (diff, testy). Deklaracja wykonawcy nie zalicza pracy.
- Przekazania są przypięte do rewizji (`revision`, `briefRevision`, rewizja makiety, commit bazowy). Ponowienie tej samej operacji nie tworzy duplikatu (`requestId`).
- Zmiana wymagań unieważnia tylko wyniki od niej zależne. Stare wyniki zostają w historii.
- Brak jednego programu nie blokuje pozostałych. Każdy da się zastąpić zgodnym narzędziem albo ręcznym krokiem.

Domyślny przepływ: plan i pytania (lOrchestra) → główne zadania (lTask) → wstępne makiety (lMock) → podział na podzadania (lOrchestra) → szczegółowe makiety (lMock) → wykonanie (lLLM lub inny wykonawca) → weryfikacja (lOrchestra) → odbiór przez człowieka (lTask) → wydanie (lOrchestra).

## 5. Stan obecny (działa)

Pełny opis funkcji jest w [README](README.md), historia w [CHANGELOG](CHANGELOG.md). W skrócie:

- Czat ze strumieniowaniem, załącznikami i OCR, wersjami odpowiedzi, wyszukiwaniem, statystykami, profilami połączeń.
- Agent: pliki, polecenia, procesy, git, worktree, plan, podzadania, punkty przywracania, sprawdzanie po zmianach, zadania o stałej porze.
- Klient MCP (stdio i HTTP, OAuth), narzędzia włączane per rozmowa.
- Uprawnienia: pytanie o zgodę, reguły, tryb tylko do odczytu, „Autonomiczny w projekcie” (1.9.0) i pełny dostęp.
- Pomoc dla małych modeli: „mniej narzędzi”, naprawa wywołań pisanych tekstem, liczenie kontekstu według serwera. Opisy narzędzi MCP na żądanie: włączają się same dla modelu lokalnego (serwer na tym komputerze lub w sieci domowej), gdy pełne opisy zajęłyby ponad połowę kontekstu, z wyłącznikiem w Ustawienia → MCP; w pozostałych przypadkach i w profilach chmurowych idą pełne opisy.
- Wykonawca bez okna (`--execute`): brief na wejściu, praca w bieżącym folderze wyłącznie narzędziami plikowymi, kod 0 albo błąd.
- Windows: instalator i aktualizacje z aplikacji. macOS: budowanie ze źródeł; bez sterowania komputerem i aktualizacji z aplikacji.

## 6. Wymagania do zrobienia

### 6.1 Wykonawca dla lOrchestra

| ID | P | Wymaganie | Kryterium przyjęcia |
| --- | --- | --- | --- |
| L1 | P0 | Wydzielić silnik agenta z zależności od okna (sesje, uprawnienia, narzędzia, dziennik, anulowanie, pytania). | Ta sama logika działa w oknie i bez GUI; czat i agent bez regresji. |
| L2 | P0 | Tryb wykonawcy (robocza nazwa `--mcp-executor`): `start_run`, `get_run`, `get_run_events`, `cancel_run`. | Ten sam `runId` po restarcie wskazuje tę samą próbę; ponowiony start jej nie dubluje. |
| L3 | P0 | Zlecenie przypięte: brief, worktree, profil modelu i polityka. Model nie wskazuje dowolnych katalogów ani sekretów. | Zapis poza zakresem odrzucony. |
| L4 | P0 | Pytania i wynik do lOrchestra (`needs_input`, `report_question`, `report_result`). | Odpowiedź trafia do właściwego pytania; wynik nie zalicza sam testów ani odbioru. |
| L5 | P0 | Profil delegowany bez narzędzi i tokena lTask, z jawnymi granicami plików, powłoki, sieci i MCP. | Test: narzędzia lTask nie są widoczne dla modelu. |

Stan: `--execute` spełnia najmniejszą część L1 (ta sama pętla agenta i narzędzia bez okna) i L5 (profil bez lTask, powłoki, sieci i MCP). Pytania, zdarzenia, `runId`, anulowanie i sesje bez okna (reszta L1, L2–L4) są zaplanowane; anulowanie to dziś zakończenie procesu.

Odbiór L1–L5: zlecenie startuje bez klikania w oknie; wykonawca zmienia dwa pliki, zadaje pytanie, reaguje na anulowanie i zwraca wynik pod tym samym `runId`.

### 6.2 Małe modele i wygoda

| ID | P | Wymaganie | Kryterium przyjęcia |
| --- | --- | --- | --- |
| L6 | P0 | Praca z modelem ok. 9B z serwerami MCP: trzy proste prośby do lTask oraz makieta w lMock. | Bez ręcznego poprawiania wywołań; czas i tokeny zmierzone. |
| L7 | P1 | Opisy narzędzi na żądanie tylko wtedy, gdy pełne nie mieszczą się w połowie kontekstu (decyzja właściciela po pomiarze na `qwen3.5:9b`: z oboma serwerami na żądanie 451 s i 4 razy „kontynuuj”, pełne 242 s). | Test progu przechodzi; pomiar na modelu z małym kontekstem. |
| L8 | P1 | Tryb izolowany dla agenta. | Zakres do ustalenia. |
| L9 | P1 | Pakiet kontekstu od lOrchestra, budżety kroków i kontekstu, metadane do benchmarków. | |
| L10 | P1 | Widok czatu i usługi jako moduły do osadzenia w lStudio (przed etapem lStudio). | Program samodzielny bez regresji. |

Pomysły dla różnych modeli lokalnych (druga opinia, role modeli, przekazanie zadania, specjalista od obrazu i inne) opisuje [plan agenta lokalnego](docs/PLAN-OPUS-AGENT-LOKALNY.md); nie mają jeszcze priorytetów w tym PRD.

### 6.3 Wydania

| ID | P | Wymaganie |
| --- | --- | --- |
| L11 | P0 | Wydanie 1.9.0 po decyzji właściciela; numer zostaje 1.9.0 do tego czasu. |
| L12 | P1 | Aktualizacje i instalatory na macOS. |

## 7. Poza zakresem

Zarządzanie zadaniami i odbiór (lTask), edytor makiet (lMock), planowanie, delegowanie i wydawanie projektów (lOrchestra). Chmura jako ustawienie domyślne. Konta użytkowników.

## 8. Wymagania niefunkcjonalne

- Dane, rozmowy i pamięć lokalnie; klucze w magazynie systemowym, poza eksportem i logami.
- Ryzykowne działania za zgodą; reguły „Blokuj” mają pierwszeństwo.
- Treści z internetu, MCP i plików to dane, nie polecenia.
- Odpowiedzi strumieniowane bez twardych limitów czasu; przerwanie w każdej chwili.
- Zmiany z testem, który bez nich nie przechodzi.

## 9. Kryteria odbioru i miary

- `npm run check` przechodzi; zbudowana aplikacja przechodzi testy z atrapą serwera.
- Dla wykonawcy: wynik sprawdzany testami lOrchestra, nie deklaracją modelu; próby restartu, anulowania i zerwanego połączenia.
- Dla małych modeli: liczba ukończeń, błędnych wywołań, interwencji i czas na ustalonym zestawie zadań.

## 10. Etapy

lLLM jest już użyteczny samodzielnie. L6 należy do kroku 2 kolejności; L1–L5 są potrzebne do pełnej lOrchestra (krok 5); L10 przed lStudio (krok 6). Szczegóły integracji: [docs/INTEGRACJA-FLOTY.md](docs/INTEGRACJA-FLOTY.md).

## 11. Otwarte pytania

1. Kiedy wydać 1.9.0?
2. Czy w pierwszej wersji wykonawcy odpowiedź na pytanie może uruchomić nową próbę zamiast wznawiać (propozycja: tak)?
3. Czy wykonawca działa jako osobny proces, czy łączy się z uruchomioną aplikacją?
4. Na czym ma polegać tryb izolowany?
5. Kiedy macOS ma dostać aktualizacje z aplikacji?
6. Które pomysły z planu agenta lokalnego są już zrobione, a które nadal potrzebne?
