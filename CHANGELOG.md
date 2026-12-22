# Zmiany w lLLM

Sekcja `## <wersja>` trafia do `latest.json` przy `npm run installer` i pokazuje się po aktualizacji w oknie „Co nowego”.

## 1.9.1

- **Przycisk „Włącz tryb w projekcie”** — pojawia się w pustej rozmowie, gdy w innej rozmowie o tym samym folderze tryb jest włączony. Nic nie włącza się samo, a „Pełny dostęp” się nie przenosi.
- **Mniej zbędnych pytań „w projekcie”** — `npm create -y vite`, `npm ping`, odczyt wybranych ustawień npm i `curl` czytający z serwera na tym komputerze (localhost, port od 1024) przechodzą bez pytania.
- **`read_file` od wybranej linii** — argumenty `offset` i `limit`, więc model nie potrzebuje PowerShella, żeby obejrzeć dalszy fragment pliku.

## 1.9.0

- **Tryb „Autonomiczny w projekcie”** — agent bez pytania czyta i zapisuje pliki w folderze projektu, uruchamia typowe polecenia (instalacja pakietów, testy, build, serwer deweloperski, git do odczytu i commit) i korzysta z serwerów MCP oznaczonych jako zaufane. Pyta przy zapisie poza folderem, usuwaniu wielu plików, nieznanym poleceniu, sterowaniu komputerem i narzędziach internetowych. To nie jest izolacja: skrypt uruchomiony dozwolonym poleceniem może sięgnąć dalej. Reguły „Blokuj” mają pierwszeństwo.
- **„Pełny dostęp”** — nowa nazwa dotychczasowego trybu autonomicznego; działa jak wcześniej, na całym komputerze i po potwierdzeniu.

## 1.8.0

- **Przycisk narzędzi przy polu pisania** — obok „Dołącz” (np. „MCP 2/5”): serwery MCP tej rozmowy, przeniesione z menu trybu, oraz wbudowane narzędzia do wyłączenia osobno: Git, Procesy w tle, Zarządzanie serwerami MCP, Podzadania, Sterowanie komputerem i Pamięć. Wyłączonej grupy model nie dostaje i nie czyta o niej w prompcie, więc każde pytanie jest krótsze. Wybór zapisuje się przy rozmowie, nowa rozmowa zaczyna od ostatniego, gałąź i podzadanie go dziedziczą.
- **Lista serwerów w rozmowie jest aktualna** — po dodaniu, usunięciu albo wyłączeniu serwera w Ustawienia → MCP rozmowa widzi zmianę po zamknięciu okna, a nie dopiero po restarcie programu.
- **Wywołania MCP w jednej linijce** — w rozmowie zostaje „MCP · serwer · narzędzie” ze statusem i czasem; argumenty i wynik są po kliknięciu. Błąd i prośba o zgodę są widoczne od razu.
- **Okno kontekstu według serwera** — gdy w ustawieniach lub profilu jest więcej, niż serwer faktycznie mieści, lLLM liczy według serwera i skraca albo kompaktuje rozmowę, zanim serwer ją odrzuci. Mniejsza wartość z ustawień nadal obowiązuje. TabbyAPI, które nie podaje okna na liście modeli, jest pytane o załadowany model.

## 1.7.3

- **Instalator roboczy bez UAC:** `npm run installer -- --user` buduje `lLLM_<wersja>_x64-setup-user.exe` — instalacja dla bieżącego użytkownika w `%LOCALAPPDATA%\lLLM` (tam leżą też dane), bez zgody administratora. Zwykły instalator nadal jest dla wszystkich użytkowników.

- **Podzadania czytają z serwerów MCP** — tryb tylko do odczytu (także podzadania, które domyślnie tylko czytają) odrzucał wszystkie narzędzia MCP, więc podzadanie czytało z dysku nieaktualne pliki zamiast bieżących danych z serwera. Teraz używa tych narzędzi z serwerów wybranych w rozmowie, które serwer sam oznaczył jako tylko do odczytu (`readOnlyHint`, bez `destructiveHint`). Pozostałe narzędzia MCP nadal są zablokowane, a zaufanie do serwera i pytania o zgodę działają jak dotąd. Opis `delegate_task` i notatka trybu odczytu mówią modelowi, co podzadanie może, a czego nie.
- **Wartości argumentów zgodne ze schematem narzędzia** — gdy model przekaże wartość jako tekst, program zamienia ją tylko tam, gdzie to jednoznaczne: `True`/`false` na prawdę/fałsz dla pola logicznego, liczbę zapisaną tekstem na liczbę oraz tekst będący dokładnie JSON-em tablicy lub obiektu (także w bloku kodu lub z jednym dodatkowym cudzysłowem) na tablicę lub obiekt. Zepsutych nawiasów nie zgaduje: wartość idzie dalej bez zmian i serwer odpowiada własnym komunikatem z miejscem błędu.

## 1.7.2

- **Włączanie i wyłączanie serwerów MCP** — w Ustawienia → MCP przełącznik „Włączony” przy wybranym serwerze (zapisuje się od razu, bez „Zapisz”). Wyłączony serwer zachowuje ustawienia, ale nie uruchamia się w żadnej rozmowie i nie dokłada narzędzi do promptu; na liście jest przygaszony z dopiskiem „wył.”, nie liczy się do „x z y połączonych” (licznik pokazuje osobno „Wyłączone: n”) i nie jest testowany przy „Odśwież wszystkie”. Plik JSON (edytor, eksport, import) zapisuje to jako `"disabled": true`. Agent nie może włączyć serwera, który wyłączono, ani wyłączyć go sam.
- **Zależność od wyboru w rozmowie** — wybór „Serwery MCP” w menu trybu rozmowy (1.7.1) dotyczy tylko serwerów włączonych w ustawieniach: wyłączony tam serwer jest poza wszystkimi rozmowami i nie ma go na liście w menu rozmowy.

## 1.7.1

- **Zrzut ekranu nie kasuje już pamięci podręcznej serwera** — zrzut z narzędzia jest wiadomością „od użytkownika” dodawaną przez agenta. Program liczył go jak nowe pytanie i przestawał odsyłać modelowi jego dotychczasowe myślenie, więc serwer przeliczał cały prompt od nowa (w jednej rozmowie: 80 tys. tokenów, ok. 26 s czekania). Teraz myślenie z kroków tej odpowiedzi zostaje.
- **Serwery MCP wybierane dla rozmowy** — w menu trybu nowa sekcja „Serwery MCP”: przełącznik przy każdym zapisanym serwerze. Wyłączony serwer się nie uruchamia, a jego narzędzia nie trafiają do promptu (cztery nieużywane serwery to było ok. 21 tys. z 48 tys. tokenów pierwszego pytania). Wybór zapisuje się przy rozmowie i nie zmienia się sam, żeby serwer modelu mógł trzymać początek promptu w pamięci; po ręcznej zmianie przelicza go raz od nowa. Model dostaje w prompcie informację, które serwery są wyłączone. Nowa rozmowa zaczyna od ostatniego wyboru, starsze rozmowy mają włączone wszystkie serwery, jak dotąd; gałąź i podzadanie dziedziczą wybór. Sekcji nie ma w czacie bez agenta ani przy „Mniej narzędzi”.
- **Nowa rozmowa bez poprzedniego projektu** — „Nowy czat” (Ctrl+N, przycisk w panelu, szybkie pytanie) zaczyna bez folderów poprzedniej rozmowy; wcześniej projekt zostawał podpięty.

## 1.7.0

- **Start bez białego okna** — okno pokazuje się od razu na swoim miejscu i w swoim rozmiarze, już z narysowaną aplikacją (dotąd przez chwilę widać było biały prostokąt na środku ekranu, który potem przeskakiwał na miejsce).
- **Przywracanie z kopii** — Ustawienia → Dane → „Przywróć z kopii…”: wybierasz plik ZIP kopii, okno pokazuje jej datę i liczbę rozmów, a po potwierdzeniu program uruchamia się ponownie na danych z kopii. Obecna baza nie znika — zostaje obok jako `lLLM.db.before-restore-…`. Plik, który nie jest kopią albo jest uszkodzony, jest odrzucany przed czymkolwiek. Ustawienia, klucze i notatki pamięci zostają bez zmian, a zadania zaplanowane z kopii czekają wyłączone, aż je włączysz.
- **Mniej narzędzi** — nowy przełącznik w menu trybu rozmowy (i ustawienie asystenta w Ustawienia → Asystenci): agent dostaje tylko pliki, wyszukiwanie, polecenia i plan, bez git, procesów w tle, serwerów MCP i podzadań. Definicje narzędzi, które model czyta przy każdym pytaniu, są prawie o połowę krótsze, a serwery MCP w takiej rozmowie się nie uruchamiają — to może pomóc małym modelom lokalnym, które gubią się przy długiej liście narzędzi. Domyślnie wyłączone. Gałąź rozmowy zachowuje to ustawienie.
- **Przerwana praca agenta nie znika** — każdy krok agenta (wywołanie narzędzia i jego wynik) zapisuje się od razu. Gdy program zostanie zamknięty albo padnie w trakcie odpowiedzi, przy następnym starcie rozmowa pokazuje kroki, które się wykonały, oznaczenie „Odpowiedź przerwana” i zmiany plików z tej odpowiedzi („Pokaż zmiany”, „Cofnij”). Nic nie jest powtarzane samo — żeby dokończyć, wystarczy poprosić.
- **Polecenia, które o coś pytają** — agent wie, że `run_command` nie odpowiada na pytania programów (kreatory, „Continue? y/n”): podaje odpowiedzi w opcjach (`--yes`, `--template`, pusty folder), a gdy nie wie, co wybrać, pyta użytkownika i po odpowiedzi uruchamia polecenie ponownie — zamiast oddawać całą instalację do ręcznego wykonania.
- **Duże załączniki** — plik ponad 50 MB jest odrzucany od razu, bez wczytywania go do pamięci okna; kilka plików naraz czyta się po dwa, a reszta czeka w kolejce (kafelki widać od razu).
- **Stan bazy wiedzy** — Ustawienia → Wiedza pokazują, kiedy baza była sprawdzona, czy ostatnie odświeżanie się nie powiodło i które foldery są teraz niedostępne (na przykład odłączony dysk: odczytane pliki zostają, a po powrocie nie są czytane od nowa). Baza odświeża się tylko raz naraz; gdy czyta się w tle, przycisk „Poczekaj na odczyt” czeka na koniec, a czat mówi, że pytanie korzysta z poprzedniego stanu.
- **Cytaty z dokumentów o tej samej nazwie** — dwa pliki `README.md` z różnych folderów bazy wiedzy są osobnymi źródłami: model dostaje ich ścieżki, a „Fragmenty z:” dopisuje folder. Dokument zmieniony od czasu pytania jest oznaczony „zmieniony później”, a „Pokaż użyte fragmenty” pokazuje dokładnie to, co dostał wtedy model.
- **Kompaktowanie po zmianie na mniejszy model** — długa rozmowa streszcza się w częściach, z których każda mieści się w oknie modelu (czat pokazuje „część n z m”); streszczenie zapisuje się dopiero po ostatniej części, więc błąd zostawia poprzednie streszczenie i całą historię. Pliki z wiadomości już streszczonych nie są wczytywane przy każdym pytaniu.
- **Za duże pytanie nie przechodzi po cichu** — gdy pytanie nie mieści się w kontekście modelu nawet bez starszych wiadomości, czat pokazuje, ile brakuje i ile kosztuje każda część (prompt systemowy, obrazy, rozmowa i pliki, miejsce na odpowiedź), oraz co można zrobić: skrócić pytanie, zmniejszyć długość odpowiedzi, dodać plik do bazy wiedzy albo wybrać model z większym kontekstem. Takie uwagi (także o pominiętych starszych wiadomościach) zostają pod odpowiedzią do następnego pytania, zamiast znikać razem z jej końcem.
- **Sprawdź model** — w Ustawienia → Połączenie przycisk obok „Odśwież listę” zadaje serwerowi kilka krótkich pytań i pokazuje dla każdego parametru, co wysłano, co wróciło i czy działa: liczby tokenów, wyłączanie myślenia, narzędzia, obrazy. Nic nie jest zapamiętywane bez potwierdzenia: wynik przyjmujesz przyciskiem „Przyjmij” albo ustawiasz ręcznie, a „Zapomnij ustalenia” wraca do domyślnego zachowania. Zapamiętane ustalenia działają od razu: program nie wysyła tego, co nie działa, a w menu trybu nie proponuje wyłączenia myślenia, jeśli to nie działa.
- **Szybsze tytuły rozmów** — przy modelach, które pozwalają wyłączyć myślenie (Qwen3, Qwen4, Gemma 4 albo model z własną listą z „none”), prośba o tytuł idzie bez myślenia; modele nieznane dostają ją jak dotąd.
- **Zrozumiałe odmowy serwera** — gdy serwer nie przyjmuje narzędzi dla modelu, w trybie agenta zamiast surowego błędu widać, co to znaczy i co zrobić (przełączyć rozmowę na „Czat” albo wybrać inny model); tak samo przy obrazie wysłanym do modelu bez obsługi obrazów. Przy samej pamięci rozmowa działa dalej: notatki zostają w prompcie, a model nie dostaje obietnicy zapisywania, której serwer nie obsłuży.
- **Zadanie zaplanowane na wybranym połączeniu** — w edytorze zadania pole „Połączenie”: zadanie może działać na zapisanym profilu (i jego modelu), niezależnie od tego, który profil jest akurat aktywny. Gdy profil usunięto, edytor o tym mówi, a zadanie działa na aktywnym połączeniu.
- **Rozmowa pamięta swoje połączenie** — przy pierwszym pytaniu rozmowa zapamiętuje zapisany profil połączenia i dalej rozmawia z jego serwerem, nawet gdy przełączysz się na inny profil; dwa panele mogą więc rozmawiać z dwoma serwerami naraz. W menu trybu nowa sekcja „Połączenie” pokazuje profil rozmowy i pozwala wybrać inny albo „Aktywne połączenie”. Gdy profil rozmowy zostanie usunięty, menu o tym mówi, a rozmowa idzie na aktywne połączenie. Starsze rozmowy działają jak dotąd. Profile dostały stałe identyfikatory — zmiana nazwy niczego nie psuje.
- **Więcej serwerów działa od razu** — serwer, który odrzuca prośbę o statystyki (`stream_options`), dostaje pytanie jeszcze raz bez niej i program to zapamiętuje dla tego serwera i modelu; tak samo serwer bez narzędzi, gdy narzędzia były potrzebne tylko do pamięci. Serwer odpowiadający jednym blokiem JSON zamiast strumienia też daje odpowiedź (z myśleniem, wywołaniami narzędzi i statystykami).
- **Gemma 4: myślenie włączane i wyłączane** — w menu trybu poziomy „none” i „on” (przełącznik `enable_thinking` w szablonie); bez wyboru nic nie jest wysyłane.
- **Kontekst w każdym zapisanym profilu** — w edycji zapisanego połączenia (ołówek przy profilu) można ustawić jego własny „Kontekst modelu” i „Maks. długość odpowiedzi”, także dla profilu, który nie jest teraz używany; przełączenie profilu je stosuje. W Ustawienia → Generowanie pod kontekstem widać, do którego profilu trafia zmiana, albo że to wartość ogólna.
- **Przełączanie połączeń bez pomieszanych danych** — gdy poprzedni serwer odpowie z opóźnieniem już po zmianie profilu, jego lista modeli i wynik sprawdzenia połączenia nie zastępują danych nowego serwera. Podzadanie pracuje na tym samym serwerze i z tymi samymi ustawieniami co odpowiedź, która je zleciła. Serwer, który nie liczy tokenów, nie jest o to pytany przy każdej przerwie w pisaniu, a pytania o listę modeli mają limit czasu.
- **Licznik kontekstu jest aktualny** — w czasie pracy agenta rośnie z każdym krokiem, po kompaktowaniu od razu pokazuje mniejszą liczbę, a po zatrzymaniu odpowiedzi lub nowym pytaniu dolicza to, czego serwer jeszcze nie policzył (wtedy z „≈”). Po zmianie modelu nie wraca już limit okna poprzedniego modelu.
- **Odpowiedzi nie gubią się między panelami** — po zamknięciu panelu z trwającą odpowiedzią i powrocie do rozmowy widać dalszy tekst i działa „Zatrzymaj”; wiadomości czekające w kolejce zamkniętego panelu wracają do pola tekstowego tej rozmowy. „Zatrzymaj” w czasie przygotowania pytania (np. gdy serwer długo podaje listę modeli) działa od razu i pytanie nie trafia do modelu.
- **„Rozgałęź” działa zaraz po odpowiedzi** w zwykłym czacie, bez ponownego otwierania rozmowy. Szybkie podwójne Enter przy pierwszej wiadomości tworzy jedną rozmowę. Plik dołączany w chwili przełączenia rozmowy trafia do szkicu tej rozmowy, z której go dodano.
- **„Pokazuj tekst w trakcie generowania”** zastępuje przełącznik „Streaming odpowiedzi”, który niczego nie zmieniał: po wyłączeniu odpowiedź pojawia się w całości po zakończeniu, a „Zatrzymaj”, karty narzędzi i zgody działają jak dotąd.
- **„Ponów” i „Porównaj” nie zabierają poprzedniej odpowiedzi** — gdy nowa odpowiedź nie powstanie (błąd serwera, utrata połączenia, Stop przed pierwszym słowem, zamknięcie aplikacji), wraca poprzednia. Przełączanie wersji jest niepodzielne: błąd zapisu nie zostawia rozmowy bez odpowiedzi. Licznik wersji nie pokazuje już „0/N”. Odpowiedź „Porównaj” jest podpisana modelem, który ją napisał.
- **Spójny zapis** — pytanie trafia do bazy razem z załącznikami albo wcale; ustawienia, których nie dało się zapisać, nie zmieniają się w działającej aplikacji. Gdy nie da się odczytać listy rozmów albo historii, aplikacja mówi o tym i pozwala spróbować ponownie, zamiast pokazywać pustą listę.
- **Cofnięcie zmian agenta nie zabiera późniejszej pracy** — „Cofnij zmiany plików” przywraca tylko pliki, których nikt nie zmienił po odpowiedzi agenta. Pliki zmienione później zostają, a aplikacja pyta o nie osobno; „Cofnij mimo to” zachowuje najpierw bieżącą wersję jako kopię obok pliku. Gdy części plików nie da się zapisać, widać, które i dlaczego, a ponowienie kończy resztę. W „Pokaż zmiany” takie pliki są oznaczone „zmieniony później” i można zobaczyć tę późniejszą zmianę. Zmiany zapisane przez starsze wersje także wymagają potwierdzenia.
- **Stop kończy pracę do końca** — po zatrzymaniu ostatniej odpowiedzi komputer znów może przejść w uśpienie (dotąd blokada uśpienia zostawała włączona). Odpowiedź przerwana błędem także zwalnia rozmowę.
- **Koniec odpowiedzi bez czekania** — odpowiedź kończy się na znaczniku końca strumienia, także gdy serwer nie zamyka połączenia; statystyki wysłane po zakończeniu nadal trafiają pod odpowiedź.
- **Druga kopia nie startuje obok pierwszej** — gdy pierwsza kopia dopiero się uruchamia albo nie odpowiada, druga przez chwilę prosi o pokazanie okna i kończy się, zamiast uruchamiać drugi raz zadania o stałej porze na tej samej bazie.
- **Inspektor zapytań** — zapytanie zatrzymane, zanim serwer odpowiedział, jest oznaczone „zatrzymane” i nie ma statusu 200; zapytanie o tytuł nie zostaje „w oczekiwaniu”, gdy serwer zwróci coś innego niż strumień.
- **Wersja deweloperska nie trzyma danych w folderze kompilacji** — program uruchomiony z `src-tauri\target` (`npm run app`, `npm run tauri dev`) zapisuje rozmowy, ustawienia i notatki w `%LOCALAPPDATA%\lLLM-dev` (albo w folderze ze zmiennej `LLLM_DATA_DIR`), a `npm run check` już nigdy sam nie czyści `target`. Dane pozostawione tam przez starszą wersję aplikacja proponuje zaimportować; stary folder zostaje bez zmian. Zainstalowana aplikacja i wersja przenośna działają jak dotąd.
- **Szybki start przy wielu rozmowach** — lista po lewej rysuje najpierw 100 rozmów, a kolejne przy przewijaniu. Przy 3000 rozmów okno startuje szybciej i zajmuje kilka razy mniej pamięci. Klawiatura i wyszukiwanie (Ctrl+K) docierają do każdej rozmowy jak dotąd.
- **Baza nie rośnie bez końca** — kopie plików sprzed zmian agenta są trzymane 30 dni (i najwyżej 512 MB, najnowsze). Po usunięciu rozmowy plik bazy zmniejsza się w ciągu minuty. Starsza baza jest raz przepisywana, gdy ma dużo wolnego miejsca.
- **Lżejsze zdjęcia** — zdjęcie większe niż 2048 px albo cięższe niż 1 MB jest zmniejszane przy dołączaniu, tak że drobny tekst zostaje czytelny. Każda wiadomość wysyła zdjęcia całej rozmowy, więc to przyspiesza odpowiedzi. Obrazy z przezroczystością zostają w PNG, a animowane GIF-y bez zmian.
- **Jedna kopia programu** — drugie uruchomienie (np. ikona w menu Start, gdy okno siedzi w zasobniku) pokazuje okno już działającego lLLM zamiast uruchamiać drugi, który pracowałby na tej samej bazie i dwa razy robił zaplanowane zadania i kopie.
- **Bezpieczniejszy start** — gdy bazę chwilowo trzyma inny program (antywirus, synchronizacja, kopia zapasowa), lLLM czeka chwilę i próbuje ponownie. Jeśli nadal się nie da, historia zostaje nietknięta w pliku, a komunikat mówi, co zrobić; za uszkodzoną uznawany jest tylko plik, którego SQLite naprawdę nie może przeczytać.
- **Tryb autonomiczny ostrożniejszy po internecie** — gdy w odpowiedzi agent przeczytał stronę, wyniki wyszukiwania albo wynik niezaufanego serwera MCP, przed każdą zmianą (zapis pliku, polecenie, commit…) znów pyta o zgodę, z wyjaśnieniem dlaczego. Treść z sieci może zawierać cudze polecenia.
- **Komputer nie zasypia w trakcie pracy** — dopóki trwa odpowiedź, praca agenta albo zaplanowane zadanie, Windows nie przechodzi w uśpienie (ekran może się wyłączyć).
- **Wysoki kontrast Windows** — przełączniki, zaznaczone wiersze i opcje, kropki stanu połączenia i fokus w polach tekstowych są widoczne także w motywach kontrastowych.
- **Lepsza praca z modelami Qwen 3.x i 4.x** (rozpoznawanymi po nazwie; inne modele dostają zapytania dokładnie takie jak dotąd):
  - sprawdzone z Qwen4-35B-A3B na TabbyAPI;
  - menu „Myślenie” pokazuje poziomy, które model naprawdę rozumie — Qwen4: none, low, high, xhigh; Qwen3/3.5/3.6: wyłączenie myślenia; modele jednego trybu (Coder, wersje 2507) nic. Własna lista w Ustawienia → Myślenie nadal ma pierwszeństwo;
  - poziom Qwen4 trafia też wprost do szablonu czatu (`chat_template_kwargs`), więc działa także na serwerach, które nie przekazują go same;
  - zalecane przez autorów Qwena `top_k` = 20;
  - w trybie agenta model dostaje z powrotem swoje rozumowanie z wcześniejszych kroków tej samej odpowiedzi — tak, jak oczekuje szablon Qwena. Nie zaczyna myśleć od nowa przy każdym narzędziu, a serwer może użyć już przetworzonego początku rozmowy;
  - wywołanie narzędzia, które Qwen3.6 czasem wpisuje do bloku myślenia i zostawia pustą odpowiedź, jest teraz wykonywane zamiast kończyć odpowiedź bez słowa (dotyczy każdego modelu, ale tylko pustej odpowiedzi).
- **Poprawka: dane w jednym miejscu** — gdy dwie części programu w tej samej chwili sprawdzały, gdzie są dane, jedna mogła na moment uznać folder programu za niedostępny i sięgnąć do `%LOCALAPPDATA%` (np. „zgubić” logowanie do serwera MCP).
- **Licencja MIT** — plik `LICENSE`, a obok programu `THIRD-PARTY-NOTICES.md` z listą i tekstami licencji wszystkich użytych bibliotek oraz modeli OCR.

## 1.6.1

- **Odpowiedzi na całą szerokość** — odpowiedzi modelu i karty narzędzi zajmują całą kolumnę czatu, równo z polem wiadomości. Mieści się więcej kodu i tabel, a Twoje wiadomości zostają dymkami po prawej.
- **„Wyślij teraz” naprawdę teraz** — przycisk przy wiadomości w kolejce (i Ctrl+Enter) przerywa odpowiedź, także pracę agenta, i od razu wysyła tę wiadomość razem z plikami. Pozostałe czekają dalej. Dawne dopisanie wiadomości do pracującego agenta bez przerywania jest teraz pod przyciskiem „Przekaż agentowi”.
- **Zatrzymanie bez czekania** — „Zatrzymaj” nie czeka już na wolny serwer MCP, stronę internetową czy proces, a narzędzia zaplanowane po zatrzymaniu się nie uruchamiają.
- **Długie rozmowy płynnie** — rozmowa z ponad 500 wiadomościami nie zwalnia już przy pisaniu (litera pojawia się po kilku milisekundach zamiast 0,2 s), otwiera się ponad dwa razy szybciej i zajmuje około połowy pamięci: rysowane są tylko wiadomości blisko ekranu.
- **Mniej pamięci po skanach** — silnik OCR (ok. 150 MB) jest zwalniany kilka minut po ostatnim skanie.
- **Ciemny motyw przy jasnym Windows** — ikona zegara w zadaniach, listy wyboru i inne elementy systemowe nie są już czarne na ciemnym tle.

## 1.6.0

- **Baza wiedzy** — w Ustawienia → Wiedza zbierzesz foldery i pliki (PDF, Word, Excel, PowerPoint, tekst), a w menu trybu włączysz bazę w wybranej rozmowie. Do każdej wiadomości aplikacja dobiera pasujące fragmenty i pokazuje, z których plików pochodzą. Agent może też sam szukać w bazie. Wszystko dzieje się na tym komputerze, a zmienione pliki są czytane ponownie same.
- **Dokumenty dłuższe niż kontekst modelu** — załącznik, który się nie mieści, nie jest już ucinany. Model dostaje z niego fragmenty pasujące do pytania, a w następnych pytaniach inne.
- **Sprawdzanie projektu po zmianach agenta** — w menu folderów podaj polecenie, np. `npm test` (aplikacja podpowie je na podstawie plików projektu). Gdy agent skończy zmieniać pliki, aplikacja je uruchamia, a błędy oddaje agentowi do poprawienia, najwyżej trzy razy w jednej odpowiedzi.
- **Osobna kopia projektu dla rozmowy** — w menu gałęzi utworzysz rozmowie własny folder na nowej gałęzi (git worktree). Agent pracuje wtedy obok, a Twoje pliki i inne rozmowy zostają nietknięte. Gotowe zmiany scalisz stamtąd z głównym folderem. Niezatwierdzonych zmian nie da się przypadkiem usunąć.
- **Zadania o stałej porze** — Ustawienia → Zadania: pytanie, które aplikacja sama zadaje w wybrane dni o godzinie albo co kilka godzin, np. poranny przegląd projektu. Odpowiedź czeka w nowej rozmowie. Domyślnie agent tylko czyta; jeśli pozwolisz na zmiany, i tak pyta o każdą. Zadania ruszają, gdy aplikacja działa, także schowana do zasobnika.
- **Logowanie do serwerów MCP** — serwer, który wymaga logowania (OAuth), pokaże przycisk „Zaloguj się”. Logujesz się w przeglądarce, aplikacja nie widzi hasła, a dostęp trzyma w Menedżerze poświadczeń Windows.
- **Kolory kodu** — w odpowiedziach i w podglądzie zmian plików, w jasnym i ciemnym motywie.
- **Wzory matematyczne** — zapis LaTeX (`$…$`, `$$…$$`, `\(…\)`, `\[…\]`) rysuje się jako wzór.
- **Czytanie na głos** — ikona pod odpowiedzią. Działa bez internetu, głosami zainstalowanymi w Windows; głos wybierzesz w Ustawienia → Mowa.
- **Dyktowanie** — po podaniu w Ustawienia → Mowa adresu własnego serwera mowy (whisper.cpp, Speaches, LocalAI lub innego z API OpenAI) w polu wiadomości pojawia się mikrofon. Nagranie trafia tylko na ten serwer.
- **Asystent z własnymi ustawieniami** — asystent może mieć swoją temperaturę i poziom myślenia.
- **Spokojniejsze pole wiadomości** — w polu zostały tylko tekst, załącznik i „Wyślij”. Pod nim jest cichy rząd: po lewej foldery i gałąź Gita, po prawej tryb rozmowy i pierścień zajętego kontekstu. Nazwa folderu nie znika już, gdy przybywa opcji — w wąskim oknie rząd się zawija.
- **Jedno menu trybu** — Czat, Agent, Tylko odczyt i Autonomiczny to teraz jeden wybór, a obok są internet, sterowanie komputerem, poziom myślenia i asystent. Przycisk pokazuje, co jest włączone. Dokładna liczba tokenów i „Kompaktuj rozmowę” są pod pierścieniem kontekstu.
- **Kilka folderów w rozmowie** — kliknięcie folderu otwiera menu zamiast okna wyboru: dodasz w nim kolejne foldery, otworzysz każdy w Eksploratorze albo terminalu, skopiujesz nazwę i usuniesz z rozmowy. Pierwszy folder to projekt: od niego liczą się ścieżki i w nim działają polecenia. Do pozostałych agent też ma dostęp. W tym menu są też pliki `.agents`.
- **Gałąź Gita** — obok folderu widać bieżącą gałąź projektu. Kliknięcie pokazuje pozostałe, przełącza na wybraną i pozwala skopiować nazwę. Gdy agent pracuje, przełączanie jest zablokowane, a jeśli Git odmówi (np. przez niezapisane zmiany), widać jego komunikat.
- **Menu pod prawym klikiem** — własne, w stylu aplikacji: na rozmowach, wiadomościach, linkach, blokach kodu, folderach, gałęzi, nazwie modelu i w polach tekstowych (wytnij, kopiuj, wklej). Tam, gdzie nie ma nic do zrobienia, menu się nie pokazuje, także to z przeglądarki. Podpowiedzi pisowni w polu tekstowym są pod Shift + prawy klik.

## 1.5.0

- **Długie odpowiedzi płyną gładko** — podczas pisania aplikacja przetwarza tylko końcówkę odpowiedzi, a nie za każdym razem cały tekst. Przy odpowiedzi na 35 tysięcy znaków okno ma ok. 7 razy mniej pracy, więc nie zwalnia pod koniec ani w długich rozmowach. Gotowe akapity można od razu spokojnie zaznaczać i kopiować.
- **Okno nie zacina się przy dłuższych operacjach** — szukanie w rozmowach, kopia zapasowa, statystyki, eksport i zmiany plików działają w tle. Szukanie jest też ok. 2 razy szybsze.
- **Szybka lista plików pod „@”** — w dużym folderze projektu podpowiedzi pojawiają się od razu po każdej literze (wcześniej nawet sekundę później). Najpierw widać pliki leżące najbliżej głównego folderu.
- **Mniej czekania na model** — krótsze opisy narzędzi to w trybie agenta ok. 16% mniejsze pierwsze zapytanie. Aplikacja nie pyta też serwera przed każdą wiadomością o długość kontekstu, jeśli on jej nie podaje.
- **Mniej pamięci** — podgląd „Zapytanie” trzyma ostatnie zapytania do łącznie 8 MB zamiast dowolnie dużo.
- **Polecenia z cudzysłowami działają** — agent uruchamia teraz na Windows dokładnie to polecenie, które widać na karcie. Wcześniej cudzysłowy się psuły i zawodziło np. `python -c "…"` albo `type "mój plik.txt"`, także w procesach w tle.
- **Agent nie kręci się w kółko** — po trzech takich samych wywołaniach bez nowego wyniku model dostaje uwagę, żeby zmienić sposób działania. Jeśli dalej powtarza to samo (5 razy przy błędach, 10 razy przy udanych wywołaniach), zatrzymuje się i pisze, na czym utknął.
- **Błąd serwera nie kasuje pracy agenta** — wykonane kroki zostają w rozmowie, a zmienione pliki nadal można obejrzeć i cofnąć. W zwykłym czacie zostaje tekst, który zdążył przyjść. Pod komunikatem błędu jest „Ponów”.
- **Długa praca agenta mieści się w kontekście** — gdy zbliża się do limitu modelu, najstarsze wyniki narzędzi przestają być wysyłane (w rozmowie nadal je widać). Wcześniej kończyło się to błędem serwera.
- **Polskie znaki w wynikach poleceń** — `net`, `dir` i inne programy Windows nie pokazują już „krzaczków”. Z bardzo długiego wyniku zostaje początek i koniec, gdzie zwykle są błędy, a nie sam początek.
- **Czytelne błędy serwera** — zamiast kodu HTML albo JSON widać krótki komunikat w języku aplikacji; pełna treść jest w „Zapytanie”. Aplikacja mówi też, gdy model zwrócił pustą odpowiedź albo serwer urwał ją przed końcem.
- **Lepsza zgodność z serwerami** — puste pole `error` nie przerywa odpowiedzi, ostatni fragment się nie gubi, a kilka wywołań narzędzi wysłanych naraz nie skleja się w jedno.
- **Niewysłany tekst zostaje** — to, co piszesz w polu wiadomości, wraca po ponownym uruchomieniu aplikacji (osobno dla każdej rozmowy; bez załączników).
- **Czytelność** — linki w odpowiedziach mają kolor aplikacji i widać je na ciemnym motywie, listy zadań pokazują ☑ i ☐, kolumny tabel zachowują wyrównanie, a na liście zmian zawsze widać nazwę pliku.
- **Tryb autonomiczny nie przechodzi na nową rozmowę** — nowa rozmowa otwarta przez Ctrl+N, ikonę w zasobniku albo szybkie pytanie przejmowała tryb poprzedniej, także autonomiczny, bez pytania o potwierdzenie. Teraz zawsze zaczyna ze zwykłymi ustawieniami.
- **Drobne poprawki** — Esc zamyka podgląd także po kliknięciu w jego treść. Szybkie przełączanie rozmów nie pokaże już historii innej rozmowy. Po końcu odpowiedzi czat przewija się do samego dołu, razem z przyciskami pod nią.

## 1.4.4

- **`/init` — opis projektu dla modelu** — wpisz `/init` w polu wiadomości, a agent przeanalizuje projekt i zapisze jego opis (technologie, polecenia, architektura, konwencje) w `AGENTS.md` w folderze projektu. Jeśli jest już `AGENTS.md` albo `CLAUDE.md`, zaktualizuje go zamiast tworzyć nowy. Ten plik trafia do modelu w każdej rozmowie przypiętej do tego projektu, także po późniejszych zmianach. Komenda potrzebuje wybranego projektu i włączonego agenta — gdy czegoś brakuje, podpowiada to notatka pod polem wiadomości. Własny prompt o nazwie „init” (Ustawienia → Prompty) zastępuje wbudowany.
- **Folder `.agents` w projekcie: skille, zasady, komendy i role** — w folderze projektu możesz mieć folder `.agents` z plikami `.md` takimi, jakich używają Claude Code i Codex. Aplikacja wykrywa je sama: zasady (`rules/` albo plik `.md` wprost w folderze) są dołączane do każdej rozmowy w projekcie, skille (`skills/<nazwa>/SKILL.md` albo `skills/<nazwa>.md`) agent czyta, gdy pasują do zadania, komendy (`commands/` albo `prompts/`) są na liście pod „/” razem ze skillami, a role (`agents/`) służą do podzadań. Chip „.agents” obok projektu pokazuje wszystkie pliki i **każdy można osobno wyłączyć**; wybór jest zapamiętany dla projektu na tym komputerze. Gdy folderu nie ma, utworzysz go tym samym chipem.
- **Wygodniejsza edycja wysłanej wiadomości** — po „Edytuj” karta rozszerza się do normalnej szerokości wiadomości, a pole tekstu ma ramkę i rośnie razem z treścią, zamiast pokazywać trzy wąskie wiersze z paskiem przewijania. Kursor od razu stoi na końcu tekstu.

## 1.4.3

- **Import i eksport serwerów MCP** — w Ustawienia → MCP są „Importuj…” i „Eksportuj…”. Eksport zapisuje serwery do pliku JSON w formacie `mcpServers` (takim jak w Claude Desktop); wartości zmiennych środowiskowych (zwykle tokeny) i oznaczenie „Zaufany serwer” nie trafiają do pliku. Argumenty i adresy zapisują się bez zmian, więc jeśli masz w nich klucz, usuń go przed udostępnieniem pliku. Import przyjmuje też pliki z innych programów w tym formacie: dodaje nowe serwery, zastępuje te o tej samej nazwie i niczego nie usuwa. Plik otwiera się najpierw w edytorze JSON z listą zmiennych do uzupełnienia — nic się nie zapisuje ani nie uruchamia, dopóki nie klikniesz „Zapisz”.
- **Aktualizacje od razu z GitHuba** — adres serwera aktualizacji jest domyślnie ustawiony na wydania lLLM na GitHubie, więc nowe wersje pokazują się bez konfigurowania; dotyczy to też instalacji, w których pole było puste. Własny adres zostaje bez zmian, a wyczyszczone pole wraca do domyślnego. Przy starcie aplikacja pyta więc GitHuba o nową wersję — wyłączysz to w Ustawienia → Aktualizacje.
- **lLLM da się zbudować na macOS** — `npm run installer` uruchomiony na Macu (macOS 11 lub nowszy) tworzy `.app` i `.dmg`. Dane aplikacji leżą w `~/Library/Application Support/lLLM`, klucze API w Pęku kluczy, a Cmd działa w skrótach tak jak Ctrl (Cmd+N, Cmd+K, Cmd+F, Cmd+,). Sterowanie komputerem działa tylko na Windows, a nową wersję na macOS instaluje się ręcznie z `.dmg` — aktualizacje z poziomu aplikacji są na razie tylko dla Windows.

## 1.4.2

- **Model wie, na jakim systemie pracuje** — opis środowiska wysyłany modelowi podaje system (Windows, macOS albo Linux), wygląd ścieżek plików i powłokę, w której działają `run_command` i `start_process` (`cmd /C` albo `sh -c`). Wcześniej model zawsze słyszał, że to aplikacja na Windows, i pisał polecenia `cmd` także na macOS i Linuksie.
- **Plan agenta częściej się pokazuje** — `update_plan` przyjmuje też listę nazwaną `todos`, `todo`, `tasks` albo `list` i kroki opisane polami `task`, `description`, `name` albo `label`. Lokalne modele często tak nazywają listę zadań, a wcześniej takie wywołanie było odrzucane i panel planu się nie pokazywał.

## 1.4.1

- **Poziomy „Myślenie” bez tłumaczenia** — menu i chip „Myślenie” pokazują poziomy tak, jak są na liście w Ustawienia → Myślenie (`xhigh`, `medium`, `low`, `none`…), czyli dokładnie to, co dostaje serwer jako `reasoning_effort`. Wcześniej `medium` było „średnie”, a `xhigh` „bardzo wysokie”, więc własna lista wyglądała jak domyślna.
- **„Wyślij teraz” przy wiadomości w kolejce** — wiadomość, która czeka na koniec odpowiedzi, ma przycisk „Wyślij teraz”: agent dostaje ją przy najbliższym kroku (tak jak po Ctrl+Enter), a w zwykłym czacie odpowiedź jest przerywana i wiadomość od razu wychodzi. Wiadomość z plikiem w trybie agenta czeka do końca odpowiedzi, bo agent przyjmuje tylko tekst.
- **Obraz z wiadomości można powiększyć** — kliknięcie (albo Enter/Spacja na) miniaturze obrazu w wysłanej wiadomości otwiera go w powiększeniu, dopasowanego do okna. Zamykasz go Esc, ✕ albo kliknięciem w tło; fokus wraca na miniaturę.
- **Widać, która rozmowa pracuje** — w liście rozmów rozmowa, w której model odpowiada (albo pracuje podzadanie), ma pulsującą kropkę przed tytułem i akcentowy pasek z lewej strony wiersza. Wcześniej znacznik „odpowiada…” stał na końcu linii z datą i modelem i przy wąskim pasku bocznym się nie mieścił. Czytniki ekranu nadal słyszą „odpowiada…”.

## 1.4.0

- **Model lepiej zna możliwości programu** — opis środowiska wysyłany modelowi mówi teraz także o podglądzie bloków html/svg/mermaid (diagramy i małe strony do otwarcia jednym kliknięciem), o podzadaniach (`delegate_task`), o tym, że zmiany plików da się cofnąć, i o tym, że `read_file` czyta PDF, DOCX, PPTX i arkusze. Gdy internet albo sterowanie komputerem są wyłączone, model wie, że może poprosić o ich włączenie. Informacja o zgodach jest w jednym miejscu i zgadza się z trybem rozmowy: w trybie autonomicznym model nie słyszy już, że każde działanie czeka na zgodę, a narzędzia zaufanych serwerów MCP nie są opisywane jako wymagające zgody.
- **Model widzi obrazy z dysku** — `read_file` na pliku PNG, JPG, GIF, WebP albo BMP pokazuje obraz modelowi rozumiejącemu obrazy (pomniejszony, jak zrzut ekranu), zamiast odmawiać.
- **Pamięć: przypominanie i zapominanie** — oprócz zapisywania (`remember`) model może przeszukać zapisane notatki (`recall` — cała treść, także tych, które nie zmieściły się w opisie wysyłanym na początku rozmowy) i usunąć notatkę po tytule (`forget`). Przeszukiwanie działa bez pytania, usunięcie czeka na Twoją zgodę.
- **Opisy narzędzi w języku interfejsu** — opisy wbudowanych narzędzi (pliki, polecenia, git, internet, pamięć), które dostaje model, są teraz po polsku albo po angielsku, tak jak reszta poleceń dla modelu.
- **Tryb autonomiczny (ryzykowny)** — nowa ikona błyskawicy w grupie trybów pod polem wiadomości (działa w trybie Agent): po potwierdzeniu w oknie ostrzeżenia agent w tej rozmowie wykonuje wszystkie działania bez pytania o zgodę — zapis i usuwanie plików, polecenia, procesy, commity, serwery MCP, sterowanie komputerem — i pracuje sam, aż skończy zadanie (model dostaje też taką instrukcję). Zatrzymuje go tylko reguła „Blokuj” z Ustawienia → Uprawnienia albo przycisk Stop. Gdy tryb jest włączony, ikona jest czerwona, a nad paskiem widać ostrzeżenie. Tryb dotyczy jednej rozmowy (gałąź zaczyna znów pytać, podzadanie, które może zapisywać, przejmuje go) i wyklucza się z „Tylko odczyt”.
- **Sterowanie komputerem (domyślnie wyłączone)** — w trybie Agent chip „Komputer” w polu wiadomości (albo Ustawienia → Agent → Sterowanie komputerem) pozwala modelowi obsługiwać inne programy: wybiera okno, robi jego zrzut ekranu albo czyta listę przycisków i pól (UI Automation), klika, wpisuje tekst, naciska skróty i przewija. **Każde działanie czeka na Twoją zgodę**, także zrzut ekranu; karta zgody pokazuje program i to, co agent chce zrobić. „W tej sesji: ten program” zezwala na dalsze działania tylko w tym jednym programie — nigdy na całym komputerze, a „Zezwól zawsze” i zapisane reguły nie obejmują sterowania komputerem. Agent nie widzi programów z listy zablokowanych (domyślnie menedżery haseł; lista w Ustawienia → Agent) ani samego lLLM, nie działa w rozmowach tylko do odczytu ani w podzadaniach. Klika tylko w wybranym oknie, które przed każdym działaniem wraca na wierzch. Najlepiej działa z modelem rozumiejącym obrazy (np. Qwen-VL); model bez obrazu korzysta z listy elementów okna.
- **Ustawienia → Agent ciaśniej** — przełącznik trybu agenta i limit kroków są w jednym wierszu, a dostęp do internetu i sterowanie komputerem obok siebie, więc karta mieści się w najmniejszym oknie.

## 1.3.0

- **Odpowiedź agenta w toku zachowuje kolejność** — rozumowanie, tekst i karty narzędzi pojawiają się po kolei, tak jak model pracuje: myślenie → wywołane narzędzia → dalsze myślenie → kolejne narzędzia. Wcześniej całe rozumowanie było u góry, a wszystkie karty narzędzi jedna pod drugą na dole. Kolejność zostaje też po powrocie do rozmowy, w której agent wciąż pracuje.
- **Serwery MCP ze starszym transportem SSE działają w trybie agenta** — serwer dodany w Ustawienia → MCP jako „SSE (starszy)” (adres zwykle kończy się na `/sse`, np. dodatki do Blendera i wiele serwerów w Pythonie) daje modelowi swoje narzędzia. Wcześniej był pomijany z ostrzeżeniem, więc model ich nie widział. „Testuj połączenie” robi teraz pełne połączenie MCP i podaje liczbę narzędzi, a nie tylko sprawdza, czy adres odpowiada.
- **Serwery MCP edytujesz też w JSON-ie** — w Ustawienia → MCP przycisk „JSON” otwiera edytor konfiguracji w formacie `mcpServers` (takim jak w Claude Desktop), zamiast samego podglądu. Możesz dopisać serwer, zmienić go albo usunąć jego wpis, a nawet wkleić gotową konfigurację z innego programu. „Zapisz” rozpoznaje serwery po nazwie i mówi, ile dodał, zmienił i usunął. Błędny JSON niczego nie zapisuje i pokazuje, co jest nie tak. „Przywróć” wraca do zapisanej wersji. Ukryte wartości zmiennych środowiskowych (•••) zostają bez zmian.
- **Agent sam zarządza serwerami MCP** — w trybie Agent model wie, jakie serwery MCP są skonfigurowane, i ma narzędzia, żeby je przeglądać, dodawać, zmieniać i usuwać. Przeglądanie działa bez pytania. Każde dodanie, zmiana i usunięcie czeka na Twoją zgodę, a karta zgody pokazuje polecenie albo adres serwera. Narzędzia nowego serwera są dostępne od razu, jeszcze w tej samej odpowiedzi, a serwer zapisuje się w Ustawienia → MCP.
- **Zaufane serwery MCP** — przełącznik „Zaufany serwer” w Ustawienia → MCP (albo `"trusted": true` w JSON-ie) sprawia, że narzędzia tego serwera działają bez pytania. Model nie może sam oznaczyć serwera jako zaufanego, a gdy zmieni jego polecenie albo adres, zaufanie znika.

## 1.2.1

- **Aktualizację można pobrać bez instalowania** — w Ustawienia → Aktualizacje obok „Zainstaluj i uruchom ponownie” jest „Pobierz”: ściąga nową wersję i sprawdza jej podpis, ale nic nie instaluje ani nie zamyka aplikacji. Gdy pobieranie się skończy, widać „Pobrano wersję …”, a instalacja (i ponowne uruchomienie) startuje dopiero po kliknięciu „Zainstaluj i uruchom ponownie” — bez ponownego pobierania. Pobrana wersja czeka do zamknięcia aplikacji.

## 1.2.0

- **Interfejs po angielsku** — w Ustawienia → Interfejs → Język wybierasz polski, angielski albo „Systemowy” (język Windows; gdy aplikacja go nie zna — angielski). Zmiana działa od razu, bez ponownego uruchomienia. W wybranym języku są też powiadomienia, menu zasobnika, komunikaty błędów, powody zgód, wyniki narzędzi i eksport rozmowy, a liczby i daty mają jego format (np. „15,4 tys.” / „15.4K”). Polecenia, które aplikacja wysyła do modelu (opis środowiska, streszczenia, tytuły rozmów), też idą w języku interfejsu. Opisy wersji w „Co nowego” zostają po polsku.
- **Czytnik ekranu czyta interfejs właściwym głosem** — strona deklaruje swój język (`lang`) zgodnie z wybranym, wcześniej zawsze angielski.
- **Zapisane połączenia edytujesz w miejscu** — ołówek na chipie profilu (Ustawienia → Połączenie) otwiera pod listą pola Nazwa, URL API, Klucz API i Model; „Zapisz zmiany” zapisuje profil od razu, a gdy to połączenie jest aktywne, aplikacja przełącza się na nowe wartości. Nazwa nie może być pusta ani zajęta przez inny profil. Esc albo „Anuluj” zamyka edycję bez zmian.
- **Usunięcie połączenia trzeba potwierdzić** — ✕ na chipie profilu otwiera okno „Usunąć połączenie…?” (fokus na „Anuluj”); wcześniej profil znikał od razu. Bieżące ustawienia połączenia zostają.

## 1.1.0

- **Lista sesji pokazuje rozmowy, które właśnie odpowiadają** — przy rozmowie, w której model pisze odpowiedź (także w innym panelu albo w tle), w wierszu widać „· odpowiada…”; znacznik znika po odpowiedzi, Stopie albo błędzie.
- **Kilka rozmów naraz** — gdy jedna rozmowa czeka na odpowiedź, możesz przejść do innej (albo zacząć nową) i od razu wysłać tam wiadomość; obie odpowiedzi idą równolegle. Po powrocie do pracującej rozmowy widać tekst napisany w międzyczasie i karty narzędzi, a Stop i Esc dotyczą tylko rozmowy na ekranie. Wiadomości w kolejce należą do swojej rozmowy i wysyłają się po jej odpowiedzi, nawet gdy patrzysz na inną. Wcześniej przycisk „Wyślij” był nieaktywny, dopóki model nie skończył w innej rozmowie.
- **Każda rozmowa ma własny szkic wiadomości** — tekst i pliki wpisane w jednej rozmowie nie pojawiają się już w polu wiadomości innej; po powrocie do rozmowy szkic na nią czeka.
- **Plan agenta znika po zakończeniu odpowiedzi** — panel planu nad polem wiadomości widać tylko wtedy, gdy agent pracuje. Wcześniej, gdy model nie odhaczył kroków, po odpowiedzi zostawał plan „0 z 5” z krokiem „w toku”. Model dostaje też prośbę, żeby przed odpowiedzią końcową oznaczyć wykonane kroki.
- **Ładniejsze formatowanie odpowiedzi** — nagłówki mają wyraźną hierarchię i odstępy, tabele ramkę z wyróżnionym nagłówkiem i co drugim wierszem w tle (słowa w komórkach nie łamią się już w środku, szeroka tabela przewija się w poziomie), listy przygaszone znaczniki, cytaty pasek akcentu, a kod w linii własne tło.
- **Zdjęcie dodane do wiadomości w kolejce idzie razem z nią** — gdy w trakcie odpowiedzi dołączysz plik i naciśniesz Enter, wiadomość czeka w kolejce razem z plikiem (wiersz kolejki pokazuje „1 plik”), a po odpowiedzi model dostaje oba. Wcześniej szedł sam tekst, a plik zostawał w polu wiadomości. Po Zatrzymaj plik wraca do pola razem z tekstem; Ctrl+Enter z plikiem w trybie agenta nie wysyła go do pracującego agenta (ten przyjmuje tylko tekst), tylko kolejkuje.

## 1.0.2

- **Ustawienia: pasek przewijania nie dotyka przycisków** — w długich listach (Uprawnienia, Prompty, Asystenci, Myślenie) między treścią a paskiem przewijania jest odstęp; wcześniej przyciski ✕ i karty stykały się z paskiem.

## 1.0.1

- **Szerokość listy sesji zmienisz myszą** — przeciągnij prawą krawędź listy rozmów (220–520 px); szerokość zostaje po ponownym uruchomieniu, a podwójny klik na krawędzi przywraca domyślną. Z klawiatury: Tab na uchwyt, strzałki ← → (Home / End — najwęższa / najszersza).
- **Powrót do rozmowy, w której agent jeszcze pracuje** — gdy w trakcie odpowiedzi agenta otworzysz w tym samym panelu inną rozmowę (np. jego podzadanie) i wrócisz, widać znowu wszystkie karty tej odpowiedzi: narzędzia, podzadanie i — przede wszystkim — prośbę o zgodę, na którą agent czeka. Wcześniej panel pokazywał wtedy samo „Model przetwarza pytanie…”, a agent czekał na zgodę bez końca.
- **Usunięcie rozmowy usuwa też jej podzadania** — wcześniej podzadania zostawały na liście sesji bez rozmowy, która je zleciła. Okno potwierdzenia mówi, ile podzadań zniknie; pracujące podzadanie jest przerywane.
- **Ustawienia: nazwa sekcji i ✕ w osobnym pasku** — nad każdą sekcją jest pasek z jej nazwą i przyciskiem zamknięcia, a treść przewija się pod nim; wcześniej ✕ w rogu zasłaniał pierwszy wiersz sekcji (tekst albo przełącznik). Sekcje MCP, Pamięć i Statystyki nie mają już podwójnego marginesu ani powtórzonego tytułu, a lista sekcji mieści się w najmniejszym oknie.
- **Menu modelu: zapisane połączenia wyglądają poprawnie** — nazwy i adresy połączeń były przesunięte i ucięte, z poziomym paskiem przewijania (klasy kolidowały ze stylami Ustawień). Przy okazji zniknął zbędny odstęp pod nagłówkiem „Rozumowanie”.
- **Szersze okno „Co nowego” po aktualizacji** — opis zmian ma tę samą szeroką kolumnę co „Wszystkie wersje…” w Ustawieniach, więc dłuższe notatki czyta się wygodniej.

## 1.0.0

- **Podzadania — agent zleca pracę osobnej rozmowie** — w trybie agenta model może zlecić samodzielne podzadanie (np. „przejrzyj testy i wypisz braki”). Powstaje osobna rozmowa „Podzadanie: …” pod tą, która je zleciła; pracuje z czystym kontekstem (projekt, asystent i model te same), a do rozmowy wraca tylko jej końcowa odpowiedź — długie czytanie plików nie zapycha głównej rozmowy. Karta podzadania pokazuje postęp (krok i narzędzie), „Otwórz obok” (podgląd pracy na żywo w panelu obok), „Zatrzymaj” (kończy tylko podzadanie), a po końcu zwinięty wynik i „Otwórz rozmowę”. Podzadanie domyślnie tylko czyta; zmiany plików wymagają Twojej zgody na samo zlecenie (z treścią zadania), a potem zwykłych zgód w panelu podzadania. Podzadanie nie zleca dalej, ma limit 30 kroków, a „Zatrzymaj” w głównej rozmowie przerywa też podzadanie.
- **Szybkie przełączanie połączeń z paska tytułu** — kliknięcie nazwy modelu (obok koła zębatego) pokazuje na górze menu wszystkie zapisane połączenia (nazwa, serwer · model); aktywne jest zaznaczone, a klik w inne od razu przełącza serwer, klucz i model. Pole klucza administratora zniknęło z tego menu — jest w Ustawienia → Połączenie (link na dole menu).
- **Co robi model, zamiast samych kropek** — gdy czekasz na odpowiedź, obok animowanych kropek widać, czym model jest zajęty i od ilu sekund: „Model czyta plik „umowa.pdf” (≈52 tys. znaków) · 14 s”, „Model ogląda obraz…”, „Model analizuje plik „main.rs”” po narzędziu agenta albo „Model przetwarza pytanie i 48k tokenów rozmowy”.
- **Zmiany agenta po fragmencie** — w „Pokaż zmiany” pod odpowiedzią agenta diff każdego pliku jest podzielony na fragmenty. Każdy fragment możesz „Zachować” (zostaje oznaczony jako przejrzany) albo „Cofnąć” — wtedy tylko ten kawałek pliku wraca do stanu sprzed odpowiedzi, reszta zmian zostaje. „Cofnij plik” przywraca cały jeden plik (plik utworzony przez agenta znika). Gdy plik zmienił się od pokazania listy, cofnięcie odmawia z komunikatem, a lista się odświeża. Wszystko działa z klawiatury; po cofnięciu fokus przechodzi na następny fragment.
- **Szybkie pytanie i ikona w zasobniku** — Ctrl+Alt+Q (działa w całym systemie, także gdy lLLM jest w tle albo schowany) otwiera małe okno na środku ekranu: wpisz pytanie i Enter — główne okno wychodzi na wierzch z nową rozmową i odpowiedzią w toku; Esc albo klik obok chowa okno. Ikona lLLM w zasobniku systemowym: klik pokazuje okno, menu ma Pokaż lLLM, Nowa rozmowa, Szybkie pytanie i Zakończ. W Ustawienia → Interfejs: „Ikona w zasobniku systemowym” (domyślnie włączona), „Zamknięcie okna chowa je do zasobnika” (domyślnie wyłączone — odpowiedzi i agent działają wtedy dalej w tle) i „Skrót szybkiego pytania” (własny skrót albo puste pole — bez skrótu; gdy skrót zajmuje już inny program, np. Claude Desktop z Ctrl+Alt+Space, zapis powie o tym).
- **Kilka rozmów obok siebie — połowy i ćwiartki okna** — przeciągnij rozmowę z listy sesji na okno czatu: przy krawędzi panelu podświetla się jego połowa (lewa, prawa, górna albo dolna) i tam rozmowa się otworzy, upuszczona na środek otwiera się w tym panelu; tak dzielisz okno na połowy i ćwiartki, do czterech rozmów naraz. Bez myszy: ikona „Otwórz obok” w wierszu listy sesji (albo Ctrl+klik w tytuł, albo klawisz O na wybranej rozmowie) dzieli aktywny panel — szeroki w prawo, wąski w dół. Przy rozmowie, która jest już otwarta, ikona jest przygaszona z podpowiedzią „Ta rozmowa jest już otwarta” (klik tylko przenosi do jej panelu). Każdy panel ma nagłówek z tytułem i modelem, własne pole wiadomości i własną odpowiedź w toku, a ✕ go zamyka (sąsiad zajmuje jego miejsce). Granice między panelami — pionowe i poziome — przesuniesz myszą albo strzałkami. Aktywny panel ma ramkę w kolorze akcentu — do niego trafia rozmowa wybrana z listy, nowa rozmowa (Ctrl+N), wynik szukania (Ctrl+K), model z paska tytułu, Esc i Ctrl+F.
- **Ustawienia jako okno nad aplikacją** — koło zębate w prawym górnym rogu (albo Ctrl+,) otwiera Ustawienia w oknie na osobnej warstwie; rozmowa zostaje pod spodem. Zamykają je ✕, Esc albo klik obok okna, a fokus wraca do koła zębatego. Pasek tytułu nie ma już zakładek: Pamięć, MCP i Statystyki to sekcje Ustawień, a Aktualizacje są zawsze ostatnią sekcją.
- **Skanowane PDF-y da się wczytać** — PDF bez warstwy tekstowej (skan z drukarki albo skanera) jest teraz czytany przez rozpoznawanie tekstu (OCR) wbudowane w aplikację: model PaddleOCR rozpoznaje polskie znaki (także „§”), działa lokalnie, bez internetu i bez instalowania czegokolwiek. Dotyczy załączników i narzędzia `read_file` agenta. Tekst każdej strony trafia do modelu oznaczony „[strona n]”. Wcześniej taki plik kończył się czerwonym chipem „brak tekstu do odczytania”.
- **Kopie zapasowe rozmów do wybranego folderu, jako ZIP** — Ustawienia → Dane → „Kopia zapasowa rozmów”: przełącznik „Twórz kopie zapasowe” (w nowej instalacji domyślnie wyłączony), tryb Jednorazowo (kopia tylko przyciskiem „Utwórz kopię teraz”) albo Cyklicznie (także sama, co wybraną liczbę godzin lub dni — pierwsza przy starcie, kolejne w tle, bez ponownego uruchamiania), folder do wyboru („Wybierz…”; bez wyboru — `backups` obok konfiguracji) i liczba zachowanych kopii. Każda kopia to plik `lLLM-RRRR-MM-DD-GGMM.zip` z bazą rozmów. Panel pokazuje, kiedy będzie następna. Dawne kopie `.db` z wersji 0.9 zostają nietknięte.
- **Porównanie modeli** — ikona „Porównaj” pod ostatnią odpowiedzią: „Odpowiedz też modelem” daje listę modeli z serwera; wybrany model odpowiada na to samo pytanie jako nowa wersja odpowiedzi (model rozmowy się przy tym nie zmienia). „Pokaż wersje obok siebie” otwiera okno z kolumną na każdą wersję — model, tokeny, szybkość, kroki narzędzi i treść — a „Wybierz tę” pokazuje tę wersję w rozmowie. Na TabbyAPI inny model odpowie tylko z włączonym ładowaniem modelu na żądanie (inline model loading).
- **Wersja odpowiedzi niesie swój model** — przełączenie wersji (strzałkami „‹ 1/2 ›” albo „Wybierz tę”) przełącza też model rozmowy na ten, który napisał pokazaną wersję (także po ponownym otwarciu rozmowy).
- **Podgląd artefaktów** — blok kodu HTML, SVG albo Mermaid w odpowiedzi ma przycisk „Podgląd”: strona, rysunek albo diagram otwiera się w panelu obok rozmowy. Skrypty strony działają w izolowanej ramce, bez dostępu do sieci, plików i aplikacji. W panelu: Odśwież, Kopiuj kod, Zapisz plik (do Pobranych) i Zamknij (albo Esc — fokus wraca do przycisku „Podgląd”). Błąd w diagramie Mermaid pokazuje się w panelu zamiast podglądu.
- **Przypinanie i grupy rozmów** — ważną rozmowę przypniesz na górze listy (ikona pinezki w wierszu albo klawisz P na wybranej rozmowie; pinezka przy dacie). Pozostałe rozmowy są w grupach Dziś, Wczoraj, Ostatnie 7 dni i Starsze. Ikony przypnij / eksportuj / usuń pokazują się na wybranym wierszu, po najechaniu i przy fokusie z klawiatury, więc pozostałe wiersze mieszczą dłuższe tytuły. Strzałki przechodzą po całej liście, przez wszystkie grupy.

## 0.9.0

- **Cała aplikacja z klawiatury** — lista rozmów to jeden przystanek klawisza Tab: ↑ ↓ (oraz Home / End) przechodzą między rozmowami, Enter otwiera, → ← sięgają do eksportu i kosza, Delete pyta o usunięcie, F2 zmienia nazwę; po usunięciu lub zmianie nazwy fokus zostaje na liście. Przełączniki w ustawieniach działają Spacją i Enterem (i kliknięciem w ich opis). Okna potwierdzenia, „Co nowego” i inspektor zapytań trzymają fokus w środku (Tab nie ucieka pod spód), a po zamknięciu wracają tam, skąd je otwarto; okno usuwania zaczyna od bezpiecznego „Anuluj”. Wybór w menu Myślenie / Asystent oddaje fokus przyciskowi menu.
- **Okno szukania Ctrl+K** — szukanie w rozmowach otwiera się na środku ekranu (z każdego widoku, także przy ukrytej liście sesji). Wyniki to pasujące tytuły i pojedyncze wiadomości z dłuższym fragmentem, rolą (Ty / Asystent / Plik) i datą; ↓ ↑ wybierają, Enter otwiera rozmowę przewiniętą do tej wiadomości, Esc zamyka. Przy pustym polu — ostatnie rozmowy do szybkiego przełączania. W liście sesji pole szukania zastąpił przycisk „Szukaj w rozmowach… Ctrl K”.
- **Agent czyta PDF i dokumenty Office** — narzędzie `read_file` zwraca tekst z plików PDF, DOCX, PPTX i arkuszy (XLSX, XLS, ODS), tak jak załączniki w polu wiadomości; wcześniej kończyło się błędem „not a UTF-8 text file”. Przy obrazie model dostaje wyjaśnienie, że trzeba go dołączyć do wiadomości.
- **Uporządkowany pasek pod polem wiadomości** — Agent, Tylko odczyt i Internet to jedna grupa ikon (włączone są podświetlone; „Tylko odczyt” bez agenta jest wyszarzony zamiast znikać, więc pasek nie skacze), asystent bez wyboru to sama ikona, a w wąskim oknie Myślenie, projekt i licznik kontekstu zostają jako ikony z wartością w podpowiedzi.
- **Nowy wiersz akcji pod odpowiedzią** — Kopiuj, Rozgałęź, Zapytanie i Ponów to teraz same ikony z podpowiedzią (po najechaniu i z klawiatury), a statystyki odpowiedzi stoją w jednej linii po prawej, skracane „…” w wąskim oknie, więc wiersz już się nie łamie. Pliki zmienione przez agenta mają własny pasek nad nim: „3 pliki zmienione · Pokaż zmiany · Cofnij”.
- **Wyraźny fokus z klawiatury** — każdy przycisk, link, chip, zakładka i przełącznik ma teraz pierścień w kolorze akcentu, gdy dochodzisz do niego klawiszem Tab; pola tekstowe (i pole wiadomości) dostają wyraźne obramowanie. Po kliknięciu myszą pierścień się nie pokazuje.
- **Ustawienia na końcu paska tytułu** — kolejność zakładek: Czat, Pamięć, MCP, Statystyki, Ustawienia.
- **Ctrl+F — szukanie w otwartej rozmowie** — pasek w prawym górnym rogu czatu: trafienia są podświetlone w treści wiadomości, licznik „2 z 4”, Enter / Shift+Enter (albo strzałki) przechodzą do następnego / poprzedniego i przewijają do niego rozmowę. Wielkość liter i polskie znaki nie mają znaczenia. Esc zamyka pasek (kolejne Esc przerywa odpowiedź jak dotąd).
- **Eksport i import danych** — nowa zakładka Ustawienia → Dane. „Eksportuj do pliku…” zapisuje jeden plik JSON z rozmowami (z załącznikami, rozumowaniem i podsumowaniami), ustawieniami (z asystentami, promptami, profilami i serwerami MCP) oraz pamięcią. Klucze API i wartości zmiennych środowiskowych serwerów MCP nie trafiają do pliku. „Importuj z pliku…” dodaje wybrane części: Rozmowy, Ustawienia, Pamięć. Rozmowy i wpisy pamięci, które już są, zostają bez zmian; zaimportowane ustawienia zachowują klucze tego komputera.
- **Codzienna kopia bazy rozmów** — przy pierwszym uruchomieniu danego dnia lLLM zapisuje kopię `lLLM.db` w folderze `backups` obok konfiguracji i zostawia 7 najnowszych (liczbę zmienisz w Ustawienia → Dane). Tam też „Utwórz kopię teraz” i „Otwórz folder kopii”.

## 0.8.0

- **Statystyki** — nowa zakładka w pasku tytułu: liczba rozmów, wiadomości i odpowiedzi, tokeny wejścia i wyjścia, średnia szybkość (tok/s) i czas do pierwszego tokenu; wykres odpowiedzi dziennie (dłuższe okresy tygodniami) z dymkiem po najechaniu oraz tabela modeli. Okres: 7 dni, 30 dni albo wszystko. Liczone z zapisanych rozmów — nic nowego nie jest zbierane.
- **Tryb tylko do odczytu** — chip „Tylko odczyt” obok „Agent” (widoczny przy włączonym agencie, zapamiętywany w rozmowie). Agent może wtedy czytać i przeszukiwać pliki, sprawdzać stan repozytorium (git status/diff/log), planować, korzystać z internetu i pamięci — ale nie zapisuje ani nie edytuje plików, nie uruchamia poleceń ani procesów, nie robi commitów i nie używa narzędzi MCP. Takie wywołania są odrzucane bez pytania o zgodę. Dobre do przeglądu kodu i pytań o projekt.

## 0.7.0

- **Asystenci** — zapisane zestawy: prompt systemowy, model i tryb agenta (Ustawienia → Asystenci). Chip „Asystent” w polu wiadomości przełącza asystenta rozmowy: jego prompt zastępuje ten z ustawień, a rozmowa od razu przechodzi na jego model i tryb. Rozmowa pamięta swojego asystenta; „Bez asystenta” wraca do promptu z ustawień.
- **Pole treści w Ustawienia → Prompty** ma już ciemne tło jak pozostałe pola (było białe).
- **Odpowiedź w toku widać tylko w jej rozmowie** — gdy model pracuje w jednej rozmowie, a przejdziesz do innej, nie ma tam już kropek „pisze…” ani przycisku Stop. Esc nie przerywa cudzej odpowiedzi, a Enter nie dopisuje wiadomości do jej kolejki. Pole wiadomości mówi, że model odpowiada w innej rozmowie; wysłać można, gdy skończy.
- **Przełączanie profili połączenia** — klik w profil od razu przełącza aplikację na ten serwer (bez „Zapisz”), połączenie jest sprawdzane na nowo, a model z profilu nie jest już podmieniany na model poprzedniego serwera. Inne niezapisane zmiany w formularzu czekają na „Zapisz”.
- **Historia rozmowy nie znika przy dużym „Maks. tokenów”** — gdy limit odpowiedzi był równy kontekstowi modelu, każde zapytanie pomijało wszystkie wcześniejsze wiadomości („Rozmowa przekracza kontekst…” już przy kilku tysiącach tokenów). Odpowiedź rezerwuje teraz najwyżej połowę kontekstu.
- **„Max tokens” nazywa się teraz „Maks. długość odpowiedzi”** (Ustawienia → Generowanie, z podpowiedzią „razem z myśleniem”), żeby nie mylił się z kontekstem modelu.
- **Długość odpowiedzi i kontekst należą do profilu połączenia** — profil zapamiętuje też „Maks. długość odpowiedzi” i „Kontekst modelu”; przełączenie profilu je ustawia, a zmiana tych pól przy aktywnym profilu zapisuje się w nim. Profile zapisane wcześniej zostawiają bieżące wartości, dopóki ich nie zmienisz.
- **Ikona aplikacji w powiadomieniach** — instalator usuwa stary skrót z menu Start po wcześniejszej instalacji w innym folderze; przez niego powiadomienia Windows nie miały ikony.

## 0.6.0

- **Szybsze odpowiedzi w długich rozmowach** — prompt systemowy nie zawiera już godziny (tylko dzisiejszą datę), więc nie zmienia się między wiadomościami. Serwer (TabbyAPI, llama.cpp, LM Studio) może wtedy wykorzystać już przetworzony początek rozmowy zamiast liczyć całą historię od nowa — pierwszy token pojawia się szybciej. Dokładną godzinę agent sprawdza narzędziem `get_local_time`.
- **Wyszukiwanie w rozmowach pokazuje, gdzie jest trafienie** — pod tytułem znalezionej rozmowy widać fragment wiadomości z podświetlonym dopasowaniem i liczbę pasujących wiadomości; kliknięcie otwiera rozmowę przy tej wiadomości i na chwilę ją wyróżnia. Wielkość liter i polskie znaki nie mają już znaczenia („lodz” znajdzie „Łódź”).
- **Powiadomienia systemowe** — gdy okno lLLM jest w tle, Windows pokaże powiadomienie, kiedy odpowiedź jest gotowa (tytuł rozmowy i jej początek) albo agent czeka na Twoją zgodę (co chce zrobić); przycisk na pasku zadań mruga. Można je wyłączyć w Ustawienia → Interfejs.
- **Plan agenta** — nagłówek panelu nie jest już krzywy: pasek postępu stoi w jednej linii z „Plan n z m”, bez pustego miejsca pod spodem.

## 0.5.0

- **Plan agenta** — przy zadaniu z kilkoma krokami agent zapisuje plan (narzędzie `update_plan`) i odhacza kolejne kroki. Plan jest widoczny nad polem wiadomości: postęp „2 z 5”, bieżący krok wyróżniony; można go zwinąć do jednej linii „Teraz: …”.
- **Procesy w tle** — agent może uruchomić długo działające polecenie (np. `npm run dev`, watcher) bez czekania na jego koniec, a potem czytać jego wyjście, wypisać uruchomione procesy i je zatrzymać. Uruchomienie zawsze pyta o zgodę (jak polecenie powłoki); procesy rozmowy kończą się przy jej usunięciu i przy zamknięciu aplikacji. Chip „Procesy” w polu wiadomości pokazuje, co działa (polecenie, czas, ostatnia linia wyjścia), i pozwala zatrzymać proces.
- **Inspektor zapytań** — „Zapytanie” pod odpowiedzią pokazuje ostatnie zapytania tej sesji do modelu (czat, każdy krok agenta, streszczenie, tytuł): dokładnie to, co poszło do serwera (JSON, obrazy skrócone, bez klucza API), oraz co wróciło — status, tokeny, czas do 1. tokenu, tok/s, powód zakończenia i treść. Zapytania są trzymane tylko w pamięci (ostatnie 50).
- **Narzędzia git dla agenta** — `git_status`, `git_diff`, `git_log` czytają repozytorium bez pytania w dozwolonych folderach i w projekcie sesji (jak odczyt plików); `git_commit` (domyślnie z `git add -A`) zawsze pyta o zgodę i pokazuje opis commita. Zgoda „W tej sesji” może objąć jedno repozytorium.
- **Odpowiedź w toku nie znika po zmianie zakładki** — gdy model myśli albo pracuje agent, możesz zajrzeć do Ustawień, Pamięci czy MCP i wrócić: tok myślenia, tekst na żywo i karty narzędzi są dalej widoczne. Esc w innej zakładce nie przerywa już odpowiedzi.

## 0.4.3

- Okno „Co nowego”: tytuł i przycisk „OK” są zawsze widoczne, przewija się tylko opis zmian; numery wersji wyróżnione i oddzielone linią.
- **Myślenie** otwiera własne menu w stylu aplikacji (zamiast systemowej listy); działa też strzałkami, Enter i Esc.
- Zajęty kontekst pokazuje mały pierścień zamiast paska — mniej miejsca w pasku.
- Uprawnienia: pole narzędzia reguły ma własną listę w stylu aplikacji (zamiast systemowej), a pasek przewijania nie zasłania już przycisków ×.
- Ponawianie połączenia przeniesione do Ustawień → Połączenie, w jednym wierszu: „Po utracie połączenia ponawiaj co … ms przez … s”.

## 0.4.2

- **Nowy pasek pola wiadomości** — po lewej tryby (załączniki, projekt, Agent, Internet, Myślenie), po prawej zajęty kontekst w krótkim zapisie (np. „11k / 262k”, dokładne liczby w dymku) z ikoną „Kompaktuj” i przycisk wysyłania. Komunikat po kompaktowaniu ma własną linię z ×, zamiast wciskać się między chipy. W wąskim oknie Agent i Internet zostają jako same ikony.
- Chip „Myślenie” jest szeroki jak wybrany poziom.
- **Co nowego** — Ustawienia → Aktualizacje pokazują opis zainstalowanej wersji w tym samym miejscu co opis nowej wersji; „Wszystkie wersje…” otwiera szersze okno z historią, każda wersja w osobnej sekcji.

## 0.4.1

- **„Wyślij” i „Zatrzymaj” jako ikony** — przycisk nie wychodzi już poza pole wiadomości obok chipów; nazwa jest w dymku.
- **Własne poziomy myślenia dla modeli** — Ustawienia → Myślenie (albo „Dostosuj listę…” w chipie): wzorzec nazwy modelu (np. `gpt-oss*`) i jego poziomy (np. `low, medium, high` albo `minimal, xhigh`). Chip pokazuje poziomy bieżącego modelu, a do serwera idzie tylko poziom, który ten model ma na liście.
- **Co nowego w każdej chwili** — Ustawienia → Aktualizacje → „Co nowego” pokazuje opis zmian wszystkich wersji.
- **Ponawianie połączenia** — gdy serwer przestanie odpowiadać, aplikacja sama sprawdza go co 5 s przez 5 minut (zmienisz to w Ustawieniach → Interfejs); stan widać w dymku przy nazwie modelu.
- „Sprawdź teraz” w Aktualizacjach nie pokazuje już „Zapisano” — zapisuje tylko adres serwera aktualizacji.

## 0.4.0

- **Rozgałęź rozmowę** — przycisk pod odpowiedzią tworzy nową sesję „… · gałąź” z historią do tego miejsca; oryginał zostaje bez zmian.
- **Model i tryb per sesja** — sesja pamięta swój model (otwarcie sesji przełącza model w pasku) i tryb agenta (chip „Agent” w polu wiadomości).
- **@plik** — w sesji z projektem wpisz „@”, wybierz plik z listy, a jego treść trafi do wiadomości jako załącznik.
- **Prompty pod „/”** — wpisz „/” na początku wiadomości i wstaw zapisany prompt; nowa zakładka Ustawienia → Prompty (na start: recenzja, testy, wyjaśnij, podsumuj).
- **Zgoda „W tej sesji” z wyborem zakresu** — tylko to polecenie / ten folder albo wszystkie wywołania narzędzia (np. każde `run_command`), więc zaznaczona zgoda naprawdę przestaje pytać.
- **Agent bez limitu kroków** domyślnie (pole w Ustawieniach → Agent puste = bez limitu, maks. 200); w trakcie widać „krok n”.
- **Klucz administratora TabbyAPI** można wpisać też w Ustawieniach → Połączenie (opcjonalnie, do ładowania modeli).
- **Myślenie** — chip w polu wiadomości ustawia, jak długo model rozumuje: auto / wyłączone / niskie / średnie / wysokie; zmienisz go między kolejnymi wiadomościami. Działa z modelami, które to obsługują (np. gpt-oss; „wyłączone” np. Qwen3).
- **Nowe logo** — ikona aplikacji, instalatora i znak w pasku tytułu.

## 0.3.2

- **Nowy pasek tytułu** — zakładki (Czat · Pamięć · Ustawienia · MCP) tuż przy logo, po prawej chip aktualizacji i przycisk modelu z kolorową kropką stanu połączenia (opis stanu tylko, gdy coś jest nie tak). Nic już nie nachodzi na siebie w wąskim oknie: chip skraca się do numeru wersji, nazwa modelu do wielokropka.
- **Profile połączeń** zamiast przycisków dostawców — zapisz obecny URL, klucz API i model jako profil („+ Zapisz jako profil”) i przełączaj serwery jednym kliknięciem; × usuwa profil. Klucze profili są w Menedżerze poświadczeń Windows.
- **Lista modeli działa** — strzałka w polu modelu pokazuje modele z serwera i **ostatnio używane** (do 8); niepotrzebne usuniesz ×.
- **Okno pamięta rozmiar i pozycję** z ostatniego uruchomienia (także maksymalizację).
- MCP: z podglądu JSON wrócisz ponownym kliknięciem „JSON” albo przyciskiem „Zamknij”.
- Odstęp między opisem nowej wersji a przyciskami w Ustawieniach → Aktualizacje.

## 0.3.1

- **Wersja aplikacji zawsze widoczna** — pod listą sekcji w Ustawieniach („lLLM x.y.z”) i w zakładce Aktualizacje, bez sprawdzania serwera.
- Opis nowej wersji w Ustawieniach → Aktualizacje jest sformatowany (pogrubienia, lista), a nie surowym Markdownem.
- Poprawione przezroczyste tło okna „Co nowego” oraz brakujące tła w kilku miejscach (podświetlenia w „Pokaż zmiany”, Pamięci, MCP i kompaktowaniu).

## 0.3.0

- **Kompaktowanie rozmowy** — przy ~80% kontekstu model streszcza starszą część rozmowy, zamiast ją pomijać; wszystkie wiadomości zostają w historii, a w czacie widać, od którego miejsca działa streszczenie („Pokaż streszczenie”). Przycisk **Kompaktuj** przy liczniku kontekstu robi to od razu; automat wyłączysz w Ustawieniach → Generowanie.
- **Pewniejsze narzędzia z lokalnymi modelami** — wywołania zapisane tekstem (`<tool_call>`, format Qwen3-Coder, `[TOOL_CALLS]` Mistrala, sam obiekt JSON) są rozpoznawane i wykonywane; prawie poprawny JSON argumentów jest naprawiany; nieznane narzędzie zwraca listę dostępnych; pusta odpowiedź modelu jest ponawiana raz.
- **Pokaż zmiany** pod odpowiedzią agenta — lista zmienionych plików (nowy / zmieniony / usunięty, +/− linii) z diffem każdego pliku względem stanu sprzed odpowiedzi.

## 0.2.0

- **Pamięć między rozmowami** — napisz „zapamiętaj, że…”, a model zapisze notatkę, którą zobaczy w każdej rozmowie.
- Nowy widok **Pamięć**: przeglądanie, edycja, dodawanie i usuwanie wpisów (pliki Markdown w folderze `memory`).
- Okno „Co nowego” po aktualizacji.
- Adres serwera aktualizacji może być podany bez ukośnika na końcu.

## 0.1.0

- Pierwsze wydanie: czat z lokalnymi modelami, tryb agenta, MCP, wyszukiwanie w sieci, kolejka i sterowanie, automatyczne aktualizacje.
