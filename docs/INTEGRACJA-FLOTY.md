# lLLM · plan delegowanego wykonawcy (P0–P1)

lLLM pozostaje samodzielnym klientem modeli i MCP, a we flocie otrzymuje rolę wykonawcy od lOrchestra. Aktualny silnik agenta jest używany ponownie; punkt wejścia `chat_agent` oraz część obsługi stanu i zdarzeń zależą dziś od AppHandle. Działa najmniejsza wersja: `lLLM --execute` (jedno zlecenie ze standardowego wejścia, narzędzia plikowe w bieżącym folderze). Poniższy pełny tryb nie jest jeszcze zaimplementowany. [Plan](../../PLAN-ROZWOJU.md) · [Kontrakt](../../KONTRAKTY-FLOTY.md)

## P0-06

1. Wydziel użyteczną usługę istniejącego agenta i porty do sesji/bazy/modelu, uprawnień, narzędzi, dziennika, anulowania, pytań oraz postępu. Atlas kodu: [agent.rs](../src-tauri/src/agent.rs), [commands/chat/agent.rs](../src-tauri/src/commands/chat/agent.rs), [mcp_client.rs](../src-tauri/src/mcp_client.rs). Oddziel Tauri od logiki wymaganej do pracy w trybie bez GUI.
2. Dodaj tryb `--mcp-executor` lub adapter o równoważnym schemacie. `start_run/get_run/get_run_events/cancel_run` przyjmują przydzielony runId, snapshot briefu, scope worktree, profil modelu i politykę. Idempotencja startu, trwałe zdarzenia, odczyt po restarcie i anulowanie. Ścieżki rozwiązuje zaufany runtime, a model nie może wskazywać dowolnego katalogu lub sekretu.
3. Towarzyszące wywołania lLLM → lOrchestra: odczyt przypisanej wersji briefu, `report_question` i `report_result`. Pytanie ma ID oraz stan needs_input; odpowiedź nie nadpisuje starej decyzji. Przy pierwszym MVP nowa próba może zastąpić wznowienie. lLLM może konsultować odczytowo lMock zgodnie z przypiętą rewizją; lOrchestra zatwierdza następstwa zmian.
4. Delegowany profil ma jawne granice narzędzi plikowych, shell, sieci, zarządzania MCP i procesu. Uprawnienie lTask oraz sekrety wydawnicze pozostają wyłącznie po stronie lOrchestra. Zwykła samodzielna sesja lLLM zachowuje własną konfigurację, zgodę użytkownika i interoperacyjność.
5. Wynik wykonawcy identyfikuje runId, worktree i stan, nie zatwierdza sam testów ani odbioru lTask. lOrchestra wytwarza dowody przez lTest. Tryb executor i desktop używają tej samej logiki domenowej, lecz różnią się portami i warstwą procesu.

**Odbiór P0:** sesja lOrchestra uruchamia delegowany test bez klikania GUI lLLM; worker czyta i edytuje dwa lokalne pliki, zgłasza pytanie, odpowiada na cancel, zwraca wynik pod tym samym runId; po restarcie i ponowieniu są zachowane istniejące kroki. Zwykły czat i MCP standalone przechodzą regresję, a delegowany profil nie odkrywa bezpośrednio lTask.

## P1

- Wersjonowany pakiet kontekstu od lOrchestra: ADR, kryteria, źródła repo, mapa makiet, baseline, wynik poprzedniej próby. Wczytywanie na żądanie i pomiar rozmiaru.
- Budżet kroków, modelu, context window i zasobów wraz z czytelnym statusem wyczerpania; zgodny profil połączeń i jawna zmiana modelu. Metadane wykonania dla benchmarków lTest/lBench.
- Wsparcie niezależnego wykonawcy lub recenzenta oraz kompatybilnych CLI przez adapter lOrchestra. lLLM pozostaje klientem lokalnych i zewnętrznych usług skonfigurowanych przez użytkownika.
- Wydziel widok czatu, nawigację, adapter IPC i usługę jako osadzalny moduł Angular/Rust dla lStudio. Przed tym etapem sprawdź rzeczywiste widoki w P0-00.

Zachowaj istniejące zachowania, publiczne kontrakty modelu, ustawienia, i18n, profile i cykl wydań standalone. [Dokumentacja rozwoju](DEVELOPMENT.md)

