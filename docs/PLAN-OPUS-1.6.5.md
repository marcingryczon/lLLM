# Plan dla Claude Opus — niezawodność i obsługa wielu modeli w lLLM Desktop

## Polecenie do przekazania

Pracuj w istniejącym repozytorium lLLM Desktop. Zacznij od etapu 0 i wykonuj kolejne etapy części A, następnie B. Dla każdej zmiany najpierw odtwórz problem testem, wprowadź minimalną poprawkę, sprawdź regresje i uporządkuj kod. Każdy numer potraktuj jako osobną, możliwą do zweryfikowania zmianę. Część C jest osobnym planem rozwoju po stabilizacji i wymaga decyzji o zakresie. Oprzyj się na [raporcie](ANALIZA-1.6.5.md), [kodzie prób](ANALIZA-1.6.5-proby.md) i aktualnych źródłach. Jeśli kod jest nowszy niż 1.6.5, ponownie sprawdź wnioski. Zachowaj istniejące zmiany użytkownika oraz zgodność wcześniejszych rozmów i profili.

**Cel użytkownika** — lLLM ma wygodnie obsługiwać różne modele, serwery i zadania. Nie uzależniaj podstawowych funkcji od TabbyAPI, nazwy rodziny ani obecności konkretnego modelu. Po zakończeniu opisz zmiany, wyniki testów, ograniczenia i następny etap. Nie publikuj wydania i nie zmieniaj wersji tylko w związku z realizacją tego planu.

## Sposób pracy

- Przeczytaj `CLAUDE.md`, `docs/DEVELOPMENT.md`, `README.md`, `package.json`, `src-tauri/.cargo/config.toml` i wyniki `git status --short`. Punktem odniesienia był commit `103fe7c` z lokalnymi zmianami w pięciu plikach dotyczących wydania. Nie przywracaj roboczych zmian do stanu z audytu.
- Używaj PowerShell z katalogu głównego. Do czasu zmiany mechanizmu sprzątania ustaw `$env:LLLM_TARGET_MAX_GB='0'` przed `npm.cmd run check`. W trakcie pracy uruchamiaj testy właściwego modułu. Cargo uruchamiaj z `src-tauri`, żeby projektowe ustawienia `ts-rs` zadziałały. Typy generuj z Rusta. Zmiany tekstów uzupełniaj po polsku i angielsku.
- Do testów używaj tymczasowych katalogów, syntetycznych plików i baz SQLite oraz `scripts/e2e/app.mjs`. Zestaw regresji ma działać bez internetu i bez modelu. Próby na realnym serwerze są osobnym, dobrowolnym pomiarem. Ogranicz dozwolone narzędzia testowe do konkretnej funkcji i syntetycznych plików. Nie wpisuj danych połączenia do repozytorium.
- Po każdym etapie podaj zmienione pliki, test nieprzechodzący przed poprawką, wynik po poprawce i pozostałe ryzyko. Rozdziel zmiany formatu danych od zmian wyglądu. Dla migracji sprawdź świeżą bazę, bazę sprzed zmiany, powtórne uruchomienie i przerwaną migrację.

## Część A — naprawy przed następnym wydaniem

### 0. Odseparuj dane od katalogu kompilacji

**Pliki** — `package.json`, `scripts/target-gc.mjs`, `scripts/target-gc.test.mjs`, `src-tauri/src/config.rs`, `src-tauri/src/lib.rs`, `scripts/e2e/app.mjs`.

1. Napisz test decyzji skryptu dla limitu poniżej i powyżej progu, w tym dla przykładowego `target/release/lLLM.db`, konfiguracji, notatek i kopii. W testach zastąp wykonanie polecenia funkcją rejestrującą zamiar.
2. Usuń automatyczne `cargo clean` ze zwykłego `check`. Zachowaj raport rozmiaru. Osobne jawne czyszczenie powinno wykrywać dane i wskazać ich położenie przed usunięciem katalogu.
3. Dla uruchomienia deweloperskiego i `npm run app` wprowadź jawny katalog poza `target`. Rozwiąż lokalizację raz na start. Przekazuj tę samą ścieżkę do blokady instancji, bazy, ustawień, pamięci, logów i kopii. Zachowaj dotychczasowe zasady dla instalacji i wersji przenośnej. W testach okna ustaw folder izolowany przez test.
4. Gdy stary katalog ma dane, zachowaj go i pokaż wybór importu. Przy migracji korzystaj ze spójnej kopii SQLite. Uwzględnij powiązanie profili z lokalizacją konfiguracji. Zweryfikuj liczbę sesji i wiadomości, załączniki oraz pamięć po ponownym uruchomieniu.

**Odbiór** — test przekroczenia progu nie usuwa plików. Zmiana katalogu nie tworzy pozornie pustej historii przy istniejących danych. Dwie kopie testowe nadal pracują osobno.

### 1. Napraw kończenie pracy i drugą instancję

**Pliki** — `cancel.rs`, `awake.rs`, `single.rs`, `lib.rs`, `stream.rs`, `inspect.rs` w `src-tauri/src`.

- [ ] Przenieś próby `stop_last`, `done_no_eof` i `single_without_port`. Dodaj dwie równoległe sesje, dwukrotne Stop, zakończenie starego tokenu po zastąpieniu i anulowanie przy zamykaniu sesji. Zasilanie zmienia się dokładnie przy przejściach 0 → 1 i 1 → 0. Wybierz jeden mechanizm kończenia działający także przy błędach.
- [ ] Na `[DONE]` zakończ czytanie SSE i opróżnij bufory. Zachowaj ostatnie `usage` po `finish_reason`, obsługę zakończenia bez pustej linii, przerwanego strumienia i częściowej treści. Nie dodawaj twardego limitu dla długiego generowania.
- [ ] Przy zajętej blokadzie ponawiaj krótko próbę powiadomienia pierwszej instancji. Przejmij pracę tylko po uzyskaniu blokady. Dla portu niedostępnego, starego i jeszcze nieopublikowanego sprawdź, że drugi harmonogram nie startuje. Zwykła druga instancja nadal pokazuje istniejące okno.
- [ ] Oddziel w inspektorze stan operacji od statusu HTTP. Anulowanie przed odpowiedzią serwera ma pusty status. Dopilnuj zakończenia wpisu także po błędzie strumienia tytułu.

**Odbiór** — wykonaj testy modułów i dwa scenariusze okienkowe — normalny start drugiej kopii i start, gdy pierwsza trzyma blokadę przed publikacją portu.

### 2. Zabezpiecz cofanie zmian projektu

**Pliki** — `db.rs`, `mcp_client.rs`, `diff.rs`, `commands/chat/gate.rs`, `commands/chat/replies.rs`, `frontend/src/app/shared/ui/file-changes/`, potwierdzenie w `chat.component.*`.

1. Rozwiń `restore_vs_later_edits` o stworzenie pliku, późniejsze usunięcie, zmianę po otwarciu okna podglądu, dwa zapisy agenta, zmianę po wcześniejszej odpowiedzi i częściową awarię operacji na wielu plikach.
2. Dodaj do rekordu pliku opcjonalny końcowy stan po udanym zapisie, rozróżniając brak pliku, znaną zawartość i stan nieznany. Aktualizuj go po każdym kolejnym zapisie tego samego pliku. Zachowaj oryginalną kopię. Stare rekordy mają stan nieznany i wymagają jawnej decyzji.
3. Przed zmianą oblicz listę konfliktów i ponownie zweryfikuj stan tuż przed zapisem. Dotyczy pojedynczego fragmentu, pliku i całego zestawu. W podglądzie rozróżnij zmianę z odpowiedzi od późniejszych modyfikacji. Domyślnie pomiń konflikt. Umożliwiaj zachowanie aktualnej kopii i świadome przywrócenie.
4. Zwróć listę przywróconych, pominiętych i nieudanych plików. Oznacz zestaw jako całkowicie przywrócony wyłącznie po pełnym sukcesie. Odczyty plików i liczenie różnic wykonuj poza blokadą połączenia SQLite.

**Odbiór** — A → B → C zachowuje C przy zwykłym cofnięciu, a A → B bez konfliktu przywraca A. Ponowienie po częściowym błędzie nie zmienia ponownie już obsłużonych plików.

### 3. Zachowaj ostatnią poprawną odpowiedź i spójność zapisu

**Pliki** — `db.rs`, `commands/chat.rs`, `commands/chat/{replies,history,gate}.rs`, `commands/sessions.rs`, `config.rs`, `features/chat/{versions.model,chat.component}.ts`.

- [ ] Odtwórz `switch_atomic`, `retry_without_replacement`, `settings_failed_write` i scenariusz `review-compare.mjs`. Sprawdź również sytuację, gdy po błędzie pozostają dwie zapisane wersje, brak aktywnej i indeks 0.
- [ ] Najpierw zapewnij możliwość wybrania starej odpowiedzi bez aktywnego kandydata. Następnie zachowuj aktywną odpowiedź w czasie ponowienia. Buduj historię modelu do wskazanego pytania. Po sukcesie zapisz kandydata i wersję poprzednią w jednej transakcji. Przy przerwaniu zachowaj częściową odpowiedź jako oznaczony wariant, jeśli zawiera tekst. Dla błędu agenta zachowaj również wykonane kroki i kopię plików.
- [ ] Przełączanie wersji wykonaj atomowo z metadanymi i modelem. Uporządkuj remis przy jednakowych znacznikach czasu. Dodaj test narzędzi, załączników, podsumowania i restartu. Długiej operacji HTTP nie obejmuj transakcją.
- [ ] Utwórz operacje zapisu pytania z załącznikami oraz pełnej odpowiedzi z metadanymi. W helperach używaj przekazanego połączenia lub transakcji zamiast ponownego przejmowania tego samego mutexu.
- [ ] Aktualizuj konfigurację na kopii. Publikuj dopiero po powodzeniu zapisu. Sprawdź zachowanie po błędzie magazynu systemowego i zapisu pliku. Przekazuj błąd pobrania rozmów do UI bez czyszczenia poprawnie załadowanej historii.

**Odbiór** — utrata połączenia przy porównaniu, pusta odpowiedź, Stop, wymuszony błąd SQLite i restart nie odbierają dostępu do poprzedniej odpowiedzi. Interfejs nie pokazuje wersji 0/N.

### 4. Powiąż aktywne odpowiedzi z rozmowami

**Pliki** — `ipc.rs`, `commands/chat.rs`, `commands/chat/{history,agent,compaction,scheduled}.rs`, `cancel.rs`, `live.rs`, `steer.rs`, `core/{app-state,tauri.service}.ts`, `features/chat/{chat.component,chat.model,replies.model,queue.model,workspace.component}.ts`.

1. **Szybka poprawka.** W zwykłym czacie zwróć ID zapisanego pytania, ID odpowiedzi i model faktycznie użyty. Uzgodnij lokalne echo z bazą. Tymczasowo można przeładować historię tak jak po agencie. Dodaj test „Rozgałęź” bez przeładowania i porównanie A/B przy wyłączonej pamięci. Sprawdź też działanie wyszukiwania po ID.
2. **Cykl życia.** Przydziel `runId` przed wywołaniem IPC i rejestruj token przed przygotowaniem pytania. Przekaż go do pobierania metadanych, przygotowania plików, startu MCP, streszczania i właściwego żądania. Dla operacji blokujących sprawdzaj anulowanie między etapami. Zwracaj jedno zdarzenie końcowe na uruchomienie. Odróżnij „już zakończono” od błędu Stop.
3. **Stan wspólny.** Centralny serwis obsługuje zdarzenia raz, odrzuca spóźnione zdarzenia poprzedniego `runId`, utrzymuje kolejkę i bufory sesji niezależnie od paneli. Panel po otwarciu odtwarza stan, po zamknięciu odłącza się. Zachowaj kolejność kart narzędzi, powiadomienia o zgodach, podzadania i zadania w tle. Zachowaj limity pamięci i wyczyść stan po zakończeniu.
4. **Kompozytor.** Zabezpiecz szybkie podwójne wysłanie przy tworzeniu rozmowy i przygotowaniu ponowienia. Przy przełączeniu rozmowy w trakcie odczytu pliku przypisz go do właściwego szkicu. Po Stop przywróć całą kolejkę bez obcinania załączników. Rozstrzygnij raz, który element wysyła „Wyślij teraz”.
5. **Streaming.** Dla zgodności z obecną ścieżką proponuję pozostawić SSE i zmienić opcję w interfejsie na „Pokazuj tekst w trakcie generowania”. Przy wyłączeniu czekaj z prezentacją tekstu do końca, zachowując anulowanie, karty i zgody. Zachowaj zapisane `stream=false`. Obsługa serwera bez SSE jest zadaniem z części B.

**Odbiór** — użyj `review-panes.mjs`, `review-plain.mjs` i `review-compare.mjs`. Powtórz z pamięcią włączoną i wyłączoną. Wstrzymane `/models` i Stop kończą się zerem wywołań `/chat/completions`. Po zmianie panelu kolejka wysyła się dokładnie raz. Zakończenie starego żądania nie kasuje nowego.

## Część B — zgodność serwerów i jakość odpowiedzi

### 5. Napraw przełączanie połączeń przed rozszerzaniem profili

**Pliki** — `commands/settings.rs`, `config.rs`, `context.rs`, `client.rs`, `tabby.rs`, `frontend/src/app/core/{connection.model,profile}.ts`, `app.ts`, `features/settings/settings.*`.

- [ ] Zacznij od `review-matrix.mjs`. Zamień opóźnienie A w kontrolowaną barierę. Zainicjuj pobranie z A, przełącz na B, odbierz B, zwolnij A. W UI, konfiguracji i po restarcie mają pozostać dane B. Powtórz z identycznym ID modelu i innym oknem kontekstu.
- [ ] Rozdziel test niezapisanych pól formularza od stanu działającego połączenia. Pobieraj modele dla wartości formularza, jeśli użytkownik używa tam „Odśwież”. Użyj rewizji połączenia i identyfikatora żądania. Sprawdź aktualność w chwili zapisu w Rust i przed każdą aktualizacją sygnału w UI, łącznie z obsługą błędów.
- [ ] Rozdziel pamięć podręczną kontekstu i listy ostatnich modeli według połączenia. Dodaj czas ważności także dla znalezionego okna. Krótki, odrębny limit na metadane i liczenie tokenów, zachowując możliwość wolnej generacji. Buforuj informację o braku opcjonalnych endpointów, żeby nie pytać po każdej przerwie w pisaniu.
- [ ] W trakcie jednej odpowiedzi i jej podzadań zachowuj spójny zestaw profilu, modelu i parametrów. Przy zmianie aktywnego profilu nie dopisuj spóźnionych wyników do nowej konfiguracji.

**Odbiór** — niezależne wyniki A i B dla listy modeli, limitu, stanu połączenia oraz wyboru do porównania. Bez komunikatów o niedostępnym modelu z poprzedniego połączenia.

### 6. Wprowadź profil możliwości niezależny od rodziny

**Pliki** — `config.rs`, `model_family.rs`, `client.rs`, `ipc.rs`, `commands/settings.rs`, `commands/chat/{agent,prompt,history,scheduled}.rs`, `schedule.rs`, `features/chat/{effort,mode.model,versions.model}.ts`, panel modelu, ustawienia i zadania.

1. Dodaj stabilny identyfikator profilu. Zachowaj istniejące profile, ręczne wzorce `model_efforts`, limity, asystentów i wpisy po zmianie nazwy. Wykorzystaj opcjonalne pola z wartościami domyślnymi. Zapisuj jedynie referencję do profilu w sesjach i zadaniach. Stara rozmowa bez referencji podąża za aktywnym profilem. Dla usuniętego, przypiętego profilu poproś o wybór zastępczy.
2. W Rust wylicz jeden opis możliwości z kolejnością pierwszeństwa od ręcznej decyzji, przez pomiar i dane serwera, po regułę rodziny i tryb domyślny. Przez IPC udostępnij UI typ sterowania, dozwolone wartości i źródło oceny. Usuń kopię rozpoznawania nazw w `effort.ts` po uzyskaniu pokrycia regresji. Przechowuj potwierdzenie osobno dla każdego parametru.
3. Oddziel decyzję o narzędziach od włączenia pamięci. Serwer tekstowy może używać wybranych notatek w prompcie bez pól `tools` i `tool_choice`. Zestaw narzędzi, opis w prompcie i rzeczywista lista w żądaniu powinny się zgadzać. Przy braku obsługi agenta lub obrazu pokaż użytkownikowi konsekwencję i dostępny wybór.
4. Zastosuj wspólny sposób budowania żądań czatu, agenta, kontynuacji, tytułu i podsumowania. Przewidzieć niezależne cele generowania i ich budżety. Profil serwera określa m.in. sposób przekazania parametrów próbkowania i myślenia, możliwość wysłania `stream_options`, pól obrazów oraz historii narzędzi.
5. Przy jednoznacznym błędzie odrzucenia opcjonalnej statystyki przed rozpoczęciem odpowiedzi powtórz najwyżej raz bez niej. Nie powtarzaj przy błędach autoryzacji, przerwaniu przez użytkownika, częściowym wyniku lub wykonanej zmianie. Przechowuj obie próby w inspektorze. Bez `usage` pokaż brak danych albo wyraźnie oznaczoną estymatę.
6. Dodaj opcjonalne przyjęcie zwykłego JSON `choices[0].message` dla profili bez SSE, z obsługą błędów, wywołań narzędzi, statystyk i przyczyny zakończenia. Wspólny typ wyniku powinien trafiać do tej samej logiki zapisu i anulowania.
7. Dodaj dobrowolny test profilu. Używaj deterministycznych pytań, małego syntetycznego obrazu i funkcji testowej o stałym wyniku. Pokaż, który parametr wysłano i jaki efekt zaobserwowano. Pozwól ręcznie skorygować ocenę oraz wyzerować zapamiętane możliwości.

**Macierz odbioru** — dla każdego wiersza osobno przetestuj serializację i odbiór. Nazwy rodzin są przykładami, a rzeczywisty wynik należy do konkretnej pary model–serwer.

| Przypadek testowy | Oczekiwane zachowanie |
|---|---|
| Zwykła nazwa albo alias modelu tekstowego | Tylko obsługiwane pola, także gdy pamięć jest aktywna |
| Serwer odrzuca samo `stream_options` | Jeden kontrolowany powrót do prostszego żądania, potem zapamiętana opcja |
| Serwer zwraca statystyki po `finish_reason` | Dane dostępne po zakończeniu bez czekania na zamknięcie po `[DONE]` |
| Qwen3 hybrydowy, Qwen3-Coder, Qwen4 | Zachowane dotychczasowe przypadki z `client.rs` i `model_family.rs`. Każdy wariant ma osobny test, także alias i serwer odrzucający rozszerzenia |
| Sterowanie przełącznikiem, jak w sprawdzonej konfiguracji Gemmy 4 | Domyślnie pomiń pole. Włączony i wyłączony wysyłają bool w `chat_template_kwargs.enable_thinking`. Nie zastępuj go nazwą poziomu |
| Serwer deklarujący stopnie wysiłku | Wysyłane są tylko dostępne stopnie i tylko w przewidzianym miejscu |
| Rozumowanie w `reasoning`, `reasoning_content`, tagach albo brak osobnego kanału | Prawidłowe rozdzielenie, bez utraty treści i bez uznawania samego braku pola za dowód braku możliwości |
| Tekstowe wywołania Hermes, Mistral, Qwen oraz natywne delty | Poprawne argumenty i powiązanie odpowiedzi, zwykła odpowiedź pozostaje tekstem |
| Tryb bez obrazów oraz profil z wizją | Przejrzysty wybór OCR lub modelu. Żaden załącznik nie znika bez wyjaśnienia |
| Ten sam alias u dwóch dostawców | Niezależne możliwości, statystyki i limity. Rozmowa i zadanie przypięte do A pozostają na A po zmianie globalnej na B |

### 7. Budżet kontekstu, załączniki i źródła wiedzy

**Pliki** — `context.rs`, `compact.rs`, `knowledge.rs`, `db.rs`, `attachments.rs`, `commands/chat/{history,compaction,replies}.rs`, `commands/knowledge.rs`, `features/chat/{attachments.model,sources}.ts`, wskaźnik kontekstu.

- [ ] Rozwiń `oversize`. Wynik planowania powinien zawierać koszt poszczególnych części, usunięte tury i ewentualny nadmiar. Przypadki testowe obejmują długi prompt systemowy, duży schemat narzędzi, obraz, małe okno, nieznane okno i zmianę modelu. Nie przedstawiaj licznika tekstu wpisywanego jako dokładnego licznika pełnego żądania.
- [ ] Streszczaj partiami przy zmianie okna. Przy błędzie zachowaj poprzednie streszczenie i oryginalną historię. Baza powinna ładować zawartość załączników dopiero dla potrzebnych wiadomości. Wyszukiwanie w starych dokumentach pozostaje dostępne.
- [ ] Rozwiń `same_document_names`. Przekazuj tożsamość źródła przez indeks, formatowanie fragmentu, zapis `context_files`, typy IPC i widok. Rozróżniaj identyczne nazwy z różnych folderów i baz. Stare wpisy bez ID wyświetlaj jak dotychczas. Po zmianie dokumentu pokaż osobno fragment użyty do odpowiedzi i jego aktualną wersję.
- [ ] Dla indeksowania dodaj stan aktualności, obsługę błędu i jedno odświeżanie na bazę w danym momencie. Umożliwiaj świadome oczekiwanie na odświeżenie. Sprawdź odłączenie dysku i powrót pliku.
- [ ] Ustal limit przed odczytem dużego pliku w UI i ogranicz liczbę jednocześnie dekodowanych plików. Zmierz koszt podwójnego przygotowania. Jeżeli jest istotny, przechowuj przygotowany obiekt z krótkim czasem życia do wysłania lub usunięcia ze szkicu.

**Odbiór** — brak cichej utraty treści, prawidłowe cytaty w dwóch dokumentach o tej samej nazwie i jasny wybór przy zbyt małym kontekście.

## Część C — rozwój po stabilizacji

| Kolejność | Zakres | Pierwszy test lub pomiar |
|---|---|---|
| C1 | Utrwalaj kroki agenta i powiązania kopii na bieżąco. Po restarcie pokaż przebieg przerwanego zadania | Przerwanie procesu po zapisie pliku i przed odpowiedzią końcową. Po starcie dostępne zmiany i brak automatycznego ponowienia operacji |
| C2 | Zestawy narzędzi per rozmowa i asystent, oddzielne połączenia MCP, limit czasu i tokenów całego zadania, łącznie z podzadaniami | Porównanie małej i pełnej listy na kilkunastu tych samych zadaniach. Ocena ukończenia, błędnych wywołań, rozmiaru promptu i czasu |
| C3 | Porównanie par profil–model na tym samym materiale. Rejestr zużycia niezależny od wyświetlanej wersji | Przełączenie wersji nie zmienia sumy historycznej. Dwa modele widzą ten sam zestaw dokumentów, bez dwukrotnej modyfikacji plików |
| C4 | Ekran odtwarzania kopii, rozróżnienie ZIP i eksportu przenośnego, strumieniowy zapis danych oraz raport różnic | Odtworzenie syntetycznej bazy na świeżym profilu. Sprawdzenie liczby wersji, notatek, załączników i zadań. Importowane zadania pozostają wstrzymane do wyboru użytkownika |
| C5 | Wyszukiwanie ustawień, podział sekcji, pamięć globalna i projektowa, podgląd tekstu dołączanego do żądania | Przejście klawiaturą w PL i EN, tryb wysokiego kontrastu, dwa projekty z różnymi notatkami |
| C6 | Wydzielanie modułów zgodnie z odpowiedzialnością, skrócenie testowego buildu i automatyczna kontrola wersji pliku EXE | Porównanie czasu kompilacji, wyników e2e i pamięci. Zachowaj dotychczasowy profil wydaniowy |

**Decyzja użytkownika (2026-12-19) — wersja okrojona części C do 1.7.0:** C1 zrobione (f212099). C2 okrojone: przełącznik „mniej narzędzi” dla rozmowy i asystenta oraz pomiar małej i pełnej listy, bez osobnych połączeń MCP na rozmowę i bez limitów całego zadania. C4 okrojone: „Przywróć z kopii ZIP” z potwierdzeniem (bez raportu różnic i zapisu strumieniowego). C6 okrojone: krótszy i lżejszy build testowy (podział modułów tylko przy okazji). C3 skreślone. C5 odłożone.

## Kontrola końcowa dla każdej części

```powershell
$env:LLLM_TARGET_MAX_GB = '0'
npm.cmd run check
npm.cmd run app:build
npm.cmd run test:app
npm.cmd run test:perf
git status --short
```

Po każdym poleceniu sprawdź wynik. W razie problemu z kompilacją nie testuj starego EXE jako nowego. Porównaj wersję i czas zbudowania z bieżącymi źródłami. Dla zmian wydajnościowych zrób kilka powtórzeń, podaj medianę i najgorszy wynik. Osobno zmierz obsługę obrazów, dużego wyniku narzędzia i czterech paneli.

**Gotowe** oznacza, że standardowy zestaw przechodzi i każdy naprawiony przypadek ma własny test regresji. Opisz różnice względem bazowych 616 testów Rust, 652 Angular, 57 skryptów i 16 scenariuszy okienkowych. Zaktualizuj dokumentację użytkownika, postęp i wpis o zmianach zgodnie z zasadami projektu. W podsumowaniu oddziel zachowania potwierdzone na rzeczywistym modelu od sprawdzonych na atrapach i wskaż pytania pozostałe do decyzji produktowej.
