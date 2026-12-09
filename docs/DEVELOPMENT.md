# lLLM Desktop — dokumentacja deweloperska

Założenia, makiety (wiążące), plan budowy, postęp i ryzyka. Opis aplikacji dla użytkownika: [README](../README.md); zasady pracy z kodem: [CLAUDE.md](../CLAUDE.md).

Lekka aplikacja desktopowa (w stylu Claude Code) do pracy z **lokalnymi modelami LLM** (Qwen, Gemma i inne) przez interfejs OpenAI-compatible.

**Stack:** Rust (Tauri v2) + Angular (standalone components + signals).

## Hipotezy / założenia

| Dezycja | Wartość |
|---|---|
| Backend desktopowy | Rust + Tauri v2 (lekki binarz ~10–15 MB, natywny instalator) |
| Frontend | Angular standalone + signals (bez NgRx) |
| Instalator Windows | **NSIS, instalacja dla wszystkich użytkowników** (`installMode: perMachine`, jedna zgoda UAC). Domyślnie `Program Files\lLLM` — tam dane (`config.json`, `lLLM.db`, logi) trafiają do `%LOCALAPPDATA%\lLLM` (folder programu jest tylko do odczytu); w folderze z prawem zapisu leżą obok programu. **Katalog można wybrać dowolny**; folder bez prawa zapisu blokuje „Dalej” z wyjaśnieniem (`src-tauri/windows/hooks.nsh`, `.onVerifyInstDir`) na stronie „Wybierz lokalizację” (przy instalacji z oknami — tryb cichy `/S` ją pomija, wtedy `/D=ścieżka`). MSI porzucone (per-machine do Program Files) |
| Zakres MVP | Pełne MVP: chat, streaming, ustawienia, historia + **tool calling (agent mode)** |
| Motyw | Ciemny + jasny (przełącznik) |
| Lokalizacja konfiguracji | `config.json` + `lLLM.db` **obok binarki** (w katalogu wybranym przy instalacji), nie w `%APPDATA%`. Jeśli ten katalog nie jest zapisywalny dla użytkownika (np. Program Files), aplikacja używa `%LOCALAPPDATA%\lLLM` zamiast się wywracać — zweryfikowane z `icacls /deny` |
| API | OpenAI-compatible (`/v1/chat/completions`, `/v1/models`) — TabbyAPI, LM Studio, Ollama, vLLM, llama.cpp |
| Wybór modelu | Ręcznie — pobieranie listy z `/v1/models` + ręczne wpisanie nazwy |
| Moduł MCP | Zarządzanie serwerami MCP: **stdio** (lokalny proces: polecenie + argumenty) oraz **SSE** (odległy serwer: URL); CRUD zapisywane w `config.json` (`mcp_servers`); test połączenia = sonda (stdio: start procesu i czytelność wyjścia, SSE: `GET` URL i status 2xx); UI pokazuje status każdego serwera, licznik "x z y serwerów połączone · n narzędzi" oraz edytowalny widok JSON konfiguryzacji (widok-only, źródłem prawdy jest backend) |
| Zgoda na narzędzia (p2-3) | **Polityka mieszana**: narzędzia tylko-do-odczytu w obrębie katalogów dozwolonych wykonują się od razu; wszystko inne (ścieżki spoza listy, zapis, polecenia, narzędzia MCP) czeka na zgodę w karcie narzędzia w czacie (Zezwól / Odrzuć / „zawsze w tej sesji”). Pętla agenta wstrzymuje się do decyzji (zdarzenie `agent/approval` ↔ komenda `resolve_tool_call`) |
| Przerwanie generowania | Komenda `cancel_chat(sessionId)` + `CancellationToken` per sesja; przycisk **Zatrzymaj** (Esc) zastępuje „Wyślij” podczas strumienia; częściowa odpowiedź jest zapisywana z oznaczeniem „przerwano” |
| Rozumowanie modelu | `reasoning_content` z delty SSE (oraz bloki `<think>…</think>` w `content`) trafiają do osobnego zdarzenia `chat/reasoning`, renderowane jako zwijany blok „Rozumowanie · n s”; **nie** są wysyłane z powrotem do modelu w historii |
| Agent w UI | Agent też streamuje (`chat/delta`) i emituje `agent/tool` przy każdym wywołaniu — UI pokazuje karty narzędzi na żywo, a nie dopiero po `chat/done`; licznik „krok n/8” |
| Parametry generowania | Ustawienia: temperatura, top_p, **max_tokens**, **prompt systemowy** (dołączany jako pierwsza wiadomość `system`, nie zapisywany w historii sesji) |
| Nawigacja | Pasek tytułu: logo + chip modelu + status połączenia; zakładki **Czat / Ustawienia / MCP**; skróty Ctrl+N (nowa sesja), Ctrl+, (ustawienia), Ctrl+K (szukaj sesji), Esc (stop) |
| Stan połączenia | Komenda `test_connection` (GET `/models` z kluczem) przy starcie i z ustawień; wynik zasila kropkę statusu w pasku i kartę „Brak połączenia” w pustym stanie (401 → podpowiedź o kluczu API) |
| Dostępność | Kontrast tekstu ≥ 4.5:1 (WCAG AA) w obu motywach — tokeny `text-muted` i `accent-solid` (tło przycisków) poprawione w makiecie |

### Środowisko docelowe (zweryfikowane)

- Rust / Cargo: 1.99.1 / 1.89
- Node / npm: v26.12.1 / 11.17.0
- TabbyAPI: `http://localhost:5000`, **auth włączone** (401 bez klucza API)
- Model startowy: `Qwen3.8-27B-exl3-4bpw` (vision, reasoning, tool calls `qwen3_5`)
- Długi kontekst: `max_seq_len: 262144` → klient musi obsługiwać długi streaming bez timeoutu

## Makiety (wiążące)

Źródło prawdy dla UI: [`docs/design/lLLM-design-pen-dev.pen`](design/lLLM-design-pen-dev.pen) — implementacja ma się zgadzać z makietami (układ, teksty PL, stany, tokeny kolorów). W pliku są tylko aktualne makiety, na czterech stronach: **Czat**, **Ustawienia, MCP i Pamięć**, **Komponenty**, **Logo**. Nowsza wersja ekranu (v4 > v3 > v2) wygrywa tam, gdzie się pokrywają; pasek tytułu na starszych ekranach zastępuje `TitleBar v13`.

### Czat

| Ekran / komponent (nazwa w .pen) | PNG |
|---|---|
| `Chat v2 · agent w toku` — nawigacja w pasku, status połączenia, chronologia, rozumowanie, karty narzędzi, Zatrzymaj | [lLLM-v2-chat-agent-dark.png](design/lLLM-v2-chat-agent-dark.png) |
| `Empty v2 · pierwsze uruchomienie` — CTA, karta „Brak połączenia”, skróty | [lLLM-v2-empty-dark.png](design/lLLM-v2-empty-dark.png) |
| `Chat v3 · nowa sesja (pusta)` — na środku pustej sesji: „Nowa sesja”, który model odpowie, karta „Brak połączenia” (gdy trzeba) i podpowiedzi (pliki, projekt, tryb agenta); znika po pierwszej wiadomości | [lLLM-v3-chat-new-session-dark.png](design/lLLM-v3-chat-new-session-dark.png) |
| `Chat v2 · usuń sesję (modal)` — potwierdzenie usunięcia sesji; w pasku przycisk zwijania listy sesji; odpowiedzi podpisane nazwą modelu | [lLLM-v2-delete-session-dark.png](design/lLLM-v2-delete-session-dark.png) |
| `Chat v3 · zmiany plików i kompaktowanie` — separator „Starsza część rozmowy jest streszczona dla modelu” z rozwijanym streszczeniem; „Pokaż zmiany (n)” pod odpowiedzią agenta (pliki: status, +/−, diff); „Kompaktuj” przy liczniku kontekstu; przełącznik „Kompaktuj automatycznie” w Ustawieniach → Model | [lLLM-v3-chat-changes-compact.png](design/lLLM-v3-chat-changes-compact.png) |
| `Dialog · Co nowego` — po aktualizacji: „Zaktualizowano do wersji x.y.z”, lista zmian, „OK” | [lLLM-v3-dialog-whatsnew.png](design/lLLM-v3-dialog-whatsnew.png) |
| `Dialog · Co nowego (historia)` — Ustawienia → Aktualizacje → „Wszystkie wersje…”: szerokie okno (760 px) „Co nowego w lLLM”, każda wersja z wbudowanego CHANGELOG.md jako osobna sekcja (najnowsza pierwsza), „OK”; tytuł i „OK” stałe, przewija się tylko treść | [lLLM-v4-dialog-history.png](design/lLLM-v4-dialog-history.png) |
| `Chat v4 · rozgałęzienie, model i tryb per sesja` — „Rozgałęź” pod odpowiedzią asystenta (nowa sesja „<tytuł> · gałąź” z historią do tej odpowiedzi), ikona gałęzi i model sesji na liście, chip „Agent” w kompozytorze (tryb zapisany w sesji) | [lLLM-v4-chat-branch.png](design/lLLM-v4-chat-branch.png) |
| `Dialog · Inspektor zapytań` — „Zapytanie” pod odpowiedzią (`Reply Actions v4`): lista ostatnich zapytań sesji (czat / agent · krok n / streszczenie / tytuł, godzina, tokeny), szczegóły wybranego (POST, status, 1. token, tok/s, finish_reason), zakładki „Zapytanie” (JSON jak wysłany) / „Odpowiedź”, „Kopiuj”, „Zamknij” | [lLLM-v5-dialog-inspector.png](design/lLLM-v5-dialog-inspector.png) |
| `Menu · Procesy w tle` — chip „Procesy n” w kompozytorze (zielona kropka, gdy coś działa; widoczny tylko, gdy rozmowa ma procesy), panel „Procesy w tle”: polecenie, id · stan · folder, ostatnia linia wyjścia, „Zatrzymaj” przy działających, czerwona kropka przy kodzie ≠ 0, notka o kończeniu procesów | [lLLM-v5-component-processes.png](design/lLLM-v5-component-processes.png) |
| `Panel · Plan agenta` — nad kompozytorem, gdy agent ma plan (`update_plan`): „Plan”, „n z m”, pasek postępu; rozwinięty: kroki (✓ zrobione — wyszarzone, przekreślone; bieżący — akcent i tło; do zrobienia — pusty okrąg); zwinięty: „Teraz: <bieżący krok>” | [lLLM-v5-component-plan.png](design/lLLM-v5-component-plan.png) |
| `Karta · Interfejs` — przełącznik „Powiadomienia systemowe” z opisem (okno w tle: odpowiedź gotowa albo agent czeka na zgodę) | [lLLM-v6-settings-interface.png](design/lLLM-v6-settings-interface.png) |
| `Powiadomienie · Windows` — toast „Odpowiedź gotowa” (tytuł sesji · początek odpowiedzi) i „Agent czeka na zgodę” (tytuł sesji · powód z karty narzędzia) | [lLLM-v6-component-notifications.png](design/lLLM-v6-component-notifications.png) |
| `Karta · Asystenci` — zakładka po „Prompty”: opis, karta na asystenta (nazwa, model — pusty = model rozmowy, tryb agenta: domyślnie / wł. / wył., prompt systemowy, ×), „Dodaj asystenta” | [lLLM-v7-settings-assistants.png](design/lLLM-v7-settings-assistants.png) |
| `Menu · Asystent` — chip w kompozytorze (nazwa asystenta; widoczny, gdy jest choć jeden asystent) i menu: „Bez asystenta”, asystenci z linią „model · agent”, ✓ przy wybranym, „Zarządzaj asystentami…” | [lLLM-v7-component-assistant-menu.png](design/lLLM-v7-component-assistant-menu.png) |
| `Karta · Generowanie` — pole „Maks. długość odpowiedzi” (było „Max tokens”) z podpowiedzią „razem z myśleniem · 0 = bez limitu”, obok „Kontekst modelu”; w czacie „limit długości odpowiedzi” | [lLLM-v7-settings-generation.png](design/lLLM-v7-settings-generation.png) |
| `Composer · tylko odczyt` — chip „Tylko odczyt” (kłódka) zaraz po „Agent”, widoczny przy włączonym agencie; włączony jak pozostałe chipy (`$accent-soft`/`$accent`) | [lLLM-v8-component-readonly-chip.png](design/lLLM-v8-component-readonly-chip.png) |
| `Statystyki v8 · 30 dni` — zakładka „Statystyki” (ikona chart-column) na końcu paska tytułu; karta: przełącznik okresu 7 dni / 30 dni / Wszystko, 4 kafelki (Rozmowy · wiadomości, Odpowiedzi · śr. 1. token, Tokeny wejścia · śr. na odpowiedź, Tokeny wyjścia · śr. tok/s), „Odpowiedzi dziennie” (cienkie słupki `$accent-solid`, wskazany `$accent`, dymek z datą, odpowiedziami i tokenami, „najwięcej: n”), tabela „Modele” | [lLLM-v8-stats.png](design/lLLM-v8-stats.png) |
| `Karta · Dane (v12) · kopia zapasowa` — zakładka „Dane”: „Eksport i import” (pola wyboru Rozmowy / Ustawienia / Pamięć, „Eksportuj do pliku…”, „Importuj z pliku…”, wynik importu); „Kopia zapasowa rozmów”: przełącznik „Twórz kopie zapasowe” (domyślnie wyłączony), Tryb Jednorazowo / Cyklicznie, „Co” n godzin/dni, Folder + „Wybierz…”, „Zachowaj n ostatnich kopii”, ostatnia i następna kopia, „Utwórz kopię teraz”, „Otwórz folder kopii”; kopia = ZIP z bazą | [lLLM-v12-settings-data-backup.png](design/lLLM-v12-settings-data-backup.png) |
| `Szukaj w rozmowie v8 · Ctrl+F` — pasek wyszukiwania w otwartej rozmowie (prawy górny róg nad wiadomościami, `$bg-elevated` z cieniem): lupa, pole (obramowanie `$accent`), „2 z 4”, poprzednie / następne (chevron-up/down), zamknij; trafienia w treści `$accent-soft`/`$accent`, bieżące `$accent-solid` z białym tekstem | [lLLM-v8-chat-find.png](design/lLLM-v8-chat-find.png) |
| `Fokus z klawiatury v8` (strona Komponenty) — wspólny wskaźnik fokusu: pierścień 2 px `$accent` z odstępem 2 px wokół przycisków, chipów, ikon, przełączników i linków; pola tekstowe — obramowanie 2 px `$accent`; zakładki, rozmowy na liście i pozycje menu — pierścień wewnątrz (pozycja menu także tło `$accent-soft`); tylko z klawiatury (`:focus-visible`) | [lLLM-v8-component-focus.png](design/lLLM-v8-component-focus.png) |
| `Szukaj w rozmowach v8 · Ctrl+K` — okno wyszukiwania na środku (jak angular.dev): pole u góry, wyniki = wiadomości (tytuł rozmowy z podświetleniem, data po prawej, rola + dłuższy fragment), wybrany wiersz `$bg-elevated` z paskiem `$accent` po lewej, stopka ↵ otwórz · ↓↑ przejdź · Esc zamknij · liczba wyników | [lLLM-v8-search-palette.png](design/lLLM-v8-search-palette.png) |
| `… (puste)` — przed wpisaniem: „Ostatnie rozmowy” (szybkie przełączanie) i podpowiedź | [lLLM-v8-search-palette-empty.png](design/lLLM-v8-search-palette-empty.png) |
| `Sidebar v8 · przycisk szukania` — zamiast pola w liście sesji przycisk „Szukaj w rozmowach…” z `Ctrl K`, otwiera okno wyszukiwania | [lLLM-v8-sidebar-search-button.png](design/lLLM-v8-sidebar-search-button.png) |
| `Sidebar v9 · przypięte i grupy dat` — sekcja „Przypięte” na górze (pinezka $accent przy dacie), reszta w grupach Dziś · Wczoraj · Ostatnie 7 dni · Starsze; ikony Przypnij / Eksportuj / Usuń tylko na wybranym wierszu, po najechaniu i przy fokusie; klawisz P przypina | [lLLM-v9-sidebar-pinned-groups.png](design/lLLM-v9-sidebar-pinned-groups.png) |
| `Sidebar v20 · zmiana szerokości myszą` — prawa krawędź listy sesji to uchwyt (separator): linia $accent 3 px po najechaniu, w trakcie przeciągania i przy fokusie; 220–520 px, zapamiętane; podwójny klik = domyślne 300 px; klawiatura ← → o 16 px, Home / End | [lLLM-v20-sidebar-resize.png](design/lLLM-v20-sidebar-resize.png) |
| `Czat v21 · formatowanie odpowiedzi` — Markdown odpowiedzi: h1 20 / h2 18 / h3 15 px (600), akapit 14 px z interlinią 1,6, kod w linii na tle kodu z ramką, tabela w ramce z promieniem 8 (nagłówek bg-elevated, co drugi wiersz bg-panel, komórki 7×12 px, słowa nie łamią się w środku, szeroka przewija się poziomo), listy z przygaszonymi znacznikami, cytat z paskiem akcentu, linia 1 px | [lLLM-v21-reply-formatting.png](design/lLLM-v21-reply-formatting.png) |
| `Sidebar v22 · rozmowy odpowiadające w tle` — wiersz rozmowy, w której model właśnie odpowiada (w dowolnym panelu, także gdy na ekranie jest inna), ma w linii daty „· odpowiada…” w kolorze $accent; znika po końcu, Stopie albo błędzie; tekst jest częścią nazwy wiersza dla czytnika ekranu | [lLLM-v22-sidebar-replying.png](design/lLLM-v22-sidebar-replying.png) |
| `Ustawienia v23 · zapisane połączenia: edycja i usuwanie` — chip profilu ma ołówek (`aria-expanded`) i ✕; ołówek otwiera pod chipami ramkę akcentu „Edytujesz: <nazwa>” z polami Nazwa, URL API, API Key, Model oraz „Anuluj” / „Zapisz zmiany” (zapis od razu; aktywny profil przełącza połączenie); ✕ otwiera okno „Usunąć połączenie „…”?” z fokusem na „Anuluj” | [lLLM-v23-connection-profiles.png](design/lLLM-v23-connection-profiles.png) |
| `Ustawienia v24 · Interfejs: język` — w Ustawieniach → Interfejs pierwszy wiersz to „Język” (natywny select: „Systemowy (Polski)”, potem języki z nazwami w ich własnym języku) i „Motyw” obok; podpis: gdy aplikacja nie zna języka systemu, używa angielskiego; wybór zmienia interfejs od razu | [lLLM-v24-language.png](design/lLLM-v24-language.png) |
| `Czat v10 · podgląd artefaktu` — blok kodu html / svg / mermaid ma przycisk „Podgląd”; panel po prawej z izolowaną ramką (Odśwież, Kopiuj kod, Zapisz plik, Zamknij, Esc), notka o izolacji; błąd Mermaid jako komunikat w panelu | [lLLM-v10-artifact-preview.png](design/lLLM-v10-artifact-preview.png) |
| `Czat v11 · porównanie modeli` — ikona „Porównaj” pod ostatnią odpowiedzią: menu „Odpowiedz też modelem” (modele z serwera bez bieżącego) i „Pokaż wersje obok siebie”; okno „Porównanie odpowiedzi” z kolumną na wersję (model, statystyki, treść, „Na ekranie”, „Wybierz tę”) | [lLLM-v11-model-compare.png](design/lLLM-v11-model-compare.png) |
| `Czat v14 · sesje obok siebie` — do 3 rozmów obok siebie, każda w panelu z nagłówkiem (tytuł, model, ✕ „Zamknij panel”) i własnym polem wiadomości; aktywny panel w ramce w kolorze akcentu (do niego trafia sesja wybrana z listy, Ctrl+N, Ctrl+K, model z paska tytułu, Esc i Ctrl+F); separator między panelami przeciągany myszą (i ← → z klawiatury, `role=separator`); w wierszu listy sesji ikona „Otwórz obok” (też Ctrl+klik, klawisz O); rozmowa już otwarta tylko aktywuje swój panel | [lLLM-v14-split-sessions.png](design/lLLM-v14-split-sessions.png) |
| `Szybkie pytanie v15 · skrót i zasobnik` — okno szybkiego pytania (pole, model, Enter = nowa rozmowa w głównym oknie, Esc zamyka; na wierzchu, na środku ekranu) wywoływane globalnym skrótem (domyślnie Ctrl+Alt+Q); menu ikony w zasobniku: Pokaż lLLM, Nowa rozmowa, Szybkie pytanie, Zakończ (lewy klik pokazuje okno); Ustawienia → Interfejs: „Ikona w zasobniku systemowym”, „Zamknięcie okna chowa je do zasobnika”, „Skrót szybkiego pytania” (puste = bez skrótu) | [lLLM-v15-quick-ask-tray.png](design/lLLM-v15-quick-ask-tray.png) |
| `Czat v16 · zmiany agenta po fragmencie` — „Pokaż zmiany”: diff pliku podzielony na fragmenty (nagłówek `@@` + „Zachowaj” / „Cofnij”); zachowany fragment przygaszony z „✓ zachowany”, cofnięty zwinięty do „cofnięty — plik jak przed odpowiedzią”; w wierszu pliku „Cofnij plik”; po cofnięciu fokus na następny fragment, plik zmieniony w międzyczasie = odmowa z komunikatem i odświeżenie | [lLLM-v16-hunk-review.png](design/lLLM-v16-hunk-review.png) |
| `Czat v17 · przeciąganie rozmów: połowa / ćwiartka, status analizy` — rozmowę z listy przeciąga się na panel: podświetlona połowa panelu (lewa / prawa / górna / dolna) albo cały panel (środek = otwórz w nim) pokazuje miejsce; tak powstają połowy i ćwiartki okna (do 4 paneli), granice pionowe i poziome przesuwane myszą i strzałkami; „Otwórz obok” przygaszone przy rozmowie już otwartej; zamiast samych kropek status „Model czyta plik „…” (≈n znaków) · s” (agent: „Model analizuje plik … · s” po `read_file`) | [lLLM-v17-drag-quarters.png](design/lLLM-v17-drag-quarters.png) |
| `Czat v18 · podzadania (delegowanie do osobnej rozmowy)` — narzędzie agenta `delegate_task`: rozmowa B (zadanie, projekt, asystent i model A; domyślnie tylko odczyt) pracuje osobno, wynik wraca do A; w A karta „Podzadanie: <tytuł>” — w toku (krok n · ostatnie narzędzie, „Otwórz obok”, „Zatrzymaj” = tylko B), czeka na zgodę (zgoda w panelu B: „Otwórz obok i zdecyduj”), gotowe (zwinięty wynik, „Otwórz rozmowę”); na liście sesji B pod A z wcięciem i ikoną | [lLLM-v18-subtasks.png](design/lLLM-v18-subtasks.png) |
| `ModelPanel v18 · zapisane połączenia` — menu modelu w pasku tytułu: na górze „Zapisane połączenia” (profile: nazwa, adres · model; aktywne zaznaczone, klik przełącza od razu), pod spodem model na serwerze (załadowany, Wyładuj, Dostępne · Załaduj); bez pola klucza administratora — link „Ustawienia połączeń i klucz administratora…” | [lLLM-v18-model-panel-profiles.png](design/lLLM-v18-model-panel-profiles.png) |
| `Czat v8 · zwarte akcje i pasek kompozytora` (zastępuje „Reply Actions v4” i układ chipów kompozytora) — pod odpowiedzią same ikony Kopiuj/Rozgałęź/Zapytanie/Ponów z dymkiem, statystyki w jednej linii po prawej; zmiany plików w osobnym pasku („1 plik zmieniony · Pokaż zmiany · Cofnij”); kompozytor: Agent / Tylko odczyt / Internet jako grupa ikon (tylko odczyt bez agenta wyszarzone), projekt ikona + nazwa do 160 px, asystent bez wyboru = ikona; wąskie okno: Myślenie, kontekst i projekt jako ikony | [lLLM-v8-chat-compact-actions-composer.png](design/lLLM-v8-chat-compact-actions-composer.png) |
| `Chat v4 · @plik i prompty pod /` — „@” w kompozytorze: lista „Pliki projektu” (bez projektu: „Wybierz projekt, żeby wstawiać pliki”), „/” na początku wiadomości: lista „Prompty”; ↑↓ / Enter·Tab / Esc; Ustawienia → Prompty: nazwa z prefiksem „/”, treść, × usuwa, „+ Dodaj prompt” | [lLLM-v4-chat-mentions-prompts.png](design/lLLM-v4-chat-mentions-prompts.png) |
| `TitleBar v13` (**wiąże zamiast pasków tytułu na starszych ekranach**) — przełącznik sesji, znak + logo; po prawej chip aktualizacji, przycisk modelu z kropką stanu połączenia (opis stanu tylko przy problemie; w wąskim oknie chip = sam numer wersji, opis w dymku, nazwa modelu z wielokropkiem) i ikona „Ustawienia” (koło zębate, Ctrl+,) — bez zakładek: Pamięć, MCP i Statystyki są sekcjami Ustawień | [lLLM-v13-titlebar.png](design/lLLM-v13-titlebar.png) |
| `Pasek tytułu · dostępna aktualizacja` — chip „Aktualizacja x.y.z” (otwiera Ustawienia → Aktualizacje) | [lLLM-v3-component-updatechip.png](design/lLLM-v3-component-updatechip.png) |

### Ustawienia, MCP i Pamięć

| Ekran / komponent (nazwa w .pen) | PNG |
|---|---|
| `Ustawienia v19 · okno nad aplikacją, pasek sekcji z ✕` — (v19: nad treścią sekcji pasek z jej nazwą i ✕ po prawej, linia pod spodem; treść przewija się pod paskiem, więc ✕ niczego nie zasłania; MCP, Pamięć i Statystyki bez własnych tytułów) Ustawienia to okno na osobnej warstwie nad czatem (przyciemnione tło, ✕ / Esc / klik w tło zamyka, fokus wraca do koła zębatego); karta bez przewijania z pionową listą sekcji: Połączenie, Generowanie, Myślenie, Agent, Uprawnienia, MCP, Pamięć, Prompty, Asystenci, Interfejs, Statystyki, Dane, **Aktualizacje zawsze ostatnie**; wygląd sekcji jak dotąd (`Settings v3 · pozostałe zakładki`: `Karta · Myślenie`, `Karta · Interfejs`; MCP, Pamięć i Statystyki — treść z `MCP v3`, `Pamięć v3`, `Statystyki v8`), „Zapisz” w stałej stopce sekcji ustawień | [lLLM-v19-settings-modal.png](design/lLLM-v19-settings-modal.png), pozostałe zakładki: [lLLM-v3-settings-tabs.png](design/lLLM-v3-settings-tabs.png) |
| `MCP v3 · serwery` — karta jak w Ustawieniach: lista serwerów ze statusem po lewej, edycja wybranego serwera w miejscu (stdio / HTTP / SSE, argumenty, env, katalog roboczy), stopka Usuń / wynik testu / Testuj / Zapisz | [lLLM-v3-mcp-dark.png](design/lLLM-v3-mcp-dark.png) |
| `Settings v3 · Aktualizacje` — zakładka: zainstalowana wersja (też „lLLM x.y.z” pod listą sekcji), „Sprawdzaj aktualizacje przy starcie”, adres serwera, ramka „Dostępna wersja” z opisem i paskiem pobierania, „Sprawdź teraz” / „Zainstaluj i uruchom ponownie”; bez nowej wersji w tym miejscu ramka „Co nowego w x.y.z” (opis zainstalowanej wersji, „Wszystkie wersje…”) — `Karta · Aktualizacje (Co nowego)` | [lLLM-v3-settings-updates.png](design/lLLM-v3-settings-updates.png), [lLLM-v4-settings-whats-new.png](design/lLLM-v4-settings-whats-new.png) |
| `Pamięć v3 · wpisy` — lista wpisów (tytuł, data, pierwsza linia) z przełącznikiem „Używaj w rozmowach”, „Nowy wpis”, „Otwórz folder”; edytor tytułu i treści, „Usuń” / „Zapisz” | [lLLM-v3-memory-dark.png](design/lLLM-v3-memory-dark.png) |
| `Settings v4 · Połączenie: profile i ostatnie modele` (zastępuje wiersz „Dostawca”) — „Profil połączenia”: chipy zapisanych profili (klik wypełnia URL, klucz i model; × usuwa), „+ Zapisz jako profil”; pole modelu z listą otwieraną w górę: „Na serwerze” i „Ostatnio używane” (× usuwa z listy) | [lLLM-v4-settings-connection.png](design/lLLM-v4-settings-connection.png) |
| `Settings v4 · Połączenie: klucz administratora` — opcjonalny klucz administratora TabbyAPI obok pola API Key; wiersz „Po utracie połączenia ponawiaj co [ms] przez [s]”; opis profili w dymku; zakładka „Prompty” w nawigacji | [lLLM-v4-settings-admin-key.png](design/lLLM-v4-settings-admin-key.png) |

### Komponenty

| Ekran / komponent (nazwa w .pen) | PNG |
|---|---|
| `MessageBubble/assistant` — podpis nazwą modelu, panel kodu z kopiowaniem, „Kopiuj” pod odpowiedzią | [lLLM-v2-component-message.png](design/lLLM-v2-component-message.png) |
| `ToolCallCard` (pending / done / error) | [lLLM-v2-component-toolcallcard.png](design/lLLM-v2-component-toolcallcard.png) |
| `ReasoningBlock` (collapsed / expanded), `Composer` (+ stan `streaming`), `ErrorBanner` (+ „Ponów”) | [lLLM-v2-component-reasoning.png](design/lLLM-v2-component-reasoning.png) |
| `Composer` v3 — pasek: po lewej tryby (spinacz, chip projektu, „Agent”, „Internet”, „Myślenie”), po prawej miernik kontekstu w ramce (pierścień wypełniany zajętą częścią, krótkie liczby „5,2k / 262k”, ikona „Kompaktuj”) i „Wyślij”; komunikat (np. kompaktowania) w osobnej linii nad paskiem z ×; spinacz, chip projektu, chip „Internet”, chip „Myślenie” (poziom rozumowania: auto / wyłączone / niskie / średnie / wysokie), „Wyślij” i „Zatrzymaj” jako ikony (nazwa w dymku), kolejka wiadomości w trakcie odpowiedzi („w kolejce” / „do agenta”), miernik kontekstu, wiersz załączników (`files`, domyślnie ukryty) | [lLLM-v3-component-composer.png](design/lLLM-v3-component-composer.png) |
| `Menu · Myślenie` — własne menu chipa „Myślenie” (nad chipem): nagłówek, poziomy modelu z ✓ przy wybranym, separator, „Dostosuj listę…” | [lLLM-v4-component-effort-menu.png](design/lLLM-v4-component-effort-menu.png) |
| `AttachmentChip` (image / file / error) | [lLLM-v3-component-attachmentchip.png](design/lLLM-v3-component-attachmentchip.png) |
| `MessageBubble/assistant` — Kopiuj / Ponów / statystyki, `limit-note` (ucięcie przez Max tokens, domyślnie ukryte); `MessageBubble/user` — „Edytuj”, `files` | [lLLM-v2-component-message.png](design/lLLM-v2-component-message.png), [lLLM-v3-component-message-user.png](design/lLLM-v3-component-message-user.png) |
| `SessionItem` — eksport + kosz, folder projektu przy dacie (`project`, domyślnie ukryty); pasek sesji z polem „Szukaj sesji (Ctrl+K)” | [lLLM-v3-component-sessionitem.png](design/lLLM-v3-component-sessionitem.png) |
| `ToolCallCard · zgoda na edycję (diff)` — podgląd zmian `write_file`/`edit_file` (blok `diff` w `tool-pending`) | [lLLM-v3-component-toolcallcard-diff.png](design/lLLM-v3-component-toolcallcard-diff.png) |
| `MessageBubble/assistant · wersje` — „‹ 2/3 ›” pod ostatnią odpowiedzią (`versions`, domyślnie ukryty) | [lLLM-v3-component-message-versions.png](design/lLLM-v3-component-message-versions.png) |
| `MessageBubble/assistant · źródła` — wiersz „Źródła” z chipami domen nad akcjami (`sources`, domyślnie ukryty; strony przeczytane przez `fetch_url`, inaczej wyniki wyszukiwania) | [lLLM-v3-component-message-sources.png](design/lLLM-v3-component-message-sources.png) |
| `ConnStatus · stany modelu` — pasek tytułu: „połączono” / „model nie jest załadowany” / „model niedostępny na serwerze” (kropka `$warning`, szczegóły w podpowiedzi) | [lLLM-v3-component-connstatus.png](design/lLLM-v3-component-connstatus.png) |
| `MessageBubble/assistant · zmiany plików` — „Cofnij zmiany plików (n)” (`undo-files`, domyślnie ukryty); karta zgody z „Zezwól zawsze”; zakładka `Karta · Uprawnienia` w `Settings v3 · pozostałe zakładki` | [lLLM-v3-component-message-checkpoint.png](design/lLLM-v3-component-message-checkpoint.png) |
| `MessageBubble/assistant · ucięta` — notatka o limicie z „Kontynuuj” | [lLLM-v3-component-message-cutoff.png](design/lLLM-v3-component-message-cutoff.png) |
| `ErrorBanner` — opcjonalne „Zamknij” (`dismiss`, np. problem przy starcie) | [lLLM-v3-component-errorbanner.png](design/lLLM-v3-component-errorbanner.png) |

### Logo

| Element | Plik |
|---|---|
| `Ikona aplikacji` — jasny dymek z „l” i niebieskim kursorem na ciemnym, zaokrąglonym kwadracie z obwódką `accent`; źródło ikon (`npx tauri icon docs/design/lLLM-logo.png` w `src-tauri/`, zostają tylko `icon.ico` i `icon.png`), favicona i znaku w pasku tytułu (`frontend/public/logo.svg`) | [lLLM-logo.png](design/lLLM-logo.png) |

Reguły:
- Kolory wyłącznie z tokenów .pen (`bg-*`, `text-*`, `accent`, `accent-solid`, `success`, `warning*`, `error*`) odwzorowanych 1:1 jako CSS variables dla obu motywów; tekst musi spełniać kontrast WCAG AA.
- Zmiana UI odbiegająca od makiety = najpierw zmiana w .pen (nowy eksport PNG), potem kod. Makieta zastąpiona nowszą jest usuwana z .pen (historia zostaje w git), a nie przenoszona do archiwum.

## Plan budowy

### Faza 0 — Szkielet projektu

- [ ] **0.1** Inicjalizacja w `D:\Pulpit\lLLM`: `cargo create` (Tauri v2, Rust) + `ng new` (Angular standalone, signals, bez NgRx)
- [ ] **0.2** Połączenie dev workflow: `cargo tauri dev` podpinany do dev servera Angulara; weryfikacja pustego okna
- [ ] **0.3** Struktura katalogów: `src-tauri/` (Rust) + `src/` (Angular), wspólne typy TS/Rust (serde ↔ TS interface)

### Faza 1 — Warstwa Rust (backend)

- [ ] **1.1 Konfiguracja** — `config.json` **w katalogu instalacji programu** (obok binarki, `resource_dir()`), nie w `%APPDATA%`: endpoint URL, API key, nazwa modelu, parametry samplingu (temperature, top_p, max_tokens), system prompt, motyw; Tauri commands `get_config` / `set_config`; bazowa plik generowany przy pierwszym starcie (fallback, jeśli brak)
- [ ] **1.2 Silnik chatu + streaming SSE** — `reqwest` + `tokio`: `POST /chat/completions` ze `stream:true`, parsowanie SSE token po tokenie, **cancel token** (stop), emit zdarzeń do frontendu
- [ ] **1.3 Lista modeli + ręczny wybór** — `GET /v1/models` + możliwość ręcznego wpisania nazwy (TabbyAPI nie zawsze zwraca pełną listę); walidacja
- [ ] **1.4 Historia konwersacji (SQLite)** — `tauri-plugin-sql`: tabele `sessions`, `messages`; commands CRUD (stworz/pobierz/usuń sesję, zapis wiadomości)
- [ ] **1.5 Tool calling / agent mode** — peta agenta: parsowanie `tool_calls` z SSE, **lokalne narzędzia**: `execute_command` (z potwierdzeniem), `read_file`, `write_file`, `list_dir`; zwracanie wyników do modelu; limit iteracji

### Faza 2 — Frontend (Angular)

- [ ] **2.1 Layout** — sidebar z listą sesji, panel czatu, panel ustawień; routing
- [ ] **2.2 Komponent czatu + streaming** — lista wiadomości, streaming live, przycisk **Stop**, render **Markdown** z podświetlaniem składni + przycisk kopiowania kodu
- [ ] **2.3 UI narzędzi** — karty zapytań o zgodę na wykonanie narzędzia (allow/deny), podgląd wyników narzędzi
- [ ] **2.4 Ustawienia + motyw** — ekran endpoint/key/model/parametry; **ciemny+jasny motyw** z przełącznikiem (CSS variables)

### Faza 3 — Pakietowanie i weryfikacja

- [ ] **3.1 Konfiguracja instalatora NSIS** — ikona, metadane, `tauri.conf.json`: `targets: ["nsis"]`, `nsis.installMode: "currentUser"`, języki PL/EN
- [ ] **3.2 Build + test instalatora** — `npm run tauri build` → `-setup.exe` (NSIS); instalacja bez admina i test: połączenie z TabbyAPI, czat, streaming, agent mode (tool calling)
- [ ] **3.3 Testy końcowe** — pełen suite: `cargo test` + `ng test` zielone; pokrycie: SSE, config, historia, narzędzia, komponenty czatu/ustawień

### Faza 4 — Wdrożenie makiet v2 (kolejność)

Każdy krok to pionowy plasterek (backend + testy + UI) zakończony zielonym `cargo test` i `ng test`.

- [x] **4.1 Miejsce zapisu** — instalator NSIS per-user zamiast MSI; weryfikacja: build + instalacja bez admina + start
- [x] **4.2 Typy generowane z Rusta** — `ts-rs` dla struktur w `ipc.rs`/`config.rs`/`db.rs` → `types.ts` generowany, rozjazd nazw = błąd kompilacji
- [x] **4.3 Zatrzymaj** — `cancel_chat(sessionId)` + token anulowania per sesja, częściowa odpowiedź zapisana; `Composer` w stanie `streaming`, Esc
- [x] **4.4 Połączenie i ustawienia** — `test_connection`, status w pasku, karta „Brak połączenia” (401 → klucz API), `max_tokens`, prompt systemowy, odśwież listę modeli
- [x] **4.5 Szkielet UI v2** — pasek z nawigacją, `_tokens.scss` (oba motywy), `shared/ui/`, przeniesienie `chat.model.ts` do `features/chat/`
- [x] **4.6 Rozumowanie** — `reasoning_content` / `<think>` → `chat/reasoning`, `ReasoningBlock`, nie wraca do historii modelu
- [x] **4.7 Agent na żywo** — streaming w trybie agenta, zdarzenie `agent/tool`, `ToolCallCard` (done/error), „krok n/8”
- [x] **4.8 Zgoda + piaskownica** — lista katalogów dozwolonych, `agent/approval` ↔ `resolve_tool_call`, `ToolCallCard` (pending)
- [x] **4.9 Widok MCP** — `McpComponent` wg `MCP v2` (lista, statusy, modal dodaj/edytuj)
- [x] **4.10 Narzędzia MCP w agencie** — klient MCP dla serwerów **stdio** (pula połączeń, zawsze ze zgodą); SSE w trybie agenta ⏳ (zgłaszane jako ostrzeżenie w czacie)
- [x] **4.11 Domknięcie** — CSP (zweryfikowane w zainstalowanej aplikacji), przegląd jasnego motywu, build NSIS + instalacja testowa; ⏳ test ręczny z TabbyAPI (lista poniżej)

### Faza 5 — Rozwój po MVP (2026-12)

- [x] **5.1 Poprawki** — `read_file` tnie po znakach i czyta najwyżej `4·max+4` bajtów (wcześniej panika na polskim tekście); `Db::open_or_recover` (uszkodzona baza → `*.corrupt-<ms>` + nowa, brak dostępu → baza w pamięci, baner w UI); `panic = "unwind"`; identyfikator `com.lllm.desktop`
- [x] **5.2 Nawigacja** — skróty Ctrl+N / Ctrl+, / Ctrl+K; szukanie sesji po tytule (bez polskich znaków) i treści (`search_sessions`); zmiana nazwy sesji (dwuklik / F2)
- [x] **5.3 Załączniki** — spinacz, przeciąganie, wklejanie obrazów; obrazy (PNG/JPEG/WebP/GIF) idą do modelu jako `image_url` (vision), PDF/DOCX/PPTX/XLSX/XLS/ODS i pliki tekstowe jako tekst (`<file name="…">`, limit 200 000 znaków); tabela `attachments`, miniatury w historii
- [x] **5.4 Kontekst i statystyki** — `stream_options.include_usage`; pod odpowiedzią „n tokenów · x tok/s · 1. token po y s”; miernik kontekstu w kompozytorze; limit z `/models` (vLLM, TabbyAPI, llama.cpp, LM Studio) lub z ustawień; najstarsze tury pomijane, gdy rozmowa się nie mieści (komunikat w czacie); odpowiedź ucięta przez `max_tokens` (`finish_reason: "length"`) ma ostrzeżenie z odnośnikiem do ustawień, domyślne `max_tokens` = 0 (bez limitu — modele z rozumowaniem potrafią zużyć tysiące tokenów przed odpowiedzią)
- [x] **5.5 Ponów / edytuj** — „Ponów” pod ostatnią odpowiedzią, edycja wiadomości użytkownika (`rewind_session` + `regenerate`)
- [x] **5.6 Rozumowanie** — samotny `</think>` (szablon otworzył tag w prompcie) przenosi początek odpowiedzi do rozumowania
- [x] **5.7 Agent** — limit kroków w ustawieniach (1–50); nowe narzędzia `search_files`, `write_file`, `edit_file`, `run_command` (cmd /C, 120 s, ubijane całe drzewo procesów); „zawsze w tej sesji” zawężone do katalogu (pliki) lub identycznego polecenia
- [x] **5.8 MCP** — `env` i `cwd` dla stdio (wartości maskowane w podglądzie JSON); transport **HTTP (Streamable HTTP)** w agencie i w teście połączenia; SSE oznaczony jako starszy; od 1.3.0 starszy transport HTTP+SSE działa też w agencie
- [x] **5.9 Reszta** — automatyczny tytuł sesji po pierwszej wymianie (`session/title`, wyłączalny); eksport sesji do Markdown (Pobrane + pokazanie w Eksploratorze); klucz API w Menedżerze poświadczeń Windows (migracja z `config.json`); logi w `logs/lLLM.log` obok konfiguracji (tylko zdarzenia i błędy, bez treści rozmów)
- [x] **5.10 Po fazie 5** — Zatrzymaj przerywa `run_command`; „Kontynuuj” po ucięciu przez `max_tokens` (`continue_reply`, dopisuje do tej samej wiadomości); podgląd diffu w karcie zgody na `write_file`/`edit_file` (`approval::change_preview`, crate `similar`)
- [x] **5.11 Projekty** — sesja przypięta do folderu (`sessions.project_dir`, natywny wybór folderu `pick_folder`): agent czyta w nim bez pytania, ścieżki względne i polecenia startują w nim (`project::resolve_args`), `AGENTS.md`/`CLAUDE.md` z folderu dołączane do promptu systemowego; chip „Projekt” w kompozytorze, nazwa folderu w liście sesji, nowa sesja dziedziczy projekt
- [x] **5.12 Wydajność i niezawodność** — Markdown każdej wiadomości renderowany raz (wcześniej ~44× na wiadomość podczas strumieniowania, z podmianą `innerHTML`), fragmenty strumienia łączone (backend co 25 ms, UI co ~33 ms); mutexy odporne na panikę (`lock_ok`); SQLite `synchronous=NORMAL` + `busy_timeout` + `foreign_keys` + indeks sesji, ściśle rosnące znaczniki czasu (naprawia losową kolejność sesji); `connect_timeout` 10 s (martwy host: 21 s → 10 s) i TCP keepalive; cache `tools/list` MCP
- [x] **5.13 Bezpieczeństwo agenta** — punkty przywracania: przed `write_file`/`edit_file` kopia pliku w bazie (`checkpoints`, `checkpoint_files`; >20 MB bez kopii = brak zmiany), „Cofnij zmiany plików (n)” pod odpowiedzią przywraca pliki i usuwa utworzone; trwałe reguły uprawnień (Ustawienia → Uprawnienia: Zezwalaj/Blokuj, narzędzie z `*`, wzorzec polecenia lub ścieżki z `*`/`**`; „Blokuj” wygrywa), „Zezwól zawsze” w karcie zgody zapisuje wąską regułę
- [x] **5.14 Wersje odpowiedzi** — „Ponów” odkłada bieżącą odpowiedź (z wymianą narzędzi) do `reply_versions`, „‹ i/n ›” podmienia ją w historii; edycja pytania usuwa jego wersje
- [x] **5.15 Model na serwerze** — TabbyAPI: `/v1/model`, `/v1/model/list`, `/v1/model/load|unload` (klucz administratora w Menedżerze poświadczeń, osobny wpis), `/v1/token/encode` dla licznika tokenów wpisywanej wiadomości; parametry Min P / Repetition penalty / Seed wysyłane tylko, gdy ustawione (`ChatCompletionRequest::with_sampling`). Makieta: [lLLM-v18-model-panel-profiles.png](design/lLLM-v18-model-panel-profiles.png)
- [x] **5.16 Wyszukiwanie w sieci** — `web.rs`: `web_search` (DuckDuckGo albo własny SearXNG) i `fetch_url` (strona jako tekst; adresy z sieci lokalnej blokowane na każdym przekierowaniu); chip „Internet” w kompozytorze + przełącznik i adres SearXNG w Ustawienia → Agent (domyślnie wyłączone); model dostaje w system prompcie informację o dostępie do sieci i dzisiejszą datę; narzędzia sieciowe bez pytania (reguły nadal działają), sam internet bez trybu agenta = tylko narzędzia sieciowe; pod odpowiedzią wiersz „Źródła” (strony przeczytane przez `fetch_url`, inaczej pierwsze wyniki wyszukiwania), linki otwierają się w przeglądarce (`open_url`, tylko http(s))
- [x] **5.17 Kolejka i sterowanie** — Enter w trakcie odpowiedzi dodaje wiadomość do kolejki (wysyłana po odpowiedzi jako jedna wiadomość; po „Zatrzymaj” / błędzie wraca do pola), Ctrl+Enter „wyślij teraz”: w trybie agenta trafia do trwającej pracy przy następnym kroku (`steer_chat`, `agent/steered`), w zwykłym czacie przerywa odpowiedź i wysyła od razu
- [x] **5.18 Aktualizacje** — `tauri-plugin-updater` z własnego serwera (Ustawienia → Aktualizacje: adres folderu z `latest.json` albo samego pliku, sprawdzanie przy starcie, „Sprawdź teraz”, instalacja z paskiem postępu i restartem); instalator podpisany kluczem `%USERPROFILE%\.tauri\lllm-updater.key` (poza repo — bez niego aktualizacji nie da się wydać), klucz publiczny w `tauri.conf.json`. po restarcie okno „Co nowego” z opisem wersji (raz). Wydanie: podnieś `version` w `tauri.conf.json`, dopisz sekcję `## <wersja>` w `CHANGELOG.md`, `npm run installer -- --base <adres folderu na serwerze>`, skopiuj instalator i `latest.json` z `src-tauri/target/release/bundle/nsis/` na serwer
- [x] **5.19 Pamięć** — `memory.rs`: notatki jako pliki Markdown w `memory/` obok konfiguracji; narzędzie `remember` (model zapisuje, gdy użytkownik prosi; ten sam tytuł nadpisuje wpis, bez pytania o zgodę); zapisana pamięć trafia do system promptu każdej rozmowy (najnowsze wpisy, limit 6000 znaków); widok „Pamięć” w pasku tytułu (lista, edycja, nowy wpis, usuwanie z potwierdzeniem, otwórz folder, przełącznik „Używaj w rozmowach”, domyślnie włączony — czat idzie wtedy przez `chat_agent`)
- [x] **5.20 Narzędzia lokalnych modeli** — `toolcall.rs`: wywołania pisane tekstem (`<tool_call>`, Qwen3-Coder `<function=…>`, `[TOOL_CALLS]`, sam obiekt JSON — tylko znane narzędzia) zamieniane na prawdziwe wywołania; naprawa prawie-JSON argumentów (przecinki, apostrofy, `True`/`None`, klucze bez cudzysłowów, ucięty koniec, podwójne kodowanie) i zapis poprawionych w historii; nieznane narzędzie → lista dostępnych; pusta odpowiedź ponawiana raz; UI ukrywa tekst wywołań w strumieniu
- [x] **5.21 Kompaktowanie** — `compact.rs` + `session_summaries`: przy 80% budżetu kontekstu (`auto_compact`, domyślnie wł.) model streszcza najstarsze całe tury (nowsze w ~30% budżetu zostają dosłownie), streszczenie idzie w system prompcie, wiadomości zostają w bazie i w UI; nieudane streszczenie → dawne pomijanie najstarszych tur; „Kompaktuj” przy liczniku kontekstu; separator „Starsza część rozmowy jest streszczona dla modelu” z podglądem; przewinięcie/edycja przed punktem streszczenia je usuwa
- [x] **5.22 Pokaż zmiany** — `diff.rs` + `checkpoint_changes`: pod odpowiedzią agenta lista plików z checkpointu (status, +/− linii) i diff kopii sprzed odpowiedzi względem dysku; wspólny `DiffView` (także w karcie zgody)
- [x] **5.23 Profile połączeń i ostatnie modele** — zapisane połączenia (URL, klucz API w Menedżerze poświadczeń, model) zamiast presetów dostawców; lista modeli z serwera + ostatnio używanych (do 8, usuwalne); okno pamięta rozmiar i pozycję (`tauri-plugin-window-state`); pasek tytułu v4
- [x] **5.24 Rozgałęzienie, model i tryb per sesja** — `fork_session` (wiadomości do odpowiedzi włącznie, załączniki, streszczenie, projekt, model, tryb; bez checkpointów), `sessions.model` (zapisywany przy wysyłce, otwarcie sesji przełącza model), `sessions.agent` (chip „Agent”; `NULL` = domyślny z ustawień); zgoda w sesji z wyborem zakresu (to polecenie / ten folder / całe narzędzie); limit kroków agenta 0 = bez limitu (domyślnie)
- [x] **5.25 @plik i prompty pod /** — `project::list_files`/`mentioned_files` + komenda `project_files`; `@ścieżka` z projektu dołączana do wiadomości jako załącznik (tylko pliki w folderze projektu, bez duplikatów); `AppSettings.prompts` (`PromptTemplate`, przykłady domyślne), zakładka Ustawienia → Prompty; lista podpowiedzi nad kompozytorem (`features/chat/suggest.ts`); opcjonalny klucz administratora TabbyAPI w Ustawieniach → Połączenie
- [x] **5.26 Myślenie, logo, porządki** — `AppSettings.reasoning_effort` (`""` = nic nie wysyłane, `none` → `chat_template_kwargs.enable_thinking=false`, `low`/`medium`/`high` → `reasoning_effort`), chip „Myślenie” w kompozytorze; nowe logo (pencil → ikony Tauri, favicon, znak w pasku tytułu); usunięte puste foldery, stary generator ikony, ikony mobilne/macOS i archiwum makiet; .pen pogrupowany na strony
- [x] **5.27 Wersja 0.4.1** — „Wyślij”/„Zatrzymaj” jako ikony (pasek kompozytora mieści chipy); własne listy poziomów „Myślenie” per wzorzec modelu (`ModelEfforts`, zakładka Ustawienia → Myślenie, wysyłany tylko poziom z listy modelu); „Co nowego” w każdej chwili (`release_history` z wbudowanego CHANGELOG.md); ponawianie połączenia po jego utracie (co `reconnect_interval_ms`, przez `reconnect_max_s`; Ustawienia → Interfejs); „Sprawdź teraz” zapisuje po cichu tylko adres serwera
- [x] **5.28 Kompozytor i „Co nowego” (0.4.2)** — pasek kompozytora przeprojektowany: tryby po lewej, miernik kontekstu (krótkie liczby `shortTokens`, dokładne w `aria-valuetext`/dymku) z ikoną „Kompaktuj” i „Wyślij” po prawej, komunikat kompaktowania w osobnej linii z ×, podpowiedź Enter tylko w placeholderze, w wąskim oknie Agent/Internet jako ikony; select „Myślenie” szeroki jak wybrany poziom (`field-sizing`). Aktualizacje: ramka „Co nowego w x.y.z” z opisem zainstalowanej wersji w miejscu opisu aktualizacji, „Wszystkie wersje…” w szerokim oknie (`WhatsNewDialog` `wide`)
- [x] **5.29 Poprawki 0.4.3** — okno „Co nowego”: stały tytuł i „OK”, przewija się treść, wyróżnione wersje (`::ng-deep` dla Markdownu); chip „Myślenie” z własnym menu (`menuitemradio`, strzałki/Esc) zamiast natywnego selecta; miernik kontekstu jako pierścień; lista narzędzi reguły jako własne combo (bez `datalist`), `scrollbar-gutter` na liście reguł; ponawianie połączenia w Ustawieniach → Połączenie (jeden wiersz)
- [x] **5.30 Czat w tle (0.4.4)** — `ChatReuseStrategy` zachowuje widok czatu przy przejściu do Ustawień/Pamięci/MCP (odpowiedź w toku nie znika); Esc zatrzymuje odpowiedź tylko przy widocznym czacie
- [x] **6.1 Narzędzia git (0.5.0)** — `git.rs`: `git_status`/`git_diff`/`git_log` (bez pytania w dozwolonych folderach/projekcie), `git_commit` (zawsze zgoda, opis commita w karcie, zakres sesji = repozytorium); reguły i ścieżki względne projektu obejmują narzędzia git; prompt systemowy je wymienia
- [x] **6.2 Inspektor zapytań (0.5.0)** — `inspect.rs` (`RequestLog` w `AppState`: ostatnie 50 zapytań, tylko w pamięci; treść jak wysłana, obrazy skrócone; status, liczniki, finish_reason, odpowiedź), zapis w `run_stream` (czat, agent z krokiem), streszczeniu i tytule; komenda `request_log`; `RequestInspectorComponent` + „Zapytanie” pod odpowiedzią (odświeżanie co 1 s, dopóki coś trwa; Esc zamyka tylko okno)
- [x] **6.3 Procesy w tle (0.5.0)** — `procs.rs`: `ProcessPool` w `AppState` (do 8 naraz, wyjście stdout+stderr w pamięci — ostatnie 2000 linii; procesy należą do sesji, zatrzymywane przy usunięciu sesji i zamknięciu aplikacji); narzędzia `start_process` (zawsze zgoda jak `run_command`, reguły i zakres sesji po linii polecenia, `cwd` projektu; czeka do 30 s na pierwsze wyjście), `process_output`, `stop_process`, `list_processes` (bez pytania); prompt systemowy je wymienia; UI: chip „Procesy n” w kompozytorze (`ProcessesMenuComponent`, komendy `session_processes`/`stop_process`; lista odświeżana po `start_process`/`stop_process` i co 2 s przy otwartym panelu), „Zatrzymaj”
- [x] **6.4 Plan agenta (0.5.0)** — `plan.rs`: narzędzie `update_plan` (lista kroków: pending / in_progress / done, tolerancja nazw pól i stanów, najwyżej 30 kroków; bez pytania; tylko w trybie agenta), prompt systemowy każe zaczynać od planu przy zadaniach z kilkoma krokami; bez nowej tabeli — UI czyta ostatnie `update_plan` od ostatniej wiadomości użytkownika (`features/chat/plan.ts`, także na żywo); `PlanPanelComponent` nad kompozytorem (postęp „n z m”, pasek, kroki; zwinięty: „Teraz: …”); wywołania `update_plan` nie mają osobnych kart w rozmowie
- [x] **7.1 Cache serwera (0.6.0)** — prompt systemowy bez zegara (tylko data, `tools::format_local_date`), więc nie zmienia się przez cały dzień i serwer może użyć przetworzonego początku rozmowy; dokładna godzina przez `get_local_time`
- [x] **7.2 Powiadomienia systemowe (0.6.0)** — `notify.rs` (`tauri-plugin-notification`): gdy okno nie ma fokusu i `settings.notifications` (domyślnie wł.) — „Odpowiedź gotowa” (tytuł sesji · pierwsza linia odpowiedzi) z `emit_done` i „Agent czeka na zgodę” (tytuł sesji · powód) przy karcie zgody; mruga też przycisk na pasku zadań; przełącznik w Ustawienia → Interfejs
- [x] **7.3 Wyszukiwanie w treści rozmów (0.6.0)** — `search.rs`: dopasowanie bez wielkości liter i polskich znaków (zamiast SQLite `lower()`, które zna tylko ASCII), `SearchHit` = najnowsza pasująca wiadomość (treść albo nazwa pliku) z fragmentem i liczbą pasujących wiadomości; pasek sesji pokazuje fragment z `<mark>` i „n wiadomości”; kliknięcie ustawia `AppState.focusMessage`, czat przewija do tej wiadomości i wyróżnia ją na 3 s (`.msg.found`, `styles/_search.scss`)
- [ ] **5.25 Do zrobienia** — `@plik` / prompty pod `/`, podgląd artefaktów, szybkie pytanie skrótem, Ctrl+F, RAG, porównanie modeli, szablony promptów systemowych, model / tryb agenta per sesja

### Wersja 1.0.0 — analiza: rozmowa A zleca zadanie rozmowie B (tylko analiza, bez kodu)

Prośba: sesja A otwiera sesję B z danym tematem, B pracuje sama, a jej wynik wraca do A — jak podagenci w Claude Desktop / Claude Code. **Wniosek: da się to zrobić na obecnej architekturze, bez nowych zależności.** ✅ Zrobione w 1.0.0 (użytkownik poprosił o to od razu): `delegate.rs`, `run_subtask`, makieta `Czat v18`. Bez parametru `model` (B używa modelu A) i bez ręcznego „Zleć podzadanie” — do rozważenia później.

**Co już jest i się przyda**
- `agent::run_agent` to czysta pętla (`turn`, `approve`, `steer`, `on_event` jako domknięcia) — da się ją uruchomić drugi raz, dla sesji B, z wnętrza narzędzia sesji A; testy jak dziś, na skryptowanych turach.
- Sesje w bazie (`create_session`, `fork_session`), tryb tylko do odczytu (`readonly.rs`), osobny `CancelToken` i skrzynka sterowania (`steer.rs`) na sesję, zdarzenia z `sessionId` — UI pokazuje strumień B, gdy B jest otwarta.
- Sesje obok siebie (11): B można oglądać na żywo w panelu obok A („Otwórz obok”).

**Projekt**
1. Narzędzie `delegate_task` `{ task, title?, model?, write?: bool }` — w `AgentTools` tylko w trybie agenta. **Głębokość 1**: sesja B nie dostaje tego narzędzia (żadnych pętli delegacji).
2. `delegate.rs`: tworzy sesję B (nowe kolumny `sessions.parent_id`, `parent_call_id`), zapisuje zadanie jako pierwszą wiadomość B, dziedziczy projekt i asystenta A, model A albo wskazany. Uruchamia `run_agent` dla B i czeka (wywołanie narzędzia w A jest synchroniczne, więc A i B nie rywalizują o serwer). Wynik dla A: ostatnia odpowiedź B przycięta do limitu (np. 8000 znaków) + tytuł i id sesji B. Historia B zostaje w bazie i na liście.
3. Kontekst: B zaczyna od czystego kontekstu (prompt systemowy + projekt + zadanie) — na tym polega zysk: A nie wypełnia swojego okna plikami czytanymi przez B.
4. Bezpieczeństwo: B domyślnie **tylko do odczytu** (`readonly::allows`). `write: true` wymaga zgody użytkownika na samo `delegate_task` (karta zgody pokazuje treść zadania), a potem zwykłych zgód w B. Reguły i zakresy zgód działają jak dziś.
5. Zgody w tle: gdy B czeka na zgodę, w A pojawia się karta „Podzadanie czeka na Twoją zgodę” z „Otwórz obok”, plus powiadomienie systemowe (`notify.rs`).
6. Przerwanie: „Zatrzymaj” w A przerywa też B (token B połączony z tokenem A); „Zatrzymaj” w B kończy tylko B — A dostaje „podzadanie przerwane” i decyduje dalej. Własny limit kroków B (np. 30).
7. UI (makieta przed kodem): karta narzędzia w A „Podzadanie: <tytuł>” z postępem (krok n, ostatnie narzędzie B), „Otwórz obok”, zwinięty wynik; w liście sesji B pod A (wcięcie i ikona), opcjonalnie ukrywane.

**Ryzyka**
- **Cache serwera**: TabbyAPI / llama.cpp zwykle trzymają jeden przetworzony prefiks. Po powrocie z B serwer przelicza całą historię A — przy 262 k kontekstu to może być długie. Złagodzenie: B na innym slocie, jeśli serwer je ma (llama.cpp `--parallel`), krótkie zadania, kompaktowanie A.
- Małe modele lokalne słabo decydują, kiedy delegować — potrzebny precyzyjny opis narzędzia i zdanie w prompcie systemowym; najlepiej też ręczny start („Zleć podzadanie” w menu odpowiedzi).
- Równoległe podzadania (kilka B naraz) dopiero, gdy serwer ma sloty; na start sekwencyjnie.
- Rozmowa w obie strony (B pyta A) poza zakresem; użytkownik może sterować B z panelu (Ctrl+Enter).

**Szacunek**: backend ~2–3 dni (`delegate.rs`, migracja, testy na skryptowanych turach i wiremock), UI ~2 dni (makieta, karta, lista), razem ok. tygodnia z dokumentacją.

### Wersja 1.3.0 — sterowanie komputerem (2026-12, w toku)

Prośba użytkownika: agent steruje komputerem i innymi programami jak „computer use” w Claude Desktop — **tylko za zgodą użytkownika i domyślnie wyłączone**. **Bez makiet w .pen** (pen.dev ma limit planu — decyzja użytkownika 2026-12-09): UI składam z istniejących wzorców (chip w `.mode-group` jak „Internet”, karta zgody `ToolCallCard`, przełącznik w Ustawieniach → Agent); do sprawdzenia w .pen, gdy dostęp wróci — patrz „Na później”.

**Projekt**
- Ustawienie `computer_use` (domyślnie **wyłączone**; chip „Komputer” w kompozytorze i przełącznik w Ustawieniach → Agent) oraz `computer_blocked_apps` (programy, których agent nie dotknie; domyślnie menedżery haseł). Sam lLLM jest zablokowany zawsze — agent nie może klikać własnych kart zgody.
- `desktop.rs` (logika, testy) + `desktop_win.rs` (Win32 przez crate `windows`, bez nowych zależności): `list_windows`, `focus_window {window}` (wybiera **program sterowany** w tym przebiegu), `screenshot` (okno sterowanego programu przez `PrintWindow`, pomniejszone do `SHOT_SIDE`; bez wybranego okna — cały ekran główny), `ui_elements` (drzewo UI Automation: ponumerowane przyciski i pola z nazwami — dla modeli bez obrazu i dla pewniejszych kliknięć), `click {x,y | element, button?, double?}`, `type_text {text}`, `press_keys {keys: "ctrl+s"}`, `scroll {x,y, amount}`. Współrzędne są w pikselach ostatniego zrzutu sterowanego okna i muszą mieścić się w nim (`to_screen`); przed każdą akcją okno wraca na wierzch, a gdy jego program jest zablokowany albo okna już nie ma — odmowa z powodem dla modelu.
- Zgody: **każde** narzędzie pulpitu pyta (`approval::decide`), także zrzut. „W tej sesji” = jeden program (`grant_scope` → `desktop@<program.exe>`), nigdy cały pulpit; reguły „zawsze” nie obejmują narzędzi pulpitu. Nie ma ich w trybie tylko do odczytu ani w podzadaniach.
- Obraz w wyniku narzędzia: wiadomość `tool` w API OpenAI przyjmuje tylko tekst (TabbyAPI/LM Studio odrzucają obraz), więc `ToolOutcome.image` idzie do modelu jako osobna wiadomość `user` z obrazem zaraz po wynikach narzędzi tego kroku — tylko w bieżącym przebiegu (`run_agent`), nie w bazie; starsze zrzuty w tym przebiegu są zastępowane tekstem, żeby nie zjadały kontekstu.
- Przerwanie: „Zatrzymaj”/Esc jak dziś (każda akcja to jedno wywołanie, przerwa jest między akcjami).

**Kolejność**: (1) ustawienia + `desktop.rs` (czyste funkcje) + zgody + obraz w wyniku narzędzia → (2) Win32: okna, zrzut, mysz, klawiatura → (3) UI Automation → (4) UI: chip, ustawienia, karta zgody z nazwą programu, tłumaczenia, README/CHANGELOG → (5) test ręczny z modelem z obrazem (Qwen2.5-VL / Qwen3-VL / UI-TARS).

**Ryzyka**
- Model musi widzieć obrazy i umieć wskazać miejsce; zwykły model tekstowy działa tylko przez `ui_elements`. Qwen3-VL podaje współrzędne w skali 0–1000, nie w pikselach — jeśli test pokaże chybione kliknięcia, dodać ustawienie skali współrzędnych.
- `SetForegroundWindow` z procesu w tle bywa blokowane przez Windows (ochrona przed kradzieżą fokusu) — obejście: wciśnięcie Alt przez `SendInput` przed przełączeniem.
- Programy uruchomione jako administrator nie przyjmują wejścia z procesu bez uprawnień (UIPI) — odmowa z czytelnym komunikatem.

### Utrzymanie kodu — analiza techniczna (2026-12, plan)

Cel: żeby aplikację dało się łatwo rozwijać i utrzymywać po 1.0.0. Kolejność wg stosunku zysku do kosztu.

**P1 — szybkie, zrobione przed 1.0.0**
- [x] **TypeScript `strict` + `strictTemplates`** — kod już spełniał (0 błędów); teraz kompilator pilnuje `null`/`undefined` i typów w szablonach.
- [x] **Jednolite formatowanie** — `src-tauri/rustfmt.toml` (`max_width = 120`, `use_small_heuristics = "Max"`), Prettier w `frontend/` (`endOfLine: auto`, bo `core.autocrlf` daje CRLF); jeden commit tylko z formatowaniem, wpisany do `.git-blame-ignore-revs`. `npm run format` formatuje całość.
- [x] **Clippy bez ostrzeżeń** (`-D warnings`, z testami); wyjątki tylko z `#[allow]` i powodem.
- [x] **`npm run check`** — jedna komenda przed commitem/wydaniem: `cargo fmt --check`, clippy, `cargo test`, `prettier --check`, `tsc` na specach, `ng test`, `ng build`, testy skryptów. Bez CI na GitHubie — uruchamiane lokalnie.

**P2 — refaktoryzacje (każda osobno, testy zielone przed i po)**
1. **`ChatComponent` (~2000 linii ts+html)** — wydzielić `ReplyStream` (serwis na panel: zdarzenia strumienia, bufor, oczekiwanie, podzadania), `ComposerComponent` (pole, chipy, załączniki, podpowiedzi, kolejka) i `MessageFeedComponent` (wiadomości, karty narzędzi, akcje). Dziś każda zmiana kompozytora dotyka tego samego pliku co strumień.
2. **`commands/chat.rs`** — podział na `chat/stream.rs`, `chat/agent.rs`, `chat/subtask.rs`, `chat/history.rs`; trait `AgentHost` (emit, zgody, baza) zamiast `AppHandle`, żeby `run_session_agent` testować bez Tauri.
3. **Błędy** — `db.rs` na `db/*.rs` (sesje, wiadomości, załączniki, checkpointy, wyszukiwanie); `AppError` (enum, `thiserror`) z `From<rusqlite::Error>` zamiast 69× `RusqliteError(e.to_string())` i 50× `map_err(|e| e.0)`; komendy zwracają `Result<_, AppError>` serializowany do tekstu.
4. **Kontrakt IPC** — 72 komendy w `generate_handler!`, 71 wrapperów w `tauri.service.ts`, nazwy zdarzeń kopiowane ręcznie. Tanio: test porównujący listę komend z `lib.rs` z wrapperami i `ipc::events` z `EVENTS`; docelowo `tauri-specta` (generowane wrappery).
5. **`AppState` panelu** — `Proxy` z `PANE_KEYS` działa, ale nowe pole łatwo przypisać nie tam; jawny `PaneState` (sygnały panelu) + `AppState.focused()`, albo przynajmniej test pilnujący listy `PANE_KEYS`.
6. **Ustawienia** — sekcje jako osobne komponenty (dziś jeden szablon z `@switch`), każdy z własnym modelem i testem.

**P3 — później**
- **`platform.rs`** — 29 miejsc zależnych od Windows (`cmd /C`, `CREATE_NO_WINDOW`, `taskkill`, keyring `windows-native`, AUMID) za jednym modułem z `#[cfg]`; warunek portu na Linux/macOS.
- **Budżet stylów** ~6 kB dla dużych komponentów (dziś style uciekają do globalnych `styles/_*.scss`, bo 4 kB to za mało).
- **Dokumentacja** — `CLAUDE.md` jako mapa; szczegóły modułów w `//!` na górze plików `.rs` (bliżej kodu, mniej rozjazdów).
- **Test e2e (smoke)** — `tauri-driver` + WebDriver na zbudowanym exe z atrapą serwera (WireMock): start, wysłanie wiadomości, odpowiedź, zapis sesji.

**Proponowana kolejność**: P1 ✅ → 4 (wersja z testem) + 5 → 6 → 1 + 2 → 3 → P3 (`platform.rs` przed portem na inne systemy).

### Na później (pomysły użytkownika)

- ✅ **Łatwiejsza edycja zapisanych połączeń** i **potwierdzenie usunięcia połączenia** — zrobione (makieta Ustawienia v23, wersja 1.1.1).
- ⏳ **Makieta „Pobierz” w Aktualizacjach (1.2.1)** — kod jest gotowy, a makiety nie zaktualizowano, bo pen.dev osiągnął limit planu (2026-12-09). Do zrobienia, gdy pen.dev znów będzie dostępny: w `lLLM-design-pen-dev.pen` (strona „Ustawienia, MCP i Pamięć”, `Karta · Aktualizacje`) dodać `btn-ghost` „Pobierz” między „Sprawdź teraz” a „Zainstaluj i uruchom ponownie”, pasek z napisem „Pobieranie… instalacja dopiero po kliknięciu „Zainstaluj”” oraz stan po pobraniu: „Pobrano wersję x.y.z — zainstaluj, kiedy zechcesz.” bez „Pobierz”. Potem wyeksportować PNG `lLLM-v25-settings-updates-download.png` i dopisać wiersz w „Makiety (wiążące)”.
- ⏳ **Makiety sterowania komputerem (1.3.0) — zrobione „w ciemno”, do sprawdzenia** — pen.dev ma limit planu, więc UI powstało bez makiet, z istniejących wzorców (decyzja użytkownika 2026-12-09). Gdy pen.dev wróci: narysować w .pen chip „Komputer” w `.mode-group` kompozytora (strona „Czat”), kartę zgody narzędzia pulpitu z nazwą programu i zakresem „W tej sesji: ten program”, sekcję „Sterowanie komputerem” w `Karta · Agent` (przełącznik + lista zablokowanych programów); porównać z tym, co jest w aplikacji, poprawić kod tam, gdzie makieta wyjdzie lepiej, wyeksportować PNG i dopisać wiersze w „Makiety (wiążące)”.
- ⏳ **Makieta edytora JSON serwerów MCP (1.3.0) — zrobiona „w ciemno”, do sprawdzenia** — w `MCP v3 · serwery` widok „JSON” jest teraz edytorem (pole tekstowe w miejscu podglądu, pod nim pasek z komunikatem o błędzie lub wyniku, „Przywróć” i „Zapisz”). Narysować w .pen, porównać z aplikacją, wyeksportować PNG. Do tej samej makiety: przełącznik „Zaufany serwer” (kompaktowy, pod polem „Folder roboczy” albo „URL”).

### Lokalizacja — plan (2026-12, zrobione)

**Postęp**: ✅ (1) `core/i18n` (`I18nService`, pipe `| t`, `LANGUAGES`, pliki `src/i18n/en.json`/`pl.json`), `scripts/i18n.test.mjs`, `AppSettings.language` + „Język” w Ustawieniach → Interfejs (makieta v24), język startowy z `localStorage` `lllm.language` wczytany w `main.ts` przed startem, testy po polsku (`src/test-setup.ts`). ✅ (2) wszystkie teksty frontendu w plikach tłumaczeń (liczby, daty i liczba mnoga przez `Intl` w bieżącym języku; `core/plural.ts` usunięty); `scripts/i18n.test.mjs` pilnuje, żeby w szablonach i kodzie nie został tekst UI spoza plików (lista wyjątków `UNTRANSLATED`, teksty backendu porównywane w kodzie w `BACKEND_TEXTS`). ✅ (3) teksty backendu w `src-tauri/locales/<code>.json` (`i18n.rs`, makro `tr!`, język z tego samego ustawienia, „system” = język Windows przez `sys-locale`): powiadomienia, zasobnik, błędy, powody zgód, wyniki narzędzi, eksport, tytuły podzadań i gałęzi; **prompty dla modelu też idą za językiem interfejsu** (notka o środowisku, streszczenia, tytuły, opisy narzędzi podzadań/pamięci/planu/procesów — decyzja użytkownika); logi zostają po angielsku. Gałęzie poznajemy po kolumnie `sessions.forked` (starsze — raz, po polskim tytule), przerwane podzadanie po znaczniku ⏹ na początku wyniku — UI nie czyta już tekstów backendu. `scripts/i18n.test.mjs`: każdy klucz `tr!` istnieje, w kodzie Rusta poza modułami `#[cfg(test)]` nie został polski tekst (wyjątki `RUST_POLISH`). ✅ (4) angielski komplet (test: w `en.json` frontendu i backendu nie ma polskiego tekstu), `<html lang>` idzie za językiem (czytniki ekranu), README „Jak dodać tłumaczenie”, wpis w CHANGELOG 1.2.0. **Decyzja**: „Co nowego” i `CHANGELOG.md` zostają po polsku.

Cel (życzenie użytkownika): interfejs w wielu językach. Na start **polski + angielski**; język wybierany w Ustawieniach, domyślnie **język systemu**, a gdy aplikacja go nie zna — **angielski**. Dodanie kolejnego języka ma być łatwe: jeden plik z tłumaczeniami + jeden wpis na liście, bez zmian w kodzie.

**Ustawienie**
- `AppSettings.language`: `"system"` (domyślnie) albo kod języka (`"pl"`, `"en"`, …); Ustawienia → Interfejs → „Język” (select z nazwami języków w ich własnym języku: „Polski”, „English”; pierwsza pozycja „Systemowy (…)”). Zmiana działa od razu, bez restartu.
- Rozwiązywanie: `system` → język systemu (frontend `navigator.languages`, backend crate `sys-locale`) → pierwszy pasujący z dostępnych (najpierw pełny tag `pt-BR`, potem sam język `pt`) → `en`.

**Frontend (Angular)**
- Tłumaczenia w czasie działania (nie `@angular/localize`, który buduje osobną aplikację na każdy język i nie przełącza się bez przeładowania): pliki `frontend/src/i18n/<kod>.json` (płaskie klucze `"chat.send": "Wyślij"`, parametry `{name}`), ładowane leniwie; `I18nService` z sygnałem języka, `t(key, params)` i pipe `| t` (sygnały → zoneless odmalowuje się sam).
- Liczba mnoga przez `Intl.PluralRules` (klucze `.one/.few/.many/.other`) zamiast ręcznego `core/plural.ts`; daty, godziny i liczby przez `Intl` z bieżącym językiem (dziś `pl-PL` na sztywno w kilku miejscach).
- Teksty zaszyte dziś w szablonach i `*.ts` (placeholdery, `aria-label`, `data-tip`, komunikaty) przenoszone sekcja po sekcji; testy szukają elementów po rolach/tekstach, więc działają na polskim (`pl` jako język testów).

**Backend (Rust)**
- Te same pliki co frontend dla tekstów z Rusta, które widzi użytkownik (powiadomienia, menu zasobnika, komunikaty błędów i zgód, nazwy wątków „Podzadanie: …”, eksport Markdown): `src-tauri/locales/<kod>.json` wkompilowane `include_str!`, `i18n::t(key)` z językiem z ustawień.
- Teksty dla **modelu** (prompt systemowy, opisy narzędzi) zostają w jednym języku (angielski albo polski — do decyzji; modele lokalne zwykle najlepiej rozumieją angielski); prompt dostaje tylko informację, w jakim języku użytkownik używa aplikacji.

**Łatwe dodawanie języków**
- Nowy język = plik `<kod>.json` w obu miejscach + wpis `{ code, name }` w `i18n/languages.ts` (i lustrzanie w Ruście).
- `scripts/i18n.test.mjs` (`npm run test:scripts`): każdy plik ma wszystkie klucze z angielskiego (wzorzec), żadnych nadmiarowych, te same parametry `{…}` w każdym tłumaczeniu, każdy klucz użyty w kodzie istnieje. Brakujący klucz w działającej aplikacji → tekst angielski (nigdy pusty).
- Krótka instrukcja w README („Jak dodać tłumaczenie”).

**Kolejność**: (1) `I18nService` + `scripts/i18n.test.mjs` + ustawienie „Język” (makieta Ustawienia → Interfejs) → (2) przeniesienie tekstów frontendu sekcjami (czat, lista sesji, Ustawienia, okna) → (3) teksty backendu → (4) angielski komplet + README. CHANGELOG zostaje po polsku; „Co nowego” po angielsku — osobna decyzja (np. `CHANGELOG.en.md`).

### Test na żywo (zautomatyzowany, opcjonalny)

`LLLM_LIVE_BASE=http://127.0.0.1:1234 LLLM_LIVE_MODEL=<id modelu> npm run test:live` (z katalogu głównego; to samo co `cargo test live_server -- --ignored --nocapture` w `src-tauri/`) — test połączenia, czat z rozumowaniem, wywołanie narzędzia w strumieniu i pełny przebieg agenta przez kod aplikacji. ✅ Przechodzi z LM Studio 0.4.28 + `google/gemma-4-12b-qat` (2026-11-29).

### Test ręczny z TabbyAPI (przed wydaniem)

Automatyczne testy używają atrap serwera; te scenariusze trzeba raz przejść na prawdziwym TabbyAPI (`http://localhost:5000/v1`, model z rozumowaniem i tool calls):

- [ ] **Połączenie** — bez klucza: pusty stan pokazuje kartę „Brak połączenia” (401); po wpisaniu klucza „Testuj połączenie” → „Połączono · n modeli”, kropka w pasku zielona
- [ ] **Czat** — odpowiedź płynie na żywo; prompt systemowy i max tokens mają wpływ; po przeładowaniu sesji historia jest kompletna
- [ ] **Rozumowanie** — blok „Rozumowanie…” na żywo, potem zwinięty z czasem; treść rozumowania nie trafia do odpowiedzi
- [ ] **Zatrzymaj / Esc** — w trakcie długiej odpowiedzi (także przed pierwszym tokenem); częściowy tekst z etykietą „przerwano”
- [ ] **Agent** — `get_local_time` bez pytania; `read_file` w dozwolonym katalogu bez pytania, poza nim karta „Czeka na zgodę” (Zezwól / Odrzuć / zawsze w sesji); kolejne pytanie w tej samej sesji działa (historia z `tool_calls`)
- [ ] **Tool calls w strumieniu** — czy TabbyAPI (`qwen3_5`) wysyła `tool_calls` w deltach OpenAI (karty narzędzi się pojawiają)
- [ ] **MCP** — serwer stdio (np. `npx -y @modelcontextprotocol/server-filesystem D:\Dane`): status w widoku MCP; w trybie agenta narzędzie `mcp__…` z kartą zgody; po zamknięciu aplikacji w Menedżerze zadań nie zostaje proces `node`

## Polityka testów i buildu

### TDD (vitalne regułę)

Cały program jest budowany w podejściu **TDD (Test Driven Development)**:

1. **Czerwony** — najpierw napisz test opisujący oczekiwane zachowanie (przed kodem produkcyjnym)
2. **Zielony** — napisz minimalny kod, który przechodzi test
3. **Refaktoryzacja** — upraszcza/wyodrebnia kod, trzymając testy zielone

Reguły:
- **Nigdy nie ma kodu produkcyjnego bez testu**, który go definiuje
- Moduł jest "ukończony" tylko kiedy jego testy są zielone
- Każdy moduł (Rust i Angular) ma testy jednostkowe; integracje mają testy z mockiem endpointu
- Nie poprawiamy kodu na "oko" — najpierw test opisujący problem (czerwony), potem fix (zielony)

### Zakres testów

- **Rust** (`cargo test`): unit tests (parser SSE, struktury, walidacja config) + integration tests (client LLM i agent loop against mock endpoint, historii, narzędzi z sandboxem)
- **Angular** (`ng test` na **headless Chromium** — runner Vitest + `@vitest/browser`/Playwright, flagi `--browsers=chromium --headless`; `TestBed` + `@testing-library/angular`): testy komponentów, serwisów, maszyn stanów; mock warstwy translacji `invoke` (w przeglądarce nie ma `window.__TAURI_INTERNALS__`)

### Build tylko gdy to konieczne

- `npm run installer` (→ instalator NSIS, `src-tauri/target/release/bundle/nsis/`) — **tylko** na koniec fazy/feature, gdy trzeba wygenerować instalator lub zweryfikować start aplikacji. Nigdy po każdej zmianie.
- W trakcie rozwoju (mały koszt, inkrementalnie): `cargo check` / `cargo test`, `ng build`/`ng serve`, `ng test`
- Kryterium przejścia do kolejnej fazy: testy zielone (`cargo test` + `ng test`)
- Przed commitem większej zmiany i przed wydaniem: `npm run check` (formatowanie, clippy `-D warnings`, `tsc` na specach, wszystkie testy, `ng build`); `npm run format` poprawia formatowanie

## Postęp

| Moduł | Status |
|---|---|
| Rust: `config` (install-dir, validacja) | ✅ zielone |
| Rust: `db` (SQLite, historia do ręcznego usunięcia, odzysk uszkodzonej bazy) | ✅ zielone |
| Rust: `sse` (parser streamów) | ✅ zielone |
| Rust: `client` (list_models, chat SSE, auth) | ✅ zielone (wiremock) |
| Rust: `tools` (read/file/grep/data/sandbox) | ✅ zielone |
| Rust: `agent` (pętla narzędzi, tool_calls) | ✅ zielone (wiremock) |
| Rust: `lib` + `main` (tauri commands, settings CRUD) | ✅ zielone |
| Angular: typy, `TauriService`, `ThemeService`, `MarkdownService`, `ChatModel` (signały, zoneless), `SessionsModel`+`Component` | ✅ zielone (Vitest + headless Chromium) |
| Angular: root layout (app shell: sidebar + routes + integracja sidebar→stan czatu) | ✅ zielone |
| Angular: feature `chat` (UI rozmowy + streaming + markdown, `AppState` sygnałowa) | ✅ zielone (NIT) |
| Angular: feature `settings` (formularz: API, model, temperatura, topP, streaming, agent, motyw; zielone) | ✅ zielone |
| Angular: `McpModel` + `McpComponent` (lista ze statusami, JSON, okno dodaj/edytuj z testem szkicu) | ✅ zielone — env i katalog roboczy (5.8); bez pola „włączony” z makiety oraz bez nazw narzędzi (sonda zwraca tylko liczbę) |
| UI wg makiet: topbar + chip modelu, czat (role PL, dymka live, kompozyter, panel kodu z Kopiuj), sesje (SESJE, ikona kosza, daty pl-PL), settings (jedna karta wg mockupu) | ✅ zielone |
| UI potwierdzeń narzędzi (p2-3) | ✅ zielone (4.8): dozwolone katalogi, karta „Czeka na zgodę”, Zezwól / Odrzuć / zawsze w tej sesji |
| Makiety v2 (pen.dev): nawigacja, stop, rozumowanie, karty narzędzi, pusty stan z diagnostyką, ustawienia (test połączenia, max_tokens, prompt systemowy), modal MCP | ✅ zaimplementowane |
| Rust: `attachments` (obrazy, PDF, DOCX, PPTX, arkusze, tekst), `context` (limit, przycinanie), `export`, `secret` (keyring), `title` | ✅ zielone |
| Faza 5 (załączniki, kontekst, ponów/edycja, nowe narzędzia, MCP HTTP/env, eksport, tytuły, keyring, logi) | ✅ zielone — `cargo test` 193, `ng test` 169 (2026-12-04); ⏳ test na żywo z nowym `stream_options` |
| Wersja 0.4.0 (rozgałęzienia, model/tryb per sesja, @plik, prompty pod /, zakres zgody, bez limitu kroków, klucz admina w Połączeniu, „Myślenie”, nowe logo, porządki w kodzie i makietach) | ✅ zielone — `cargo test` 306, `ng test` 288 (2026-12-06); wydana 2026-12-06 |
| Wersja 0.4.1 (ikony Wyślij/Zatrzymaj, listy Myślenie per model, Co nowego w Ustawieniach, ponawianie połączenia) | ✅ zielone — `cargo test` 311, `ng test` 301 (2026-12-06) |
| Wersje 0.4.2–0.4.3 (pasek kompozytora, menu Myślenie, pierścień kontekstu, Co nowego w Aktualizacjach, poprawki ustawień) | ✅ zielone — `ng test` 304 |
| Wersja 0.5.0: czat w tle przy zmianie zakładki, narzędzia git, inspektor zapytań, procesy w tle, plan agenta | ✅ zielone — `cargo test` 340, `ng test` 322; wydana 2026-12-06 |
| Wersja 0.6.0: cache serwera, powiadomienia systemowe, wyszukiwanie w treści rozmów | ✅ gotowe do wydania — `cargo test` 349, `ng test` 325 |
| Wersja 0.7.0 (wydana): asystenci (karta w ustawieniach, chip „Asystent”), profile połączenia z długością odpowiedzi i kontekstem, poprawki (odpowiedź w toku tylko w swojej rozmowie, historia przy dużym limicie odpowiedzi, ikona powiadomień) | ✅ zielone — `cargo test` 354, `ng test` 336 |
| Wersja 0.8.0 (wydana 2026-12-06): tryb tylko do odczytu, statystyki, nowe README | ✅ zielone — `cargo test` 365, `ng test` 344 |
| Wersja 0.9.0 (wydana 2026-12-06): zakładka „Dane” — eksport/import JSON, codzienna kopia bazy; Ctrl+F, Ctrl+K, klawiatura | ✅ zielone — `cargo test` 384, `ng test` 377 |
| Wersja 1.0.0 (funkcje 1–8): przypinanie i grupy dat ✅, podgląd artefaktów HTML/SVG/Mermaid ✅, porównanie modeli ✅, kopie zapasowe ZIP (tryb, interwał, folder) ✅, OCR skanów (PaddleOCR) ✅, Ustawienia jako okno ✅, sesje obok siebie ✅ (połowy/ćwiartki przeciąganiem, makieta v17 ✅), status oczekiwania ✅, szybkie pytanie + zasobnik ✅, akceptacja zmian po fragmencie ✅, podzadania „sesja A → sesja B” ✅ (makieta v18, zrobione w 1.0.0 na prośbę użytkownika), menu modelu z zapisanymi połączeniami ✅ | 🔨 w toku — `cargo test` 426, `ng test` 464 |
| Build instalatora NSIS (`npm run tauri build`) | ⏳ tylko na końcu |

> **Uwaga (Angular 22)**: aplikacja działa **bez zone.js** (zoneless change detection domyślnie od v21+). Stany, które mają sterować UI, **muszą być sygnałami** (klasy bez sygnałów nie wywołują ponownego renderu po `await`) — modele są budowane jako sygnałowe, nie "plain class".

## Ryzyka / uwagi

- **Auth TabbyAPI** — `disable_auth: false`, więc w ustawieniach musi być pole na API key (header `Authorization`)
- **Długi kontekst** (`max_seq_len: 262144`) — streaming bez buforowania, bez twardych timeoutów na długie odpowiedzi
- **Tool calling** — format `qwen3_5`, `tool_calls_in_reasoning: true`; klient musi poprawnie parsować tool calls osadzone w sekcji reasoning
- **NSIS** — Tauri pobiera toolchain NSIS automatycznie przy pierwszym buildzie
- **Zapis obok binarki** — gdy folder programu jest zapisywalny, dane leżą obok niego; w Program Files `data_dir()` przechodzi na `%LOCALAPPDATA%\lLLM`. Gdy bazy nie da się otworzyć, `Db::open_or_recover` odkłada uszkodzony plik jako `*.corrupt-<ms>` albo działa na bazie w pamięci; UI pokazuje baner z opisem (bez crasha przy starcie)
- **Rozumowanie** — obsłużone (4.6, 5.6): `reasoning_content`/`reasoning`, `<think>…</think>` oraz samotne `</think>`. W tym ostatnim przypadku dymek na żywo pokazuje rozumowanie jako odpowiedź aż do `chat/done`, który niesie poprawny podział. Tool calls osadzone w reasoning (`tool_calls_in_reasoning: true`) musi rozpoznać serwer (TabbyAPI)
- **`stream_options.include_usage`** — wysyłane przy każdym żądaniu (licznik tokenów). Serwer, który odrzuci nieznane pole, zwróci błąd 400 — sprawdzić w teście na żywo z TabbyAPI / LM Studio
- **Polecenia agenta** — `run_command` przerywa Zatrzymaj albo limit 120 s (całe drzewo procesów); wyszukiwanie w treści sesji nie rozróżnia wielkości liter tylko dla ASCII (`lower()` w SQLite)
- **Makiety** — elementy z fazy 5 są w .pen (2026-12-04): `Settings v3 · zakładki`, `AttachmentChip`, `Composer`/`MessageBubble`/`SessionItem`/`ErrorBanner` z nowymi elementami, `MCP v2 · Dodaj serwer` z HTTP, env i katalogiem roboczym; PNG wyeksportowane ponownie
- **Historia agenta** — naprawione w 4.7: zapisywany jest cały przebieg (tury asystenta z `tool_calls`, wyniki narzędzi, odpowiedź). Sesje agenta zapisane przed tą zmianą mają w historii wiadomości `tool` bez `tool_calls` — jeśli serwer je odrzuci, trzeba zacząć nową sesję
- **Rozbieżności planu z kodem** — 1.4 zakłada `tauri-plugin-sql`, kod używa `rusqlite` (bundled); `execute_command` z planu 1.5 nazywa się `run_command`; starszy transport MCP SSE nie działa w agencie (HTTP tak)
- **Piaskownica ścieżek** — zgoda, nie twarda blokada: poza dozwolonymi katalogami użytkownik może zezwolić. „Zawsze w tej sesji” obejmuje katalog danego pliku (z podkatalogami) albo identyczne polecenie; zgody są w pamięci i znikają po restarcie
