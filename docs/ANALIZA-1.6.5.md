# lLLM Desktop 1.6.5 — przegląd projektu i plan ulepszeń

18 grudnia 2026 · Windows · drzewo robocze na `103fe7c` z lokalną zmianą wersji · [próby odtworzeniowe](ANALIZA-1.6.5-proby.md)

## Co zrobiłbym w pierwszej kolejności

Największą wartością lLLM jest możliwość przejścia od pytania o plik do sprawdzonej zmiany w projekcie, bez opuszczania lokalnego środowiska. Aplikacja już łączy rozmowę, wyszukiwanie w dokumentach, pracę w kopii Git, podzadania, sprawdzenie projektu i podgląd zmian. Główne ryzyko pojawia się na granicach tych funkcji. Przykładowo model może dobrze wykonać zadanie, a użytkownik później stracić własną poprawkę przy cofaniu zmian.

| Kolejność | Decyzja | Jak rozpoznać, że działa | Nakład |
|---|---|---|---|
| 1 | Oddzielić dane użytkownika od plików kompilacji | Kontrola projektu przy pełnym katalogu `target` zostawia historię, pamięć i kopie | mały na wyłączenie czyszczenia, średni na migrację |
| 2 | Chronić późniejsze edycje i ostatnią dobrą odpowiedź | Cofnięcie wykrywa konflikt, a błąd modelu B pozostawia dostępną odpowiedź A | średni–duży |
| 3 | Naprawić Stop, zamykanie strumienia i blokadę drugiej instancji | Po przerwaniu ostatniego zadania aplikacja zwalnia blokadę uśpienia. Jedna baza ma jeden harmonogram | mały–średni |
| 4 | Uzgodnić identyfikatory i stan generowania między Rustem i Angular | Od razu po odpowiedzi działają rozgałęzienie i porównanie. Zamknięcie panelu nie gubi kolejki | średni–duży |
| 5 | Wprowadzić profile możliwości dla wielu modeli i serwerów | Zmiana profilu nie miesza list modeli. Klient wysyła tylko zgodne opcje | średni |
| 6 | Ulepszyć źródła wiedzy, budżet kontekstu i dobór narzędzi | Rozróżnialne cytaty, widoczny koszt żądania i mniej zbędnego tekstu dla modelu | średni |

Nakład jest orientacyjny. Mały oznacza lokalną zmianę z testem, średni obejmuje kilka modułów, duży wymaga zmiany modelu danych lub koordynacji procesów.

## Zakres i wyniki

Przejrzałem strukturę całego repozytorium i wykonałem inwentaryzację źródeł. Szczegółowo prześledziłem ścieżki krytyczne od komponentów Angular przez IPC Tauri, klienta HTTP i agenta do SQLite i systemu plików. W drzewie są 74 pliki Rust w `src-tauri/src` (29 518 wierszy z testami), 108 plików TypeScript poza specyfikacjami i kodem generowanym (15 392 wiersze), 81 specyfikacji, 61 generowanych plików typów, 19 szablonów HTML, 30 arkuszy SCSS i 23 skrypty MJS. Liczby opisują zakres inwentaryzacji. Głębokość ręcznego przeglądu różniła się między modułami.

| Kontrola | Wynik |
|---|---|
| `npm run check` z `LLLM_TARGET_MAX_GB=0` | 616 testów Rust, 652 Angular w Chromium i 57 skryptów, razem **1325 zaliczonych**. Formatowanie, Clippy, TypeScript i build Angular przeszły. Początkowe 5 błędów procesów z poleceniem `ping` zniknęło poza piaskownicą |
| Testy opcjonalne Rust | 7 pominiętych w zwykłym przebiegu. Cztery scenariusze modelu uruchomione osobno w kopii z ograniczonymi zgodami. Pozostałe trzy obejmują martwy host, systemowy magazyn kluczy i prawdziwy pulpit |
| Własne próby Rust | 9 odtworzonych przypadków granicznych w kopii kodu. Każda próba sprawdza postulowane zachowanie, dlatego obecna wersja nie spełnia jej asercji. Część dotyczy świadomych decyzji produktowych |
| Model | Gemma 4 12B IT EXL3 6.00 bpw, serwer zgłaszał okno 262 144 tokenów. Cztery scenariusze przeszły w 4,79 s. Dodatkowo wykonałem test porównawczy parametrów, obrazu oraz rozmiaru listy narzędzi |
| `npm run app:build` i `npm run test:app` | Zbudowane EXE 1.6.5, 16 z 16 standardowych scenariuszy WebView2 przeszło. Odrębnie wykonałem próby porównania, przełączania serwerów, kolejek i anulowania |
| `npm run test:perf` | 100 wyrenderowanych pozycji na 3001 rozmów, otwarcie 1000 wiadomości w 384 ms, wpisanie znaku w 5 ms, zajętość okna w czasie streamingu 12%, pamięć procesów renderujących 175 MB. Wszystkie progi spełnione w jednym przebiegu |

Testy korzystały z danych syntetycznych, tymczasowych baz i katalogów. Do serwera nie trafił kod projektu ani historia użytkownika. Nie używałem klucza administracyjnego, nie przeładowywałem modelu i nie publikowałem wydania. Nie weryfikowałem całego okna 262 tys. tokenów, rzeczywistych usług MCP/OAuth i dyktowania, instalatora, aktualizacji na działającej instalacji, ani innych systemów operacyjnych. Testy z atrapami potwierdzają zachowanie klienta w określonych scenariuszach.


## Dane, przerwania i odzyskiwanie pracy

### 1. Dane wersji deweloperskiej w katalogu czyszczonym przez testy

[package.json](../package.json) uruchamia `target-gc.mjs` przed `check`, a [skrypt](../scripts/target-gc.mjs#L41) powyżej 30 GiB wywołuje `cargo clean`. Jednocześnie `npm run app` uruchamia program z `target/release` i [config.rs](../src-tauri/src/config.rs#L374) dla zapisywalnego folderu wybiera go na miejsce danych. Dotyczy też typowego uruchomienia deweloperskiego z `target/debug`. W odrębnym, przykładowym projekcie Cargo komenda `cargo clean --dry-run -vv` wymieniła wszystkie trzy podstawione pliki — bazę, konfigurację i notatkę. Dane zwykłej instalacji poza `target` są poza zasięgiem tego mechanizmu.

**Najpierw usunąć automatyczne kasowanie z `check`.** Zastąpić je komunikatem o rozmiarze i osobnym poleceniem sprzątania z kontrolą obecności danych. Wersje deweloperskie i `npm run app` powinny używać osobnego folderu danych poza drzewem kompilacji, np. przez jawne `LLLM_DATA_DIR`. Migracja przy zamkniętym programie powinna sprawdzić istnienie obu lokalizacji i zaoferować import bez nadpisywania nowszych danych. Dotychczasowe wydania przenośne powinny zachować swoje zachowanie.

### 2. Cofnięcie zmian może zabrać późniejszą pracę

[db.rs](../src-tauri/src/db.rs#L1474) przechowuje stan sprzed odpowiedzi. [Podgląd](../src-tauri/src/db.rs#L1520) oblicza różnicę między kopią a plikiem **teraz**. W próbie `A → B (agent) → C (użytkownik) → Cofnij` pełne [przywracanie](../src-tauri/src/db.rs#L1694) zapisało A. Komunikat potwierdzający opisuje powrót do stanu sprzed odpowiedzi, ale nie rozpoznaje, że po B nastąpiła obca zmiana. Plik utworzony przez agenta może później zawierać własną pracę użytkownika.

Zapisywać skrót stanu końcowego po udanej edycji każdego pliku. Przed przywróceniem sprawdzić wszystkie pliki, pokazać konflikty i domyślnie je pominąć. Zaoferować podgląd, zapis kopii aktualnej wersji i świadome wymuszenie. W kolejnym etapie dodać scalanie trójstronne dla tekstu. Zwracać wynik dla każdego pliku, gdy operacja urwie się w połowie. Premia wydajnościowa będzie możliwa po zwolnieniu blokady bazy przed odczytem i obliczaniem różnic na dysku.

### 3. „Ponów”, edycja i „Porównaj” powinny zachować dostępną wersję

Obecnie [rewind_session](../src-tauri/src/commands/chat/replies.rs#L61) przenosi poprzednią odpowiedź do wersji i ucina historię przed wywołaniem modelu. Jeśli nowa odpowiedź nie powstanie, [reply_versions](../src-tauri/src/db.rs#L1097) i lista wersji mogą nie zaoferować starej odpowiedzi, choć jej dane nadal są w bazie. Próba z jedną poprzednią odpowiedzią zwróciła pustą listę. Przy więcej niż jednej zapisanej wersji bez aktywnej możliwy jest indeks 0.

Osobny test wymusił błąd wstawienia w SQLite podczas [przełączania wersji](../src-tauri/src/db.rs#L1145). Po błędzie aktywna historia kończyła się na pytaniu. Wcześniejsze rekordy wersji mogły pozostać. Zalecam dwa odrębne mechanizmy.

- Krótka transakcja SQLite dla archiwizacji, podmiany odpowiedzi z narzędziami, zmiany modelu i usunięcia wybranej wersji. Podobnie scalić zapis pytania z załącznikami oraz zapis odpowiedzi z metadanymi. [Rozgałęzianie](../src-tauri/src/db.rs#L619) już pokazuje dobry wzorzec.
- Poprzednia odpowiedź pozostaje aktywna podczas generowania kandydata. Po błędzie dostępne są „Wróć do poprzedniej” i „Spróbuj ponownie”. Transakcję otwierać dopiero przy zapisie wyniku, nigdy na czas pracy modelu. Przy edycji w środku długiej rozmowy proponować zachowanie dalszej części w osobnej gałęzi.

### 4. Stop i koniec odpowiedzi muszą kończyć całą operację

- **Potwierdzone.** [cancel.rs](../src-tauri/src/cancel.rs#L76) usuwa token w `cancel()`. Późniejsze `finish()` nie znajduje już ostatniego uruchomienia. Dla sekwencji start, Stop, koniec zarejestrowano tylko `[true]` zamiast `[true, false]`. To test sygnału do [modułu zasilania Windows](../src-tauri/src/awake.rs#L42), nie pomiar faktycznego uśpienia. Wydzielić wspólną obsługę usuwania ostatniego wpisu albo trzymać token do zakończenia. Zachować jednokrotność Stop i obsłużyć zastąpienie zadania.
- **Potwierdzone.** [stream.rs](../src-tauri/src/stream.rs#L247) po `[DONE]` ustawia flagę i kontynuuje czytanie. W sztucznym strumieniu, który nie kończył ciała HTTP, klient po 250 ms nadal czekał. Zakończyć odczyt na `[DONE]`. Po samym `finish_reason` nadal przyjmować końcowe statystyki. Zachować obsługę wolnego przetwarzania długich promptów bez globalnego limitu czasu.
- **Potwierdzone przez IPC.** W [czacie](../src-tauri/src/commands/chat.rs#L164) i [agencie](../src-tauri/src/commands/chat/agent.rs#L17) rejestracja anulowania następuje po przygotowaniu pytania. W tym czasie [UI](../frontend/src/app/features/chat/chat.component.ts#L877) może wysłać Stop i zignorować wynik `false`. Rejestrować operację przed pierwszym oczekiwaniem, sprawdzać anulowanie między kosztownymi etapami i obsłużyć `false` w UI. W próbie z opóźnioną odpowiedzią o kontekst modelu komenda Stop zwróciła `false`. Po zwolnieniu opóźnienia do serwera trafiło żądanie i w bazie powstała pełna odpowiedź.
- **Potwierdzone.** W [single.rs](../src-tauri/src/single.rs#L33) zajęta blokada i brak pliku portu dały decyzję `First`. Symulowałem okno czasowe pomiędzy założeniem blokady a opublikowaniem portu. W takim stanie możliwość pokazania okna i prawo do uruchomienia harmonogramu muszą być rozdzielone. Ponowić próbę pokazania okna, a drugi proces dopuścić do bazy i zadań dopiero po uzyskaniu blokady.

### 5. Błąd zapisu ustawień nie powinien zmieniać działającej konfiguracji

W [ConfigStore::update](../src-tauri/src/config.rs#L583) najpierw zmienia się obiekt używany przez aplikację. W teście z niedostępnym plikiem tymczasowym zapis zwrócił błąd, lecz odczyt ustawień pokazał już nowy model. Modyfikować kopię, publikować ją po udanym zapisie i przewidzieć wycofanie zmian powiązanych wpisów magazynu systemowego. Dodatkowo [list_sessions i get_messages](../src-tauri/src/commands/sessions.rs#L7) zastępują błędy pustymi listami. Zachować ostatni poprawny widok i pokazać „Nie udało się odczytać historii” z możliwością ponowienia.

## Obsługa wielu modeli i serwerów

**Najbardziej użyteczna nowa funkcja to profil możliwości przypisany do pary serwer–model.** Dzisiaj [profil połączenia](../src-tauri/src/config.rs#L104) pamięta serwer, klucz, model i dwa limity. Rozmowa pamięta nazwę modelu. Historia ostatnich modeli, część ustawień generacji i aktualny serwer są wspólne. Model identyfikowany jako `local` na dwóch serwerach może w praktyce oznaczać dwa zupełnie inne zestawy możliwości. Również ten sam model uruchomiony z innym szablonem lub parserem może zachowywać się inaczej.

### Co pokazały osobne próby klientów

Zbudowaną aplikację połączyłem z lokalnymi atrapami A i B. Obserwowałem żądania generowane przez klienta. Poniższe nazwy służyły jako wejście do logiki lLLM. Nie są wynikami ocen jakości tych modeli.

| Scenariusz | Zaobserwowane zachowanie | Co zmienić |
|---|---|---|
| A odpowiada na listę modeli dopiero po zmianie profilu na B | Po prawidłowej liście B zapisano listę A przy aktywnym adresie B | Dodać numer rewizji połączenia. Odrzucać spóźnione odpowiedzi w Rust i w UI. Oddzielić listę serwera od historii wyboru |
| Serwer przyjmuje wyłącznie tekst | W czacie z wyłączonym agentem i włączoną pamięcią klient wysłał `remember`, `recall`, `forget`. Atrapa odrzuciła `tools` i odpowiedź nie powstała | Rozdzielić dołączanie wybranych notatek od narzędzi zarządzania pamięcią. Oferować tryb czysto tekstowy |
| Serwer nie obsługuje `stream_options` | Próba tekstowa z `include_usage` skończyła się błędem bez ponowienia | Przy jednoznacznym odrzuceniu opcjonalnego pola zapewnić pojedyncze ponowienie bez niego i zapamiętać decyzję dla profilu |
| Qwen3.6-27B, Qwen3-Coder przy globalnym `high` | Oba wysłały `top_k=20`, pominęły nieprzewidziane dla nich `high` | Zachować reguły rodzin jako wartości sugerowane. Dodać wybór rodziny dla aliasu i wyłączenie niestandardowego próbkowania |
| Qwen4-35B przy `high` | `top_k=20` i poziom w polu głównym oraz w parametrach szablonu | Umożliwić wybór sposobu przekazania poziomu dla konkretnego serwera |
| Llama-3.3, DeepSeek-R1, Mistral, gpt-oss-20b i alias-coder przy `high` | Wszystkie otrzymały identyczne pole `reasoning_effort=high` | Dla profilu o nieznanej obsłudze pozostawić ustawienie domyślne. Pozwolić użytkownikowi jawnie wybrać poziom lub sposób sterowania |

Powiązane miejsca w kodzie to [odświeżanie listy](../src-tauri/src/commands/settings.rs#L27), [stan połączenia](../frontend/src/app/core/connection.model.ts#L99), [wybór trybu wysyłania](../frontend/src/app/features/chat/chat.component.ts#L850), [narzędzia](../src-tauri/src/mcp_client.rs#L838) i [serializacja żądania](../src-tauri/src/client.rs#L144). Do dobrych istniejących rozwiązań należą obsługa różnych kształtów informacji o kontekście, parsery Qwen, Hermes i Mistral, rozdzielanie pól rozumowania oraz testy fragmentacji SSE.

### Jak zaprojektować profile

1. **Połączenie.** Stabilny `profileId`, adres i opcjonalne operacje administracyjne. Rozmowa może być przypięta do profilu albo świadomie podążać za globalnym wyborem. To samo ustawienie dla harmonogramu, który obecnie pobiera [globalny model w momencie startu](../src-tauri/src/commands/chat/scheduled.rs#L61). Jeśli model zniknął, pokazać wybór zamiennika. [Automatyczną podmianę](../frontend/src/app/app.ts#L128) ograniczyć do nowych rozmów bez wyraźnego wyboru.
2. **Możliwości modelu.** Oddzielne ustawienia dla tekstu, obrazów, narzędzi, sposobu sterowania rozumowaniem, przekazywania go między krokami, dopuszczonych parametrów próbkowania, okna kontekstu i zwracania statystyk. Rozróżnić „nie sprawdzono”, „działa” i „nieobsługiwane”. Pokazać źródło ustalenia — konfiguracja ręczna, test, dane serwera lub sugestia na podstawie nazwy. Ręczna zmiana wygrywa.
3. **Test zgodności.** Obok „Testuj połączenie” dodać uruchamiany na żądanie test krótkiej odpowiedzi, streamingu, zwrotu statystyk, pojedynczej funkcji z wymyślonym wynikiem i opcjonalnie małego obrazu. Każdy test osobno pokazuje wynik. Przyjęcie HTTP 200 samo w sobie nie potwierdza działania opcji. Nie uruchamiać narzędzi systemowych podczas diagnozy.
4. **Spójność wywołania.** Zamrozić profil, model i budżet na początku tury. Stosować je też przy odczycie metadanych i ponowieniu. Aktualizować możliwości po zmianie serwera, przeładowaniu modelu lub zmianie szablonu. [Pamięć pozytywnych wyników](../src-tauri/src/context.rs#L44) nie ma dziś terminu ważności, co może dać stare okno po przeładowaniu poza aplikacją.
5. **Powtórzenia ograniczyć do przewidywalnych błędów.** Po częściowym strumieniu zachować tekst i zaoferować kontynuację. Po rozpoczęciu operacji narzędzia nie odtwarzać automatycznie całego zadania. Gdy niezbędna funkcja, np. wizja, jest niedostępna, pokazać wybór innego modelu lub OCR zamiast usuwać załącznik z żądania.

### Porównanie, które rzeczywiście pomaga wybrać model

Wersje odpowiedzi są dobrym punktem wyjścia. Rozszerzyłbym [menu porównania](../frontend/src/app/features/chat/versions.model.ts#L60) na zapisane pary profil–model i pokazał pod każdą odpowiedzią faktyczny profil, model, czas do pierwszego tokenu, całkowity czas, zużycie wejścia i wyjścia oraz zakończenie przez limit. Porównanie powinno zapamiętać treść pytania, fragmenty z bazy wiedzy i wersję plików. Jeżeli mniejszy model wymaga skrócenia danych, użytkownik powinien widzieć różnicę. Dla porównania agenta najlepiej odtwarzać wcześniej zapisane wyniki narzędzi lub używać odrębnych kopii projektu, aby drugie wykonanie nie powtórzyło zmian pierwszego.

Dla jednego serwera mieszczącego w pamięci jeden model zastosowałbym kolejkę porównań z widocznym oczekiwaniem na zmianę modelu. Dla niezależnych serwerów dopuszczałbym równoległość. Automatyczne generowanie tytułu powinno mieć niższy priorytet niż kolejna wiadomość użytkownika. Przydatny będzie też lokalny zestaw kilkunastu własnych zadań z weryfikowalnym wynikiem do porównań po zmianie modelu, kwantyzacji lub szablonu.

## Przykład pomiaru dla jednego profilu — Gemma 4

**Na sprawdzonym serwerze warto zaoferować „Domyślne / Wyłączone / Włączone”.** Ogólne poziomy `low`, `medium`, `high` zostały przyjęte przez API. W wykonanej próbie dopiero jawne włączenie myślenia w szablonie zmieniło odpowiedź i wygenerowało osobny strumień rozumowania.

Pytanie kontrolne dotyczyło najmniejszej liczby dodatniej dającej reszty 4, 1 i 6 przy dzieleniu odpowiednio przez 7, 9 i 11. Sprawdziłem wynik przez przeszukanie liczb od 1 do 693. Oczekiwana odpowiedź to 424. Dla każdej próby temperatura wynosiła 0, `top_p` 0,95 i limit odpowiedzi 1200 tokenów. Pytanie wysłałem bezpośrednio do API, bez promptu aplikacji.

| Wariant | Odpowiedź | Tokeny wejścia / wyjścia | Znaki osobnego rozumowania | Czas całego żądania |
|---|---:|---:|---:|---:|
| Domyślny | 301 | 61 / 4 | 0 | 417 ms |
| `enable_thinking=false` | 301 | 61 / 4 | 0 | 94 ms |
| `reasoning_effort=low` | 301 | 61 / 4 | 0 | 92 ms |
| `reasoning_effort=medium` | 301 | 61 / 4 | 0 | 92 ms |
| `reasoning_effort=high` | 301 | 61 / 4 | 0 | 89 ms |
| `enable_thinking=true` | **424** | 64 / 1062 | 2321 | 15 129 ms |

To pojedyncze próby w podanej kolejności, z możliwym wpływem rozgrzania i pamięci podręcznej. Nie wyznaczają wzrostu jakości dla wszystkich pytań. Pokazują, czemu warto pozostawić szybki wariant i umożliwić ponowienie trudnego pytania z myśleniem. Zwykły test mnożenia 17 × 23 przeszedł na wszystkich czterech poziomach z zerową długością rozumowania. Sama poprawność tego mnożenia nie weryfikuje obsługi parametru.

**Zmiana w kodzie.** [model_family.rs](../src-tauri/src/model_family.rs#L21) wyróżnia Qwen. [effort.ts](../frontend/src/app/features/chat/effort.ts#L17) ponownie rozpoznaje rodzinę w UI. [client.rs](../src-tauri/src/client.rs#L144) mapuje `none` na `enable_thinking=false`, a inne poziomy wysyła jako `reasoning_effort`. Dopisanie słowa „on” do listy poziomów w ustawieniach nie wystarczy. Dla aktywnego profilu Gemmy w trybie włączonym potrzebne jest pole

```json
{ "chat_template_kwargs": { "enable_thinking": true } }
```

W trybie wyłączonym wartość powinna być `false`, a w domyślnym należy pominąć pole. Wystarczy jedna funkcja w Rust wyliczająca możliwości profilu, przekazywane do interfejsu wraz z typem sterowania. Kluczem profilu powinny być serwer i identyfikator modelu, z ręcznym nadpisaniem dla aliasów. Nie wymuszałbym tego ustawienia dla wszystkich serwerów i modeli o podobnej nazwie. Osobno ustawiłbym szybki profil dla tytułów i streszczeń.

**Narzędzia.** W próbie z klientem Rust, polskim promptem środowiska, tym samym pytaniem o godzinę i stałym wynikiem zegara sprawdziłem po dwa kroki w czterech wariantach. Lista 12 narzędzi z `AgentTools::new` i samo `get_local_time` dały za każdym razem prawidłowe wywołanie oraz końcową godzinę 16:37. Przy wyłączonym myśleniu pierwszy prompt kosztował 2092 wobec 894 tokenów, przy włączonym 2090 wobec 892. **Różnica to 1198 tokenów w każdym z dwóch kroków.** To podzbiór dostępnych narzędzi. Pełny zestaw z MCP może być inny. Liczby opisują rozmiar promptu, nie oszczędność czasu na serwerze z cache.

Dodałbym zestawy narzędzi wybierane przez asystenta lub rozmowę, np. „Dokumenty”, „Kod”, „Pełny”. Zawsze widać, co jest aktywne. Przy chęci rozszerzenia zestawu użytkownik może to zrobić w bieżącym zadaniu. Poza redukcją kosztu sprawdzałbym odsetek poprawnie ukończonych zadań, w tym tych, do których potrzeba nieoczywistego narzędzia.

**Pozostałe próby.** Polski czat, odczyt czasu oraz wyszukanie hasła w tymczasowym podfolderze z polskimi znakami zadziałały. Model wykonał dwa `list_directory` i jedno `read_file`. Dodatkowo bezpośrednio w API poprawnie odczytał wszystkie cztery pola z [testowego PNG](../src-tauri/ocr-models/test-pl.png) w 5,56 s. To daje podstawę do trybu „Odczytaj obraz modelem” obok lokalnego OCR. Zachowałbym OCR jako domyślną metodę indeksowania skanów.

## Interfejs i stan rozmowy

### Zamknięcie panelu gubi oczekującą wiadomość

**Odtworzone w WebView2.** Otworzyłem dwie rozmowy obok siebie. W pierwszej uruchomiłem wolną odpowiedź i wpisałem kolejną wiadomość do kolejki. Po zamknięciu panelu i powrocie do tej rozmowy nie było widać strumienia, Stop ani kolejki. Backend dokończył odpowiedź o długości 3600 znaków. Wiadomość z kolejki nie dotarła na serwer i nie wróciła do pola tekstowego.

[RepliesModel](../frontend/src/app/features/chat/replies.model.ts#L15) oraz [MessageQueue](../frontend/src/app/features/chat/queue.model.ts#L26) należą do komponentu panelu. [Przy niszczeniu](../frontend/src/app/features/chat/chat.component.ts#L1074) znika subskrypcja i oznaczenie trwającej pracy. Przenieść aktywne odpowiedzi, bufory, karty i kolejki do wspólnego serwisu z kluczem `sessionId` i identyfikatorem konkretnego uruchomienia. Panel odpowiada za przewijanie, zaznaczenie i edycję. Na początek można zablokować bezgłośne zamknięcie panelu z kolejką i zaproponować przywrócenie szkicu. Docelowo zamknięcie panelu powinno tylko zmieniać widok.

### Trzy błędy zwykłego czatu

Każdy z poniższych przypadków odtworzyłem przy wyłączonym agencie, internecie i pamięci. Przy domyślnej pamięci aplikacja może korzystać ze ścieżki agenta, co maskuje część błędów.

| Czynność | Co się stało | Przyczyna i rozwiązanie |
|---|---|---|
| „Rozgałęź” zaraz po odpowiedzi | Błąd `message … is not in session`. Po odświeżeniu ta sama operacja utworzyła drugą rozmowę | [Lokalne ID](../frontend/src/app/features/chat/chat.model.ts#L15) jest czasem w ms. [fork](../frontend/src/app/features/chat/chat.component.ts#L830) przekazuje je do bazy, która przydzieliła ID 1 i 2. Zdarzenie zakończenia powinno przekazać właściwe ID, ewentualnie odświeżyć historię |
| „Porównaj” A z B | Baza zapisała B, tekst wygenerował B, nagłówek pokazał A | [Obsługa zakończenia](../frontend/src/app/features/chat/chat.component.ts#L1028) czyta bieżący model panelu. Zwrócić faktyczny model i profil w wyniku. Nie przełączać modelu sesji bez wyboru wersji |
| Wyłączenie „Streaming odpowiedzi” | W ustawieniach `false`, w żądaniu `true`, fragmenty widoczne na żywo | [Przełącznik](../frontend/src/app/features/settings/settings.component.html#L1028) zapisuje wartość. Zarówno [czat](../src-tauri/src/commands/chat.rs#L179), jak i [agent](../src-tauri/src/commands/chat/agent.rs#L220) wymuszają strumień. Usunąć martwy przełącznik albo wdrożyć „Pokazuj tekst w trakcie generowania”. Obsługę transportu JSON bez SSE potraktować osobno |

**Dalsze usprawnienia UI.** W ustawieniach jest 16 sekcji. Dodać wyszukiwarkę po nazwach opcji, podział na codzienne i zaawansowane oraz podsumowanie aktywnych ustawień w rozmowie. Przy oczekiwaniu pokazywać etap potwierdzony przez klienta — przygotowanie dokumentu, oczekiwanie na serwer, wywołanie narzędzia lub zgodę. Zachować obecne skróty, tryb wysokiego kontrastu, układ paneli i ładowanie wierszy listy partiami.

## Dokumenty, pamięć i budżet kontekstu

- **Jednoznaczne źródła.** Dwa pliki `Alpha/README.md` oraz `Beta/README.md` z innymi kodami produktów zostały zindeksowane poprawnie. W [wynikach](../src-tauri/src/knowledge.rs#L589) oba stały się `README.md`, w prompcie miały to samo oznaczenie części 1/1, a [lista](../src-tauri/src/knowledge.rs#L230) pokazała jeden plik z dwiema częściami. Zwracać stabilny identyfikator dokumentu, nazwę bazy, możliwie krótką unikatową ścieżkę względną i numer fragmentu. Kliknięcie cytatu powinno otwierać dokładny fragment użyty w tej odpowiedzi, nawet po aktualizacji indeksu.
- **Świeżość danych.** [Odświeżanie](../src-tauri/src/commands/knowledge.rs#L66) działa w tle z interwałem 10 minut. Pierwsze pytanie może trafić na poprzednią treść. Dodać czas ostatniego udanego indeksowania, informację o niedostępnych źródłach i opcję „Odśwież przed odpowiedzią”. Porównać jakość obecnego FTS5 i BM25 na polskich odmianach, numerach, nazwach funkcji i synonimach. Oceniać, czy poprawny fragment znalazł się w pierwszych pięciu oraz czy odpowiedź wskazała właściwy dokument. Dopiero potem rozważyć opcjonalne wyszukiwanie semantyczne.
- **Za duża ostatnia tura.** W teście [fit_history](../src-tauri/src/context.rs#L72) dla okna 8192 i rezerwy 2048 zwróciło bez ostrzeżenia historię o szacunku 10 004 przy budżecie 6144. Test wykorzystał 30 tys. powtórzonych znaków i mierzył wewnętrzny estymator, a nie rzeczywistą tokenizację. Zachowanie ostatniego pytania jest słuszne. Zwracać osobno nadmiar po skróceniu i zaoferować wybór — fragmenty, mniejszy limit odpowiedzi, inny model. Budżet powinien obejmować prompt systemowy, narzędzia, obrazy, historię, dokumenty i odpowiedź.
- **Kompaktowanie.** [summary_prompt](../src-tauri/src/compact.rs#L75) ogranicza pojedynczą wiadomość, ale całość może nadal przekraczać okno po przełączeniu na mniejszy model. Dzielić podsumowanie na partie mieszczące się w oknie i zapisać je po sukcesie. Zachować listę decyzji, otwartych kwestii i wskazań plików. [Pobieranie załączników](../src-tauri/src/db.rs#L1294) obejmuje również stare dane sprzed podsumowania. Pobierać treści dla zachowanych ID, bez wyłączania wyszukiwania w starszych dokumentach.
- **Załączniki.** [Angular](../frontend/src/app/features/chat/attachments.model.ts#L55) przygotowuje całe pliki w pamięci, a kontrola i wysyłka osobno wywołują przygotowanie po stronie Rust. OCR ma własny cache czterech skanów. Warto sprawdzić rozmiar przed `arrayBuffer()`, ograniczyć równoległość i przenosić dalej identyfikator raz przygotowanego pliku. Zarezerwować miejsce w kolejce przed odczytem. Dzisiejsze `restore()` obcina nadmiar ponad 10 plików bez komunikatu.
- **Pamięć.** Rozdzielić wpisy globalne, projektowe i wyłączone w danej rozmowie. Dać użytkownikowi wgląd w notatki dołączone do najbliższego żądania i historię zmian wpisu. [Tryb tylko do odczytu](../src-tauri/src/readonly.rs#L6) dopuszcza `remember`. [Zapamiętywanie](../src-tauri/src/memory.rs#L154) zastępuje wpis pod tym samym identyfikatorem. Warto jawnie pokazać tę różnicę w UI i pozwolić wyłączyć zapisy pamięci zwłaszcza dla harmonogramu.

## Agent, MCP i wydajność

**Gdzie już jest dobrze.** Zachowałbym oddzieloną od HTTP [pętlę agenta](../src-tauri/src/agent.rs#L287), obsługę odmowy i wyniku każdego narzędzia, wykrywanie zapętlenia, [sprawdzenie po zmianach](../src-tauri/src/check.rs#L52), podzadania, podgląd różnic i Git worktree. Aplikacja ma też przydatny inspektor, testy integracji z oknem i wydzielony odczyt bazy do wyszukiwania. Pomiar 384 ms na otwarcie 1000 wiadomości nie uzasadnia przepisywania UI.

| Obszar | Następna zmiana | Jak ją zmierzyć |
|---|---|---|
| Długie zadania | Prowadzić zapis przebiegu po każdym ukończonym kroku, w tym powiązania z kopią plików. Dziś [store_run](../src-tauri/src/commands/chat/agent.rs#L341) działa na końcu. Po restarcie pokazać co wykonano, bez automatycznego powtórzenia zmian | Zamknąć testową kopię po zmianie pliku, przed odpowiedzią. Po restarcie użytkownik widzi wykonany krok i może przejrzeć zmiany |
| Koszt pracy | Obok istniejącego limitu kroków, domyślnie 0, pokazywać łączny czas i tokeny całego zadania. Umożliwić pauzę po przekroczeniu budżetu, również dla podzadań | Jedno zadanie z kilkoma narzędziami, podzadaniem i kontrolą projektu ma jedno podsumowanie, bez podwójnego liczenia |
| MCP | [McpPool::tools](../src-tauri/src/mcp_client.rs#L541) trzyma wspólną blokadę podczas łączenia i pobierania listy. Wywołanie z pustą listą wykonuje też `retain`. Rozdzielić aktualizację konfiguracji od wybierania narzędzi, użyć współdzielonego łączenia per serwer i obsłużyć Stop podczas startu | Dwa panele, jeden serwer wolny, drugi szybki. Czat z samą pamięcią nie czeka na MCP i nie wymusza ponownego łączenia |
| Inspektor | [Outcome](../src-tauri/src/inspect.rs#L59) przypisuje 200 także anulowaniu sprzed nagłówków. Rozdzielić status HTTP, stan operacji i powód zakończenia. Skracać obrazy przed budową pełnego JSON pod blokadą | Stop przed nagłówkami ma brak statusu HTTP. Porównać szczyt pamięci dla 10 zdjęć |
| Statystyki | [usage_rows](../src-tauri/src/db.rs#L1217) czyta aktywne wiadomości. [Kontynuacja](../src-tauri/src/commands/chat.rs#L267) nadpisuje statystyki. Rozdzielić „Widoczną historię” od „Wykonanych generacji” i sumować każdą próbę raz | Zmiana wersji A/B nie zmienia zużycia historycznego. Kontynuacja i ponowienie są liczone oddzielnie |
| Kopie i przenoszenie | [Eksport JSON](../src-tauri/src/backup.rs#L212) obejmuje wiadomości, załączniki, streszczenia, ustawienia i pamięć. Pomija m.in. inne wersje odpowiedzi, harmonogramy i definicje baz. ZIP obejmuje bazę SQLite. Pokazać różnice przed wyborem i dodać weryfikację odtworzenia w tymczasowej bazie | Dwie wersje, załącznik, zadanie i baza wiedzy. Raport po imporcie wymienia przywrócone i pominięte elementy |
| Duże dane | [Eksport](../src-tauri/src/commands/data.rs#L42) buduje strukturę i osobny bufor całego JSON. Wprowadzić spójny odczyt, strumieniowy zapis do pliku tymczasowego z postępem, obsługą przerwania i końcową podmianą | Mierzyć pamięć całego procesu Rust i WebView2 na rozmowach z plikami oraz jednoczesne pisanie podczas kopii |

## Co uprościć, co zostawić na później

1. Usunąć automatyczne `cargo clean`, nieskuteczny przełącznik streamingu i zdublowane reguły rodzin modeli. Zastąpić powtarzające się odczyty całej historii zapytaniami o potrzebne wiersze. Na przykład [generator tytułów](../src-tauri/src/commands/chat/agent.rs#L426) wczytuje wszystkie wiadomości, żeby ustalić, czy właśnie zakończono pierwszą wymianę.
2. Dzielić duże moduły przy zmianach funkcjonalnych. Z [db.rs](../src-tauri/src/db.rs) najpierw wydzielić wersje i kopie plików. Z [chat.component.ts](../frontend/src/app/features/chat/chat.component.ts) wydzielić obsługę aktywnych odpowiedzi i kompozytora. Zastąpić listę [PANE_KEYS](../frontend/src/app/core/app-state.ts#L55) jawnym stanem panelu. Ustawienia dzielić według sekcji. Zachować typy `ts-rs` i rozszerzyć test IPC o rzeczywiste argumenty, odpowiedzi i błędy.
3. Dodać szybki profil kompilacji do testów okienkowych i kontrolę zgodności wersji EXE ze źródłami. Przy tym przeglądzie na początku w katalogu była wersja 1.6.1. Testy okna wykonałem po zbudowaniu 1.6.5. Zastąpić `ping` jako zegar w testach procesów niezależnym lokalnym procesem testowym.
4. Odłożyć migrację frameworka, obowiązkową bazę wektorową i nowe integracje wymagające pobierania dużych modeli. Najpierw mierzyć przypadki pogarszające komfort — zmiana profilu podczas odpowiedzi, cztery panele, wolny MCP, obrazy, skany i odzyskanie pracy po restarcie.

[Plan wdrożenia dla Opusa](PLAN-OPUS-1.6.5.md) rozpisuje kolejność prac i kryteria odbioru. [Próby odtworzeniowe](ANALIZA-1.6.5-proby.md) zawierają kod oraz scenariusze do przeniesienia do testów.
