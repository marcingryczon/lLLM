# Zmiany w lLLM

Sekcja `## <wersja>` trafia do `latest.json` przy `npm run installer` i pokazuje się po aktualizacji w oknie „Co nowego”.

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
