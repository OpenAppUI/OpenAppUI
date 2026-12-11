# openapp-widgets crate-bundle catalog — it (Italian).
#
# Locale-distinct translations of the en-US source bundle.
# Machine-translated: no native Italian speaker has reviewed these strings yet.

# DefaultTextContextMenu
context-menu-cut          = Taglia
context-menu-copy         = Copia
context-menu-paste        = Incolla
context-menu-select-all   = Seleziona tutto

# Correction menu — Add to Dictionary / Ignore
context-menu-add-to-dictionary = Aggiungi al dizionario
context-menu-ignore-spelling   = Ignora

# FormDialog action-row labels
form-dialog-apply         = Applica
form-dialog-cancel        = Annulla

# FindBar placeholder + button labels
find-bar-placeholder      = Trova
find-bar-replace          = Sostituisci
find-bar-replace-all      = Sostituisci tutto
find-bar-replace-with     = Sostituisci con

# FindBar match counter — `$current` / `$total`.
find-bar-no-matches       = Nessun risultato
find-bar-match-counter    = { NUMBER($current) } di { NUMBER($total) }

# Virtualized-collection selection readout (collection_a11y.rs). Italian has
# the CLDR categories one, many (1 000 000, …: « di ») and other.
collection-readout-size   = { $count ->
        [one] 1 elemento
        [many] { $count } di elementi
       *[other] { $count } elementi
    }
collection-readout-row-of = Riga { NUMBER($position) } di { NUMBER($total) }
collection-readout-cardinality = { NUMBER($count) } di { NUMBER($total) } selezionati

# Intestazione di colonna ordinabile (table_view.rs).
table-header-sorted-ascending = Ordine crescente
table-header-sorted-descending = Ordine decrescente

# Named overlay container (toast.rs).
toast-overlay-container-label = Notifiche

# Operable split divider (splitter.rs / split_view.rs).
split-divider-label = Divisore

# DateTimePicker halves (date_time_picker.rs).
date-time-picker-date-label = Data
date-time-picker-time-label = Ora

# TimePicker: campo attivo — nome del campo, poi l’ora.
time-picker-field-hour = Ora
time-picker-field-minute = Minuto
time-picker-field-second = Secondo
time-picker-field-day-period = AM/PM
time-picker-value = { $field }, { $time }

# Percent readout: CLDR's percent pattern for the language.
percent-readout = { NUMBER($value) }%

ranged-readout = { $value } (minimo { $min }, massimo { $max })
ranged-span-readout = { $low } – { $high }
progress-busy-readout = In corso
progress-spinner-name = Caricamento
toolbar-overflow-label = Altro

# Chrome words: the Wizard's footer, the About dialog, an empty
# dynamic submenu, the colour picker's cleared colour, the split button's
# caret, the command palettes.
wizard-back                  = Indietro
wizard-next                  = Avanti
wizard-finish                = Fine
wizard-cancel                = Annulla
wizard-step-of               = Passo { NUMBER($step) } di { NUMBER($count) }
wizard-step-titled           = Passo { NUMBER($step) } di { NUMBER($count) }: { $title }
about-dialog-ok              = OK
about-dialog-name            = Informazioni
menu-empty-submenu           = Nessun elemento
color-picker-no-color        = Nessun colore
split-button-show-options    = Mostra opzioni
command-palette-placeholder  = Digita un comando…
command-palette-toggle-title = Mostra o nascondi la palette dei comandi
command-palette-search-label = Cerca comandi

# Platform menus
menu-undo            = Annulla
menu-redo            = Ripristina
menu-cut             = Taglia
menu-copy            = Copia
menu-paste           = Incolla
menu-select-all      = Seleziona tutto
menu-close-window    = Chiudi finestra
menu-minimize        = Contrai
menu-zoom            = Ridimensiona
menu-quit            = Esci
menu-file            = File
menu-edit            = Composizione
menu-window          = Finestra
menu-help            = Aiuto
menu-app-about       = Informazioni su { $app }
menu-app-hide        = Nascondi { $app }
menu-app-hide-others = Nascondi altre
menu-app-show-all    = Mostra tutte
menu-app-quit        = Esci da { $app }

# SheetView
sheet-true  = VERO
sheet-false = FALSO

# Off-macOS standard application actions (lsvc-06).
menu-about = Informazioni
menu-preferences = Preferenze…
# Required field marker, a separate label part at the label face.
form-field-required-marker = obbligatorio

# Native relative page references, frozen into prepared field glyphs.
doc-field-above = sopra
doc-field-below = sotto
doc-field-on-page = a pagina { "{page}" }

# Native spreadsheet cell editor
sheet-cell-editor = Editor di cella
## Grafici — testo scritto a macchina, vedi en-US.
chart-kind-line = Grafico a linee
chart-kind-area = Grafico ad area
chart-kind-bar = Grafico a barre
chart-kind-scatter = Grafico a dispersione
chart-kind-bubble = Grafico a bolle
chart-kind-pie = Grafico a torta
chart-kind-donut = Grafico ad anello
chart-kind-sparkline = Minigrafico
chart-summary = { $kind }, { $series ->
        [one] 1 serie
        [many] { NUMBER($series) } di serie
       *[other] { NUMBER($series) } serie
    }
chart-summary-range = { $kind }, { $series ->
        [one] 1 serie
        [many] { NUMBER($series) } di serie
       *[other] { NUMBER($series) } serie
    }, { $from }–{ $to }
chart-summary-slices = { $kind }, { $count ->
        [one] 1 fetta
        [many] { NUMBER($count) } di fette
       *[other] { NUMBER($count) } fette
    }
chart-point = { $x }: { $value }
chart-percent = { $value }%
chart-accounting-negative = -{ $amount }
chart-accounting-zero = -
chart-point-series = { $x }, { $series }: { $value }
chart-point-size = { $point }, dimensione { $size }
chart-slice = { $label }: { $share } ({ $value })
chart-slice-series = { $label }, { $series }: { $share } ({ $value })
chart-trend-linear = Lineare
chart-trend-exponential = Esponenziale
chart-trend-logarithmic = Logaritmica
chart-trend-power = Potenza
chart-trend-polynomial = Polinomiale
chart-trend-moving-average = Media mobile
chart-trendline = Linea di tendenza ({ $kind })
chart-trendline-series = Linea di tendenza ({ $kind }), { $series }
chart-trendline-equation = { $trend }: { $equation }
chart-trendline-fit = { $trend }: { $equation }, { $r_squared }
chart-other = Altro
chart-state-empty = Nessun dato
chart-state-loading = Caricamento dei dati…
chart-state-error = Impossibile caricare i dati
chart-table = Tabella dati
chart-column-series = Serie
chart-column-category = Categoria
chart-column-x = X
chart-column-value = Valore
chart-column-share = Quota
chart-column-size = Dimensione
chart-legend = Legenda
chart-legend-secondary = { $series } (asse secondario)
chart-list-separator = { ", " }

## Search field.
# The search field's hint while empty.
search-field-placeholder = Cerca
# The search field's clear button (its accessible name).
search-field-clear = Cancella ricerca

## Alert / confirm.
alert-ok = OK
alert-cancel = Annulla

## Links.

## Popover.

# Accessible dismiss action for the notification banner.
notification-banner-dismiss = Chiudi

# Native pattern validation, distinct from a valid query with no matches.
find-bar-invalid-pattern = Schema non valido
find-bar-incomplete-pattern = Schema incompleto
find-bar-pattern-limit = Schema troppo grande

property-apply = Applica

property-cancel = Annulla

property-reset = Ripristina

property-mixed = Valori multipli

filter-add-rule = Aggiungi regola

filter-add-group = Aggiungi gruppo

filter-remove = Rimuovi

filter-move-up = Sposta su

filter-move-down = Sposta giù

filter-match = Corrispondenza

filter-field = Campo

filter-operator = Operatore

filter-value = Valore

filter-add-value = Aggiungi valore

property-search = Cerca proprietà

filter-move-to-group = Sposta nel gruppo

# Read-only text comparison
diff-original = Originale
diff-modified = Modificato
diff-unified = Differenze unificate
diff-side-by-side = Affiancati
diff-previous = Modifica precedente
diff-next = Modifica successiva
diff-cancel = Annulla confronto
diff-pending = Confronto in corso…
diff-executor-required = I confronti grandi richiedono un esecutore asincrono.
diff-cancelled = Confronto annullato
diff-size-limit = I testi superano il limite di dimensione.
diff-work-limit = Il confronto supera il limite di calcolo.
diff-hunk-summary = Modifica { NUMBER($current) } di { NUMBER($total) }: − originale { $original }; + modificato { $modified }
diff-change-count = { $count ->
    [one] { NUMBER($count) } modifica
    [many] { NUMBER($count) } di modifiche
   *[other] { NUMBER($count) } modifiche
}
diff-empty-range = dopo la riga { NUMBER($line) }
diff-line-range = righe { NUMBER($start) }–{ NUMBER($end) }

# Canvas editors
timeline-title = Sequenza temporale
timeline-ruler = Righello temporale; trascina per spostare la testina
timeline-earlier = Sposta prima
timeline-later = Sposta dopo
timeline-playhead = Testina (tick)
timeline-start = Inizio (tick)
timeline-end = Fine (tick)
timeline-track = ID traccia
editor-zoom-in = Ingrandisci
editor-zoom-out = Riduci
editor-cancel = Annulla modifica
editor-no-selection = Seleziona un oggetto modificabile
editor-name = Nome
timeline-marker-time = Tempo del marcatore
graph-title = Grafo di nodi
graph-node = Nodo
graph-input = Ingresso
graph-output = Uscita
graph-edge = Connessione
graph-port-help = Attiva un’uscita e poi un ingresso; Esc annulla.
graph-connecting = Connessione dalla porta
graph-connect-help = Scegli un’uscita e un ingresso per collegarli senza trascinare.
graph-connect = Collega
graph-unlimited = Connessioni illimitate
graph-position-x = X
graph-position-y = Y
editor-locked = Bloccato
editor-delete = Elimina selezione
editor-copy = Copia nodo
editor-paste = Incolla nodi

image-source-failed = Impossibile leggere o decodificare l’immagine.

scene-fit = Adatta (Home)
scene-logical-size = 100% logico
scene-device-size = Pixel fisici 1:1
scene-rotate-left = Ruota a sinistra
scene-rotate-right = Ruota a destra
scene-reset-rotation = Azzera rotazione
scene-mode-fit = Adatta
scene-mode-manual = Manuale
scene-set-zoom = Imposta zoom (%)
scene-zoom-status = { $mode }: { NUMBER($percent) }%

tree-grid-toggle = Espandi o comprimi la riga

# Physical print preview; page layout and output share the accepted document.
preview-title = Anteprima di stampa
preview-previous = Pagina precedente
preview-next = Pagina successiva
preview-page-status = Pagina { NUMBER($page) } di { NUMBER($count) }
preview-selected-page = { $page } (corrente)
preview-go-page = Vai alla pagina
preview-fit-page = Adatta pagina
preview-fit-width = Adatta larghezza
preview-actual-size = 100%
preview-zoom-status = { NUMBER($percent) }%
preview-page-canvas = Pagina di stampa. Pagina su e Pagina giù navigano; i tasti freccia spostano; più e meno ingrandiscono.
preview-thumbnails = Miniature delle pagine
preview-export = Esporta PDF
preview-print = Stampa…
preview-print-pending = Stampa in corso…
preview-print-completed = Lavoro di stampa completato
preview-print-cancelled = Stampa annullata
preview-print-failed = Stampa non riuscita: { $reason }
preview-source-text = Testo sorgente del documento
preview-page-setup = Imposta pagina
preview-setup-unavailable = L’impostazione della pagina richiede un documento proprio e nessun lavoro di stampa in sospeso.
preview-source-changed = Il documento è cambiato; annulla per ricaricare l’impostazione della pagina.
preview-paper = Carta
preview-letter = Lettera USA
preview-a4 = A4
preview-custom = Personalizzato
preview-orientation = Orientamento
preview-portrait = Verticale
preview-landscape = Orizzontale
preview-width = Larghezza carta
preview-height = Altezza carta
preview-margin-top = Margine superiore
preview-margin-right = Margine destro
preview-margin-bottom = Margine inferiore
preview-margin-left = Margine sinistro
preview-units = Le dimensioni usano le unità del documento; i punti PDF per unità vengono mantenuti all’applicazione. Le sostituzioni di sezione restano parte del documento.
preview-print-unsupported = La stampa non è disponibile su questa piattaforma.
preview-print-invalid-pdf = La stampante non è riuscita ad aprire il PDF preparato.
preview-thumbnail = Pagina { NUMBER($page) }
preview-current-thumbnail = • Pagina { NUMBER($page) }
preview-page-hint = Pagina
preview-document-text = Testo del documento

# Buildout widget messages: filter labels, validation and edit errors shown in
# each widget's error summary, and construction errors. filter-error-depth and
# filter-error-size spell filter_builder's MAX_DEPTH (8) and MAX_NODES (200).
filter-op-equals = uguale a
filter-op-not-equals = diverso da
filter-op-less = minore di
filter-op-less-equal = al massimo
filter-op-greater = maggiore di
filter-op-greater-equal = almeno
filter-op-between = tra
filter-op-in = in
filter-op-contains = contiene
filter-op-starts-with = inizia con
filter-op-ends-with = termina con
filter-op-is-null = è nullo
filter-op-is-not-null = non è nullo
filter-logic-and = E
filter-logic-or = O
filter-group-name = Gruppo { NUMBER($id) }
filter-value-numbered = Valore { NUMBER($index) }
filter-rule-removed = Regola rimossa
filter-error-duplicate-field = ID campo dello schema duplicato
filter-error-choice-type = Il tipo di scelta differisce dal campo
filter-error-depth = La profondità massima di annidamento è 8
filter-error-duplicate-node = ID nodo duplicato
filter-error-empty-group = Questo gruppo richiede una regola
filter-error-unknown-field = Campo sconosciuto
filter-error-operator-incompatible = L’operatore non è compatibile con il campo
filter-error-operands-required = Completa gli operandi obbligatori
filter-error-operand-invalid = Tipo di operando o scelta non validi
filter-error-bounds-order = Il limite inferiore supera il limite superiore
filter-error-size = La dimensione massima del filtro è di 200 nodi
filter-error-applied-changed = Il filtro applicato è cambiato; annulla per ricaricare
filter-error-ids-exhausted = Gli ID dei nodi del filtro sono esauriti
filter-error-no-fields = Nessun campo disponibile
filter-error-unknown-group = Gruppo sconosciuto
filter-error-unknown-node = Nodo o radice sconosciuti
filter-error-move-into-self = Impossibile spostare un nodo in sé stesso
filter-error-move-into-descendant = Impossibile spostare un gruppo in un suo discendente
filter-error-invalid-destination = Posizione di destinazione non valida
filter-error-earlier-operand = Completa prima l’operando precedente
property-error-source-changed = L’origine è cambiata; annulla per ricaricare.
property-error-read-only = Questa proprietà è di sola lettura.
property-error-revision-changed = La revisione della destinazione o dell’origine è cambiata; annulla per ricaricare.
property-error-unavailable = Questa proprietà non è disponibile.
property-error-no-default = Nessun valore predefinito disponibile.
property-error-duplicate-id = ID proprietà dell’ispettore duplicato: { $id }
editor-preparation-invalid = Correggi il valore non valido prima di applicare.
editor-preparation-composing = Completa la composizione del testo prima di applicare.
editor-preparation-disabled = Questo campo è disattivato.
number-field-mixed-values = Valori multipli
number-field-no-selection = Nessuna selezione
number-field-edit-not-applied = Impossibile applicare la modifica
number-field-value-required = È richiesto un numero
number-field-invalid-number = Numero non valido
number-field-not-finite = Il numero deve essere finito
editor-error-document-unavailable = Il documento non è disponibile
editor-error-finish-current-edit = Completa o annulla prima la modifica corrente
editor-error-document-changed = Il documento è cambiato durante questa modifica
editor-error-revision-exhausted = Revisioni del documento esaurite
editor-error-gesture-rejected = Il gesto è stato rifiutato
editor-error-select-object = Seleziona un oggetto
editor-error-object-removed = L’oggetto è stato rimosso
graph-node-locked-label = { $label } (bloccato)
graph-error-finish-node-edit-first = Completa o annulla prima la modifica del nodo
graph-error-node-edit-active = Una modifica del nodo è già in corso
graph-error-finish-connection-first = Completa o annulla prima la connessione
graph-error-node-removed = Il nodo è stato rimosso
graph-error-node-locked = Il nodo è bloccato
graph-error-finish-node-edit = Completa prima la modifica del nodo
graph-error-output-port-removed = La porta di uscita è stata rimossa
graph-error-input-port-removed = La porta di ingresso è stata rimossa
graph-error-start-from-output = Inizia da una porta di uscita
graph-error-connection-changed = Il grafo è cambiato durante questa connessione
graph-error-graph-changed = Il grafo è cambiato durante questa modifica
graph-error-port-removed = La porta è stata rimossa
graph-error-edge-removed = La connessione è stata rimossa
graph-error-choose-output-port = Scegli prima una porta di uscita
graph-error-choose-output = Scegli prima un’uscita
graph-error-select-node = Seleziona un nodo
graph-error-clipboard-empty = Gli appunti non contengono testo del grafo
graph-error-no-active-move = Nessuno spostamento di nodo in corso
graph-error-size-limit = Limite di dimensione del grafo superato
graph-error-ids-unique = Gli ID del grafo devono essere diversi da zero e univoci
graph-error-invalid-node = Posizione o etichetta del nodo non valida
graph-error-invalid-port = Una porta richiede un nodo esistente e una chiave di tipo limitata
graph-error-type-mismatch = Collega un’uscita a un ingresso dello stesso tipo
graph-error-duplicate-connection = Questa connessione esiste già
graph-error-port-capacity = Capacità della porta superata
graph-error-cycle = Questo grafo non consente cicli orientati
graph-error-paste-offset = Lo scostamento di incolla deve essere finito
graph-error-ids-exhausted = ID del grafo esauriti
graph-error-clipboard-version = Versione degli appunti del grafo non supportata
graph-error-copy-selection = Seleziona nodi esistenti da copiare
graph-error-clipboard-size = Limite di dimensione degli appunti del grafo superato
timeline-error-timebase = Base temporale o frequenza fotogrammi non valida
timeline-error-timebase-inexact = La base temporale non può rappresentare esattamente questo fotogramma
timeline-error-time-overflow = Overflow del tempo della sequenza temporale
timeline-error-ticks-positive = I tick al secondo devono essere positivi
timeline-error-size-limit = Limite di dimensione della sequenza temporale superato
timeline-error-ids-unique = Gli ID della sequenza temporale devono essere diversi da zero e univoci
timeline-error-invalid-clip = Una clip richiede una traccia esistente e un intervallo semiaperto positivo
timeline-error-clip-duration-overflow = Overflow della durata della clip
timeline-error-duration-overflow = Overflow della durata
timeline-error-clip-removed = La clip è stata rimossa
timeline-error-clip-locked = La clip o la traccia è bloccata
timeline-error-track-removed = La traccia è stata rimossa
timeline-error-track-not-empty = Si possono rimuovere solo tracce vuote e non bloccate
timeline-error-target-track-locked = La traccia di destinazione è bloccata
timeline-error-track-locked = La traccia è bloccata
timeline-error-marker-removed = Il marcatore è stato rimosso
timeline-error-coordinate-not-finite = La coordinata della sequenza temporale non è finita
timeline-error-coordinate-overflow = Overflow della coordinata della sequenza temporale
timeline-error-finish-pointer-edit = Completa o annulla prima la modifica con il puntatore
timeline-error-clip-edit-active = Una modifica della clip è già in corso
timeline-error-edit-active = Una modifica è già in corso
timeline-error-no-target-track = Nessuna traccia di destinazione
timeline-error-select-clip = Seleziona una clip
timeline-error-select-clip-or-marker = Seleziona una clip o un marcatore
timeline-error-no-active-clip-edit = Nessuna modifica della clip in corso
timeline-error-preview-active-clip = L’anteprima deve spostare o tagliare la clip attiva
timeline-error-snap-positive = Il passo di aggancio deve essere positivo
preview-error-unavailable = Nessuna pagina di stampa preparata disponibile
preview-error-busy = Un lavoro di stampa è ancora in sospeso
preview-error-retired = L’anteprima di stampa è stata rimossa
preview-error-invalid-setup = L’impostazione della pagina richiede un documento e carta e margini validi
tree-grid-error-tree-column = La colonna dell’albero deve essere una delle colonne dichiarate
tree-grid-error-duplicate-column = Gli ID delle colonne devono essere univoci

menu-shortcut-shadowed = Scorciatoia sostituita
menu-shortcut-focused-editor = Editor attivo
menu-shortcut-unavailable = Scorciatoia non disponibile

# Typed token selection
token-retired = Questo campo di selezione è stato rimosso.
token-read-only = Questo campo è di sola lettura.
token-invalid-source = Le chiavi delle selezioni e delle opzioni devono essere univoche.
token-duplicate = Questo elemento è già selezionato.
token-unavailable = Questo elemento non è disponibile per questa operazione.
token-limit = È stato raggiunto il limite di selezione.
token-added = { $item } aggiunto.
token-removed = { $item } rimosso.
token-cleared = Tutti gli elementi rimovibili sono stati rimossi.
token-title = Elementi selezionati
token-missing-label = Selezione non disponibile
token-clear = Cancella elementi rimovibili
token-query = Aggiungi elemento

# Native Kanban board
kanban-invalid-source = Gli identificatori devono essere univoci e riferirsi a colonne esistenti.
kanban-card-missing = Questa scheda è stata rimossa.
kanban-column-missing = Questa colonna è stata rimossa.
kanban-locked = Questa scheda o colonna è bloccata.
kanban-target-missing = La scheda di destinazione è stata rimossa o spostata.
kanban-retired = Questa bacheca è stata rimossa.
kanban-read-only = Questa bacheca è di sola lettura.
kanban-conflict = La bacheca è cambiata durante lo spostamento.
kanban-moved = { $item } spostato in { $column }.
kanban-title = Bacheca
kanban-empty = Nessuna scheda
kanban-to-column = Sposta nella colonna
kanban-up = Sposta su
kanban-down = Sposta giù
kanban-top = Sposta in cima
kanban-bottom = Sposta in fondo
kanban-move = Sposta…
kanban-card-name = { $item }, { $column }
kanban-selected = Scheda selezionata
kanban-card = Scheda
kanban-before = Sposta prima della scheda

# Pivot aggregation and civil schedule controls.
pivot-title = Tabella pivot
pivot-total = Totale generale
pivot-missing = Mancante
pivot-error = Errore di aggregazione
pivot-config = Configura tabella pivot
pivot-conflict = La configurazione accettata è cambiata; annulla per ricaricare.
pivot-rows = Dimensioni delle righe
pivot-columns = Dimensioni delle colonne
pivot-measures = Misure
pivot-group = Gruppo
pivot-drill = Mostra record di origine
pivot-retired = La vista pivot è stata rimossa.
schedule-title = Calendario
schedule-limit = Limite del calendario superato.
schedule-invalid = Appuntamento o intervallo di date non valido.
schedule-fold = Quest’ora ricorre due volte. Scegli uno scarto.
schedule-gap = Quest’ora non esiste nel fuso selezionato.
schedule-loading = Caricamento appuntamenti o periodo incompleto.
schedule-missing = Questo appuntamento non esiste più.
schedule-locked = Appuntamento bloccato
schedule-zone-error = Errore di fuso orario
schedule-retired = Il calendario è stato rimosso.
schedule-read-only = Questo calendario è di sola lettura.
schedule-conflict = Il calendario è cambiato; annulla per ricaricare.
schedule-incomplete = Carica questo periodo prima di modificare gli appuntamenti.
schedule-finish-edit = Applica o annulla prima la bozza corrente.
schedule-applied = Calendario aggiornato.
schedule-new = Nuovo appuntamento
schedule-select = Seleziona o crea un appuntamento.
schedule-empty = Nessun appuntamento in questo periodo.
schedule-skipped = Questa data civile è stata saltata in questo fuso.
schedule-day-ended = Questa giornata locale è terminata.
schedule-edit-event = Modifica appuntamento
schedule-all-day = Tutto il giorno (data finale esclusa)
schedule-event-title = Titolo dell’appuntamento
schedule-start-date = Data iniziale
schedule-start-time = Ora iniziale
schedule-end-date = Data finale (esclusa)
schedule-end-time = Ora finale
schedule-start = Inizio
schedule-end = Fine
schedule-start-fold = Occorrenza dell’ora iniziale
schedule-end-fold = Occorrenza dell’ora finale
schedule-require-choice = Scegli se l’ora si ripete
schedule-earlier = Istante precedente
schedule-later = Istante successivo
schedule-delete = Elimina appuntamento
schedule-previous = Periodo precedente
schedule-next = Periodo successivo
schedule-date = Data visibile
schedule-agenda = Agenda
schedule-day = Giorno
schedule-week = Settimana
schedule-mode = Vista del calendario
schedule-zone = Fuso orario di visualizzazione
schedule-create = Crea appuntamento
schedule-move-previous = Sposta alla data precedente
schedule-move-next = Sposta alla data successiva
schedule-extend = Estendi di 15 minuti / un giorno
schedule-shorten = Riduci di 15 minuti / un giorno
schedule-selected = Appuntamento selezionato
# Composition of already-translated parts: order and separators.
pivot-column-name = { $path } · { $measure }
pivot-error-detail = { $label }: { $error }
# A validation summary row: the field's name, then its message.
form-validation-summary-row = { $label }: { $message }
schedule-instant = { $time } UTC{ $offset }
schedule-event-name = { $title } · { $range } · { $action }
schedule-range-all-day = { $label } · { $start } — { $end }
schedule-range-timed = { $start_date } { $start_time } — { $end_date } { $end_time } · { $zone } · { $duration }
schedule-day-header =
    { $date }
    { $hours }
schedule-caption = { $date } · { $zone }
schedule-selected-event = { $label } · { $name }
schedule-locked-title = { $label } · { $title }
schedule-fold-choice = { $label }: { $earlier } ({ $earlier_unix }) / { $later } ({ $later_unix })
pivot-invalid-spec = Configurazione pivot non valida.
pivot-unavailable = I dati di origine non sono disponibili.
pivot-limit = Limite di aggregazione superato.
pivot-duplicate = Le chiavi di origine devono essere univoche.
pivot-type = Un valore di origine ha un tipo errato.
pivot-nonfinite = Un valore numerico non è finito.
pivot-overflow = Il valore aggregato supera l’intervallo numerico.
pivot-source-changed = L’origine è cambiata durante l’aggregazione.
schedule-unknown-zone = Fuso orario sconosciuto.
schedule-invalid-clock = Data civile o ora non valida.
schedule-out-of-range = L’ora non rientra nell’intervallo supportato.

# Paged collection status and native actions.
paging-loaded = { NUMBER($loaded) } caricati
paging-loaded-total = { NUMBER($loaded) } di { NUMBER($total) } caricati
paging-loading = Caricamento
paging-failed = Caricamento non riuscito
paging-retired = Caricamento interrotto
paging-cancelled = Caricamento annullato
paging-end = Tutti gli elementi caricati
paging-limit = Limite di conservazione raggiunto
paging-more = Altri elementi disponibili
paging-load-more = Carica altro
paging-retry = Riprova
paging-pause = Sospendi caricamento automatico
paging-resume = Riprendi caricamento automatico
paging-paused = Caricamento automatico sospeso

paging-retained = { NUMBER($retained) } conservati in questa finestra
paging-retention-blocked = I record conservati sono ancora in uso. Termina la modifica o scorri oltre, poi riprova

paging-load-before = Carica precedenti
paging-retry-before = Riprova record precedenti
paging-loading-before = Caricamento dei record precedenti

content-status-loading = Caricamento…
content-status-refreshing = Aggiornamento…
content-status-empty = Ancora nessun elemento
content-status-filtered-empty = Nessun elemento corrisponde al filtro attuale
content-status-failed = Impossibile caricare
content-status-interrupted = Caricamento interrotto
content-status-retired = Non più disponibile

# The component preview runner's own toolbar.
preview-controls = Controlli dell’anteprima
preview-reset-fixture = Reimposta fixture
preview-appearance-light = Chiaro
preview-appearance-dark = Scuro
preview-appearance-system = Sistema
document-action-save = Salva
document-action-save-as = Salva con nome…
document-close-title = Salvare le modifiche prima di chiudere?
document-close-save = Salva le modifiche
document-close-discard = Scarta le modifiche
document-close-cancel = Continua a modificare
document-untitled = Senza titolo
document-error-busy = Un’altra operazione sul documento è in corso
document-error-unsettled = Completa la composizione o l’anteprima della modifica prima di salvare o chiudere
document-error-retired = Questo documento è stato chiuso
document-error-stale = Il documento è cambiato; conferma di nuovo l’operazione
document-error-no-location = Scegli una posizione con Salva con nome
document-error-external-change = Il file è cambiato sul disco; scegli Salva con nome o sovrascrivilo esplicitamente
