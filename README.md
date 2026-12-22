<p align="center">
  <img src="docs/design/lLLM-logo.png" alt="lLLM" width="96">
</p>

<h1 align="center">lLLM Desktop</h1>

<p align="center">
  Lekki desktopowy klient czatu i agenta dla <b>lokalnych modeli językowych</b> — w stylu Claude Code, ale na Twoim serwerze.<br>
  Windows · Rust + Tauri v2 · Angular · API zgodne z OpenAI
</p>

![lLLM — rozmowa w trybie agenta: rozumowanie, wywołania narzędzi i odpowiedź](docs/screenshots/chat-agent.png)

<sub>Rozmowa w trybie agenta przypięta do folderu projektu: rozumowanie, odczyt pliku, wyszukiwanie w migracjach i odpowiedź z poprawką.</sub>

---

## Czym jest lLLM

lLLM to aplikacja na Windows do rozmów z modelami uruchomionymi lokalnie albo w Twojej sieci: **TabbyAPI, LM Studio, Ollama, vLLM, llama.cpp** i każdym innym serwerem z API `/v1/chat/completions`. Rozmowy, ustawienia i pamięć zostają na Twoim komputerze; aplikacja łączy się tylko z serwerem modelu, który wskażesz, i przy starcie z GitHubem, żeby sprawdzić, czy jest nowa wersja (można to wyłączyć albo wskazać własny serwer), oraz — jeśli to włączysz — z internetem.

Poza zwykłym czatem model może pracować jako **agent**: czytać i zmieniać pliki, uruchamiać polecenia, korzystać z gita i serwerów MCP — a każdą ryzykowną operację najpierw pokazuje Ci do zatwierdzenia.

## Funkcje

### Czat

- odpowiedzi na żywo (streaming bez twardych limitów czasu — działa z kontekstem 256k), **Zatrzymaj** / Esc w każdej chwili;
- **rozumowanie** modeli „myślących” w zwijanym bloku (`reasoning_content`, `<think>…</think>`), poziom myślenia wybierany w menu trybu;
- **załączniki**: obrazy dla modeli z wizją oraz PDF, DOCX, PPTX, arkusze i pliki tekstowe jako tekst; **skanowane PDF-y** (bez warstwy tekstowej) czyta wbudowany OCR (PaddleOCR, działa offline);
- **Ponów**, edycja pytania, wersje odpowiedzi „‹ 1/3 ›”, **Rozgałęź** rozmowę od dowolnej odpowiedzi;
- kolejka wiadomości (Enter w trakcie odpowiedzi); „Wyślij teraz” (albo Ctrl+Enter) przerywa odpowiedź i wysyła wiadomość od razu, a „Przekaż agentowi” podaje ją pracującemu agentowi bez przerywania;
- licznik kontekstu, **automatyczne kompaktowanie** długich rozmów (model streszcza najstarsze tury), statystyki odpowiedzi (tokeny, tok/s, czas do 1. tokenu);
- **porównanie modeli** — to samo pytanie do innego modelu jednym kliknięciem i wersje odpowiedzi obok siebie (model, tokeny, szybkość, treść);
- **podgląd artefaktów** — strona HTML, rysunek SVG albo diagram Mermaid z odpowiedzi otwiera się w panelu obok rozmowy, w izolowanej ramce;
- **kolory kodu i wzory matematyczne** (LaTeX) w odpowiedziach;
- **długie dokumenty** — z załącznika większego niż kontekst model dostaje fragmenty pasujące do pytania;
- **czytanie na głos** głosami systemu (bez internetu) i **dyktowanie** przez własny serwer mowy (whisper.cpp, Speaches, LocalAI — API OpenAI);
- **szybkie pytanie z dowolnego miejsca** — Ctrl+Alt+Q otwiera małe okno pytania, odpowiedź czeka w nowej rozmowie; ikona w zasobniku systemowym (opcjonalnie zamknięcie okna chowa lLLM do zasobnika);
- **kilka rozmów obok siebie** — do czterech, w połowach i ćwiartkach okna: przeciągnij rozmowę z listy na krawędź panelu (albo „Otwórz obok”, Ctrl+klik); granice przesuwane myszą i strzałkami; rozmowy odpowiadają równolegle — gdy jedna pracuje, w innej (także w tym samym panelu) możesz od razu pisać i wysyłać;
- **powiększanie obrazów** — kliknięcie miniatury obrazu w wysłanej wiadomości pokazuje go w powiększeniu (Esc zamyka); rozmowa, w której model pracuje, ma na liście pulsującą kropkę i akcentowy pasek;
- **podzadania** — agent zleca samodzielną pracę osobnej rozmowie (pod zlecającą na liście), widocznej na żywo w panelu obok; wraca tylko wynik, domyślnie tylko odczyt;
- **status oczekiwania** — zamiast samych kropek: co model właśnie czyta lub analizuje i od ilu sekund;
- **przypinanie rozmów** na górze listy (ikona albo klawisz P), reszta w grupach Dziś / Wczoraj / Ostatnie 7 dni / Starsze; szerokość listy zmienisz, przeciągając jej krawędź (albo strzałkami na uchwycie, podwójny klik — domyślna);
- **okno szukania Ctrl+K** w tytułach i treści wszystkich rozmów (bez znaczenia wielkości liter i polskich znaków): każda pasująca wiadomość z fragmentem, strzałki i Enter otwierają rozmowę przy tej wiadomości, przy pustym polu ostatnie rozmowy i **Ctrl+F w otwartej rozmowie** z podświetleniem trafień, eksport rozmowy do Markdown;
- **inspektor zapytań** — dokładnie to, co poszło do serwera i co wróciło (bez klucza API);
- **statystyki** — rozmowy, odpowiedzi, tokeny i szybkość według modelu, wykres odpowiedzi dziennie (7 dni / 30 dni / wszystko).

### Agent

- narzędzia plikowe (`read_file` — także tekst z PDF, DOCX, PPTX i arkuszy oraz obrazy dla modeli z wizją, `list_directory`, `search_files`, `write_file`, `edit_file`), wiersz poleceń (`run_command`), **procesy w tle** (serwer deweloperski, watcher), **git** (status, diff, log, commit), **plan zadania** widoczny nad polem wiadomości;
- **serwery MCP** (stdio, Streamable HTTP i starszy HTTP+SSE) — zarządzane w Ustawienia → MCP w formularzu albo w JSON-ie (format `mcpServers`, można wkleić gotową konfigurację), z importem i eksportem do pliku; w trybie agenta model sam przegląda, dodaje, zmienia i usuwa serwery (za Twoją zgodą), a narzędzia serwera oznaczonego jako **zaufany** działają bez pytania;
- **projekt**: rozmowa przypięta do folderu, a gdy trzeba — do kilku (menu folderów otwiera każdy w Eksploratorze albo terminalu) — ścieżki względne i polecenia działają w nim, `AGENTS.md`/`CLAUDE.md` trafia do promptu, `@plik` dołącza plik do wiadomości, a wbudowane `/init` analizuje projekt i tworzy (albo aktualizuje) taki plik z jego opisem;
- **folder `.agents` w projekcie** — pliki `.md` w układzie znanym z Claude Code i Codex, wykrywane same: `rules/*.md` (i `.md` wprost w folderze) trafiają do każdej rozmowy, `skills/<nazwa>/SKILL.md` agent czyta, gdy skill pasuje do zadania, `commands/*.md` są pod `/`, `agents/*.md` to role dla podzadań; każdy plik włączasz i wyłączasz osobno chipem „.agents” pod polem wiadomości;
- **gałąź Gita** projektu widoczna pod polem wiadomości, z przełączaniem na inne gałęzie;
- **osobna kopia projektu dla rozmowy** (git worktree) — tworzona, scalana i usuwana w menu gałęzi;
- **sprawdzanie po zmianach** — polecenie projektu (np. `npm test`) uruchamiane, gdy agent skończy zmieniać pliki; błędy wracają do niego do poprawienia;
- **zadania o stałej porze** (Ustawienia → Zadania) — domyślnie tylko do odczytu, nigdy autonomiczne;
- **tryb tylko do odczytu** — agent czyta i przegląda, ale niczego nie zmienia;
- **narzędzia rozmowy** (przycisk obok „Dołącz”) — serwery MCP i grupy wbudowanych narzędzi (git, procesy, zarządzanie MCP, podzadania, komputer, pamięć) włączane osobno dla każdej rozmowy;
- **mniej narzędzi** (przełącznik w menu trybu albo ustawienie asystenta) — agent dostaje tylko pliki, wyszukiwanie, polecenia i plan; krótszy prompt i mniej pomyłek małych modeli lokalnych;
- **narzędzia MCP na żądanie** (Ustawienia → MCP, włączone domyślnie) — działają same, gdy model jest lokalny, a pełne opisy narzędzi zajęłyby ponad połowę jego kontekstu: model dostaje wtedy listę narzędzi, a opisy z serwera dopiero, gdy po któreś sięgnie. W pozostałych przypadkach i w profilach chmurowych idą pełne opisy, bo tak jest szybciej;
- **tryb „Autonomiczny w projekcie”** — bez pytania: pliki w folderze projektu, typowe polecenia (instalacja pakietów, testy, build, git do odczytu i commit) i zaufane serwery MCP; o resztę agent pyta. W nowej rozmowie o folderze, w którym tryb jest już włączony w innej, pojawia się przycisk „Włącz tryb w projekcie” — nic nie włącza się samo;
- **pełny dostęp** (ryzykowny, włączany w rozmowie po potwierdzeniu) — agent robi wszystko bez pytania o zgodę, aż skończy zadanie;
- **sterowanie komputerem** (domyślnie wyłączone, przełącznik w menu trybu) — agent wybiera okno programu, patrzy na nie (zrzut ekranu albo lista przycisków i pól) i klika, pisze, naciska skróty i przewija; każde działanie za Twoją zgodą;
- tolerancja dla lokalnych modeli: wywołania narzędzi napisane tekstem (`<tool_call>`, format Qwen3-Coder, Mistral) i „prawie JSON” w argumentach są naprawiane.
- **modele Qwen 3.x i 4.x** rozpoznawane po nazwie: właściwe poziomy myślenia (Qwen4: low/high/xhigh), zalecane `top_k`, rozumowanie przekazywane między krokami agenta i wywołania wpisane w myślenie — bez zmian dla innych modeli. Na serwerze warto włączyć parsery Qwena: w vLLM `--reasoning-parser` i `--tool-call-parser` dla danej wersji (Qwen4: `qwen4`, Qwen3.x: `qwen3` i `qwen3_coder`), w TabbyAPI `tool_format: auto` (albo `qwen3_coder`/`qwen3_5` — ten sam parser obsługuje Qwen3.5, 3.6 i Qwen4).

### Wykonawca bez okna

Jedno zadanie z wiersza poleceń, np. dla lOrchestra. Opis zadania idzie na standardowe wejście, a praca toczy się w bieżącym folderze:

```sh
lLLM --execute [--model ID] [--api-base URL] [--context TOKENY] < brief.md
```

- serwer, model i kontekst są z ustawień lLLM (opcje je zastępują; zapisany klucz API nie trafia na inny serwer); działa także obok otwartego okna i nie zapisuje rozmowy;
- **nikt niczego nie zatwierdza**, więc model może tylko czytać, przeszukiwać i zmieniać pliki w bieżącym folderze (bez `.git`, bez wyjścia przez `..` ani dowiązania); reguły „zabroń” obowiązują; nie ma poleceń, serwerów MCP (więc i lTask), internetu, pamięci ani sterowania komputerem, a folder domowy i cały dysk są odrzucane;
- odpowiedź modelu trafia na standardowe wyjście, kroki i odmowy na wyjście błędów; kod 0 = model skończył, 1 = błąd, limit kroków, ucięta odpowiedź albo odmowy i żadnej zmiany w plikach, 2 = złe wywołanie. Kod 0 nie znaczy, że wynik jest dobry — to sprawdzają testy. Gdy zmienna `LORCHESTRA_WARNINGS` wskazuje plik, lLLM dopisuje do niego także każdą odmowę (po jednej w wierszu).

Na macOS program leży w `lLLM.app/Contents/MacOS/lLLM`. Na Windows `lLLM.exe` jest programem okienkowym, więc w terminalu trzeba przekierować wyjścia do pliku lub potoku.

### Internet i pamięć

- **Internet** (domyślnie wyłączony): wyszukiwanie przez DuckDuckGo albo własny SearXNG i czytanie stron; pod odpowiedzią lista źródeł;
- **Pamięć między rozmowami** — notatki w Markdown, które model zapisuje na Twoją prośbę i widzi w kolejnych rozmowach; potrafi je też przeszukać, a usuwa notatkę dopiero po Twojej zgodzie.
- **bazy wiedzy** — foldery i pliki, z których do rozmowy trafiają pasujące fragmenty (wyszukiwanie po słowach, na tym komputerze);

### Wygoda

- **asystenci** — zapisane zestawy: prompt, model i tryb agenta, wybierane w menu trybu;
- **profile połączeń** — kilka serwerów (URL, klucz, model, długość odpowiedzi, kontekst) przełączanych jednym kliknięciem — także z menu modelu w pasku tytułu; zapisany profil edytujesz ołówkiem na jego chipie, a usunięcie trzeba potwierdzić;
- TabbyAPI: ładowanie i zwalnianie modeli z aplikacji, licznik tokenów wpisywanej wiadomości;
- **menu pod prawym klikiem** — na rozmowach, wiadomościach, linkach, blokach kodu, folderach, gałęzi, nazwie modelu i w polach tekstowych;
- zapisane prompty pod `/`, ciemny i jasny motyw, skróty klawiszowe, powiadomienia Windows, gdy odpowiedź jest gotowa albo agent czeka na zgodę;
- **interfejs po polsku albo po angielsku** (Ustawienia → Interfejs → Język; „Systemowy” bierze język Windows) — w tym języku są też powiadomienia, menu zasobnika, komunikaty błędów i polecenia wysyłane do modelu; liczby i daty w formacie tego języka;
- **aktualizacje z GitHuba albo z własnego serwera** (podpisane), z oknem „Co nowego” (opisy wersji po polsku);
- **eksport i import** wszystkich danych do jednego pliku JSON (rozmowy z załącznikami, ustawienia, pamięć — bez kluczy API) oraz **kopie zapasowe** rozmów jako pliki ZIP we wskazanym folderze — przyciskiem albo cyklicznie co wybraną liczbę godzin lub dni (Ustawienia → Dane; domyślnie wyłączone); „Przywróć z kopii…” wraca do wybranej kopii po ponownym uruchomieniu, a obecną bazę odkłada obok.

## Bezpieczeństwo i prywatność

- **Zgoda na narzędzia.** Bez pytania działają tylko operacje do odczytu w folderach, które dopuścisz (i w folderze projektu). Zapis plików, polecenia, procesy, commity i narzędzia MCP czekają na Twoje „Zezwól” — z podglądem zmian (diff). Możesz zapisać stałe reguły Zezwalaj/Blokuj (Ustawienia → Uprawnienia).
- **Punkty przywracania.** Przed zmianą pliku agent zapisuje jego kopię; „Cofnij zmiany plików” pod odpowiedzią przywraca stan sprzed niej, „Pokaż zmiany” pokazuje diff podzielony na fragmenty — każdy możesz zachować albo cofnąć osobno (albo cofnąć cały plik).
- **Klucze API** trzymane są w Menedżerze poświadczeń Windows (na macOS w Pęku kluczy), nie w pliku konfiguracji; nie trafiają też do plików eksportu (ani wartości zmiennych środowiskowych serwerów MCP).
- **Logowanie do serwerów MCP (OAuth)** odbywa się w przeglądarce, z PKCE. Tokeny są w Menedżerze poświadczeń i trafiają tylko do serwera, dla którego je wydano; adresy logowania muszą być `https` (albo na tym komputerze).
- **Dźwięk** z dyktowania trafia tylko na serwer mowy, którego adres podasz; bez adresu mikrofon się nie pojawia.
- **Pełny dostęp jest ryzykowny i wyraźnie oznaczony.** Włącza się osobno w każdej rozmowie, po potwierdzeniu; wtedy działania agenta nie czekają na zgodę, a zatrzymać go mogą tylko reguły „Blokuj” i przycisk Stop.
- **„Autonomiczny w projekcie” to nie izolacja.** Sprawdzane są ścieżki i polecenia, które agent podaje, ale skrypt uruchomiony dozwolonym poleceniem (np. `npm test` albo instalacja pakietu) może sięgnąć poza folder. Zapis poza folderem i do `.git`, usuwanie wielu plików, łańcuchy z nieznanym poleceniem, przekierowania, zmienne `%…%` i `$…`, sterowanie komputerem, niezaufane serwery MCP i narzędzia internetowe czekają na zgodę. Reguły „Blokuj” mają pierwszeństwo. Folderem projektu nie może być cały dysk ani profil użytkownika. Na Windows polecenia są czytane jak przez `cmd`, na macOS jak przez `sh`: tam pytają też `find`, `sort`, `||`, pojedyncze `&` oraz znaki `\`, `*`, `?`, nawiasy i średnik.
- **Sterowanie komputerem tylko za zgodą.** Domyślnie wyłączone; każde działanie (także zrzut ekranu) czeka na „Zezwól”, a zgoda „w tej sesji” obejmuje jeden program. Zablokowane programy (domyślnie menedżery haseł) i sam lLLM są dla agenta niewidoczne; reguły „zawsze” nie obejmują sterowania komputerem.
- **Internet bez dostępu do sieci lokalnej.** `fetch_url` blokuje adresy prywatne na każdym przekierowaniu; linki z odpowiedzi otwierają się w przeglądarce (tylko http/https).
- **Strict CSP** w aplikacji, Markdown z odpowiedzi czyszczony przez DOMPurify, obrazy zdalne nie są ładowane. Podgląd artefaktów działa w ramce `sandbox` z własną polityką CSP: skrypty strony nie mają dostępu do sieci, plików ani aplikacji.
- **Logi** (`logs/lLLM.log`) zawierają zdarzenia i błędy, nigdy treść rozmów.
- **Oba tryby autonomiczne po przeczytaniu internetu** (strony, wyników wyszukiwania albo niezaufanego serwera MCP) znów pytają o zgodę przed każdą zmianą do końca tej odpowiedzi — taka treść może zawierać cudze polecenia.
- **Jedna kopia programu na folder danych**: drugie uruchomienie pokazuje okno pierwszego. Baza zablokowana przez inny program nie jest odkładana jako „uszkodzona”.

## Wymagania

- Windows 10 lub 11 (x64) z WebView2 (w Windows 11 jest wbudowany) — albo macOS 11 lub nowszy, po [zbudowaniu ze źródeł](#budowanie-ze-źródeł) (bez sterowania komputerem i aktualizacji z poziomu aplikacji);
- serwer modelu z API zgodnym z OpenAI, np.:

| Serwer                     | Typowy adres                |
| -------------------------- | --------------------------- |
| TabbyAPI                   | `http://localhost:5000/v1`  |
| LM Studio                  | `http://localhost:1234/v1`  |
| Ollama                     | `http://localhost:11434/v1` |
| vLLM                       | `http://localhost:8000/v1`  |
| llama.cpp (`llama-server`) | `http://localhost:8080/v1`  |

Agent działa najlepiej z modelami, które obsługują wywołania narzędzi (np. rodziny Qwen, Gemma, Mistral).

## Instalacja

1. Pobierz `lLLM_<wersja>_x64-setup.exe` ze strony [Releases](https://github.com/marcingryczon/lLLM/releases/latest) i uruchom go (jedna zgoda UAC; domyślnie `Program Files\lLLM`, folder można zmienić). Instalator jest podpisany kluczem aktualizatora, ale nie certyfikatem Windows, więc SmartScreen może ostrzec — „Więcej informacji” → „Uruchom mimo to”.
2. Dane aplikacji — `config.json`, baza rozmów `lLLM.db`, `memory/`, `logs/` — leżą obok programu, a gdy ten folder nie pozwala na zapis (np. Program Files), w `%LOCALAPPDATA%\lLLM`. Program uruchomiony z folderu kompilacji (`npm run app`, `npm run tauri dev`) trzyma dane w `%LOCALAPPDATA%\lLLM-dev`, a zmienna `LLLM_DATA_DIR` wskazuje dowolny folder. Na macOS zawsze w `~/Library/Application Support/lLLM`.
3. Nowe wersje instalują się z poziomu aplikacji (Ustawienia → Aktualizacje) — domyślnie z wydań na GitHubie, a po wpisaniu innego adresu z własnego serwera: „Zainstaluj i uruchom ponownie” od razu, albo „Pobierz” teraz i instalacja jednym kliknięciem, kiedy zechcesz.

## Pierwsze kroki

1. **Ustawienia → Połączenie**: wpisz adres serwera (wystarczy `http://host:port` — `/v1` zostanie dopisane) i klucz API, jeśli serwer go wymaga. „Testuj połączenie” pokaże listę modeli.
2. Wybierz model z listy albo wpisz jego nazwę. Zapisz połączenie jako **profil**, jeśli używasz kilku serwerów. „Sprawdź model” zada serwerowi kilka krótkich pytań i pokaże, co naprawdę działa (liczby tokenów, wyłączanie myślenia, narzędzia, obrazy); wynik zapamiętasz dla parametru przyciskiem „Przyjmij” albo ustawisz ręcznie.
3. **Generowanie**: „Kontekst modelu” zostaw na `0`, żeby odczytać go z serwera (większej wartości niż okno serwera program i tak nie użyje); „Maks. długość odpowiedzi” to limit jednej odpowiedzi (razem z myśleniem), nie całej rozmowy.
4. Pisz w zakładce **Czat**. Pod polem wiadomości wybierasz **foldery projektu** (po lewej) i **tryb rozmowy** (po prawej): czat albo agent, internet, sterowanie komputerem, poziom myślenia i asystenta.
5. Dla agenta dodaj w **Ustawienia → Agent** foldery, które może czytać bez pytania.

**Skróty:** Ctrl+Alt+Q szybkie pytanie (w całym systemie) · Ctrl+N nowa rozmowa · Ctrl+klik (albo O) na rozmowie w liście — otwórz obok · Ctrl+K szukaj w rozmowach · Ctrl+F szukaj w otwartej rozmowie (Enter / Shift+Enter — następne / poprzednie) · Ctrl+, ustawienia · Enter wyślij (w trakcie odpowiedzi: do kolejki) · Shift+Enter nowa linia · Ctrl+Enter wyślij teraz / steruj agentem · Esc przerwij.

## Budowanie ze źródeł

Wymagania: [Rust](https://rustup.rs) (stable, MSVC), Node.js 22+ z npm, [wymagania Tauri dla Windows](https://v2.tauri.app/start/prerequisites/) (Visual Studio Build Tools, WebView2). NSIS pobiera się sam przy pierwszym buildzie instalatora. Na macOS zamiast narzędzi Visual Studio wystarczą Xcode Command Line Tools (`xcode-select --install`).

```sh
npm install && npm install --prefix frontend   # zależności
npm run tauri dev        # aplikacja w trybie deweloperskim (Angular na :4200 startuje sam)
npm run app:build        # sam plik exe do testów: src-tauri/target/fast/lLLM.exe (szybki build bez LTO)
npm run app:build:release  # exe w wersji wydania: src-tauri/target/release/lLLM.exe
npm run app              # uruchom ten exe (dane w %LOCALAPPDATA%\lLLM-dev, osobno od zainstalowanej wersji)
npm run installer        # instalator NSIS: src-tauri/target/release/bundle/nsis/ (na macOS: .app i .dmg w bundle/)
```

### Testy

```sh
npm test                 # Angular (Vitest w headless Chromium)
npm run test:rust        # Rust: testy jednostkowe i integracyjne (serwery LLM/MCP mockowane)
npm run test:scripts     # skrypty wydania
npm run app:build && npm run test:app   # zbudowana aplikacja z atrapą serwera (Windows)
npm run test:perf                       # wydajność zbudowanej aplikacji na dużej bazie (Windows)
LLLM_LIVE_BASE=http://127.0.0.1:1234 LLLM_LIVE_MODEL=<id> npm run test:live   # z prawdziwym serwerem (z kluczem: LLLM_LIVE_KEY=…)
```

Projekt powstaje w ścisłym **TDD** — każda zmiana zaczyna się od testu, który bez niej nie przechodzi.

### Wydawanie aktualizacji

Pełna procedura dla GitHuba, krok po kroku, z poleceniami i sprawdzeniem na końcu: [`docs/DEVELOPMENT.md` → „Wydanie nowej wersji na GitHubie”](docs/DEVELOPMENT.md#wydanie-nowej-wersji-na-githubie). W skrócie:

1. Podnieś wersję w `src-tauri/tauri.conf.json` i `src-tauri/Cargo.toml`, opisz ją w sekcji `## <wersja>` w [`CHANGELOG.md`](CHANGELOG.md).
2. `npm run installer -- --base http://<serwer>/<folder>/` — buduje instalator podpisany kluczem `%USERPROFILE%\.tauri\lllm-updater.key` (poza repozytorium) i zapisuje `latest.json`.
3. Skopiuj instalator i `latest.json` z `src-tauri/target/release/bundle/nsis/` na serwer albo — dla GitHuba (`--base https://github.com/<konto>/lLLM/releases/latest/download`) — dołącz je razem z plikiem `.sig` do wydania o tagu `v<wersja>`; aplikacje z tym adresem w Ustawienia → Aktualizacje zobaczą nową wersję.

Bez klucza powstaje instalator niepodpisany, którego aktualizator nie przyjmie.

Podpis kodu Windows (żeby SmartScreen nie ostrzegał przy instalacji) jest opcjonalny: zmienna `LLLM_SIGN_THUMBPRINT` albo `LLLM_SIGN_COMMAND` — opis i skąd wziąć certyfikat: [`docs/DEVELOPMENT.md` → „Podpis instalatora”](docs/DEVELOPMENT.md#podpis-instalatora-certyfikat-windows). `npm run notices` odświeża `THIRD-PARTY-NOTICES.md` (robi to też `npm run installer`).

### Jak dodać tłumaczenie

Teksty interfejsu i backendu są w plikach JSON: płaskie klucze (`"chat.send": "Send"`), parametry w klamrach (`{name}`), liczba mnoga jako `klucz.one` / `.few` / `.many` / `.other` (formy według [CLDR](https://cldr.unicode.org/index/cldr-spec/plural-rules) danego języka; wybiera je parametr `count`). Wzorem jest angielski — brakujący klucz wyświetla się po angielsku.

1. Skopiuj [`frontend/src/i18n/en.json`](frontend/src/i18n/en.json) do `frontend/src/i18n/<kod>.json` (np. `de.json`) i przetłumacz wartości — klucze i nazwy parametrów zostają bez zmian.
2. Dopisz język w [`frontend/src/app/core/i18n/languages.ts`](frontend/src/app/core/i18n/languages.ts) (`LANGUAGES`: kod, nazwa w tym języku, `load`) — pojawi się w Ustawienia → Interfejs → Język.
3. Skopiuj [`src-tauri/locales/en.json`](src-tauri/locales/en.json) do `src-tauri/locales/<kod>.json` (powiadomienia, zasobnik, błędy, polecenia dla modelu), przetłumacz i dopisz go w `LANGS` w [`src-tauri/src/i18n.rs`](src-tauri/src/i18n.rs). Jeśli język ma inne formy liczby mnogiej niż `one`/`other`, dodaj jego regułę w `plural_form` (interfejs liczy je sam przez `Intl.PluralRules`).
4. `npm run check` — testy sprawdzą, że plik ma wszystkie klucze angielskiego z tymi samymi parametrami i że w kodzie nie został tekst spoza plików tłumaczeń.

Opisy wersji („Co nowego”, [`CHANGELOG.md`](CHANGELOG.md)) zostają po polsku.

## Architektura w skrócie

```
src-tauri/            Rust + Tauri v2
  src/commands/       komendy wywoływane z UI (czat, sesje, ustawienia, MCP, pamięć)
  src/agent.rs        pętla agenta (wywołania narzędzi, zgody, sterowanie)
  src/client.rs …     klient OpenAI, parser SSE, strumień, kontekst, kompaktowanie
  src/tools.rs …      narzędzia: pliki, polecenia, git, procesy, plan, internet, pamięć, MCP
  src/db.rs           SQLite: rozmowy, wiadomości, załączniki, punkty przywracania
  src/i18n.rs         teksty backendu w języku interfejsu (pliki locales/<kod>.json)
frontend/             Angular (standalone, signals, bez zone.js)
  src/app/core/       stan aplikacji, most do Tauri, typy generowane z Rusta (ts-rs), tłumaczenia (core/i18n)
  src/i18n/           pliki tłumaczeń interfejsu (en.json, pl.json)
  src/app/features/   czat, sesje, ustawienia, MCP, pamięć, statystyki, panel modelu
  src/app/shared/ui/  komponenty prezentacyjne
docs/design/          makiety (.pen + PNG) — wiążąca specyfikacja interfejsu
scripts/              budowa instalatora i manifestu aktualizacji
```

Interfejs i backend komunikują się komendami Tauri oraz zdarzeniami (`chat/delta`, `chat/done`, `agent/tool`, …); typy przesyłanych danych są generowane z Rusta, więc rozjazd nazw pól wychodzi już przy kompilacji.

## Dokumentacja

- [`CHANGELOG.md`](CHANGELOG.md) — zmiany w kolejnych wersjach (to samo widać w aplikacji jako „Co nowego”);
- [`docs/DEVELOPMENT.md`](docs/DEVELOPMENT.md) — założenia, wiążące makiety, plan budowy, postęp i ryzyka;
- [`CLAUDE.md`](CLAUDE.md) — szczegółowy opis modułów i zasad pracy z kodem;
- [`docs/design/`](docs/design/) — makiety ekranów i komponentów.

## Licencja

[MIT](LICENSE). Biblioteki i modele OCR, z których korzysta lLLM, mają własne licencje — lista z ich tekstami: [`THIRD-PARTY-NOTICES.md`](THIRD-PARTY-NOTICES.md) (instalowana też obok programu).
