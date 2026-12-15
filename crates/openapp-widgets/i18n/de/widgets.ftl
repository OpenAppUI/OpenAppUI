# openapp-widgets crate-bundle catalog — de (German).
#
# Locale-distinct translations of the en-US source bundle (covered by the
# localized widget end-to-end tests).

# DefaultTextContextMenu
context-menu-cut          = Ausschneiden
context-menu-copy         = Kopieren
context-menu-paste        = Einfügen
context-menu-select-all   = Alles auswählen

# Correction menu — Add to Dictionary / Ignore (machine-translated)
context-menu-add-to-dictionary = Zum Wörterbuch hinzufügen
context-menu-ignore-spelling   = Ignorieren

# FormDialog action-row labels
form-dialog-apply         = Anwenden
form-dialog-cancel        = Abbrechen

# FindBar placeholder + button labels
find-bar-placeholder      = Suchen
find-bar-replace          = Ersetzen
find-bar-replace-all      = Alle ersetzen
find-bar-replace-with     = Ersetzen durch

# FindBar match counter — `$current` / `$total` plural-bearing args.
find-bar-no-matches       = Keine Treffer
find-bar-match-counter    = { NUMBER($current) } von { NUMBER($total) }

# Virtualized-collection selection readout (collection_a11y.rs) — the audible
# `value` the ListView / TableView / VirtualList / Tree / open-list container
# node speaks. See the en-US bundle for the per-key semantics.
collection-readout-size   = { $count ->
        [one] 1 Element
       *[other] { $count } Elemente
    }
collection-readout-row-of = Zeile { NUMBER($position) } von { NUMBER($total) }
collection-readout-cardinality = { NUMBER($count) } von { NUMBER($total) } ausgewählt

# Sortierbare Tabellenspalte (table_view.rs) — siehe en-US-Katalog.
table-header-sorted-ascending = Aufsteigend sortiert
table-header-sorted-descending = Absteigend sortiert

# Named overlay container (toast.rs) — siehe en-US-Katalog.
toast-overlay-container-label = Benachrichtigungen

# Operable split divider (splitter.rs / split_view.rs) — the default accessible
# NAME of the divider a user moves (AxRole::Splitter), so VoiceOver
# announces "Divider, splitter" instead of an unnamed control.
split-divider-label = Trennlinie

# DateTimePicker halves (date_time_picker.rs): each half names itself; the
# composite's own label names the group around them.
date-time-picker-date-label = Datum
date-time-picker-time-label = Uhrzeit

# TimePicker: aktives Feld — Feldname, dann die Uhrzeit.
time-picker-field-hour = Stunde
time-picker-field-minute = Minute
time-picker-field-second = Sekunde
time-picker-field-day-period = Tageshälfte
time-picker-value = { $field }, { $time }

# Percent readout: CLDR's percent pattern for the language.
percent-readout = { NUMBER($value) } %

ranged-readout = { $value } (Minimum { $min }, Maximum { $max })
ranged-span-readout = { $low } – { $high }
progress-busy-readout = In Bearbeitung
progress-spinner-name = Wird geladen
toolbar-overflow-label = Mehr

# Chrome words: the Wizard's footer, the About dialog, an empty
# dynamic submenu, the colour picker's cleared colour, the split button's
# caret, the command palettes.
wizard-back                  = Zurück
wizard-next                  = Weiter
wizard-finish                = Fertigstellen
wizard-cancel                = Abbrechen
wizard-step-of               = Schritt { NUMBER($step) } von { NUMBER($count) }
wizard-step-titled           = Schritt { NUMBER($step) } von { NUMBER($count) }: { $title }
about-dialog-ok              = OK
about-dialog-name            = Über
menu-empty-submenu           = Keine Objekte
color-picker-no-color        = Keine Farbe
split-button-show-options    = Optionen anzeigen
command-palette-placeholder  = Befehl eingeben…
command-palette-toggle-title = Befehlspalette ein-/ausblenden
command-palette-search-label = Befehle durchsuchen

# Platform menus
menu-undo            = Widerrufen
menu-redo            = Wiederholen
menu-cut             = Ausschneiden
menu-copy            = Kopieren
menu-paste           = Einfügen
menu-select-all      = Alles auswählen
menu-close-window    = Fenster schließen
menu-minimize        = Im Dock ablegen
menu-zoom            = Zoomen
menu-quit            = Beenden
menu-file            = Ablage
menu-edit            = Bearbeiten
menu-window          = Fenster
menu-help            = Hilfe
menu-app-about       = Über { $app }
menu-app-hide        = { $app } ausblenden
menu-app-hide-others = Andere ausblenden
menu-app-show-all    = Alle einblenden
menu-app-quit        = { $app } beenden

# SheetView
sheet-true  = WAHR
sheet-false = FALSCH

# Off-macOS standard application actions (lsvc-06).
menu-about = Über
menu-preferences = Einstellungen…
# Required field marker, a separate label part at the label face.
form-field-required-marker = erforderlich

# Native relative page references, frozen into prepared field glyphs.
doc-field-above = oben
doc-field-below = unten
doc-field-on-page = auf Seite { "{page}" }

# Native spreadsheet cell editor
sheet-cell-editor = Zelleneditor
## Diagramme — siehe en-US-Katalog.
chart-kind-line = Liniendiagramm
chart-kind-area = Flächendiagramm
chart-kind-bar = Balkendiagramm
chart-kind-scatter = Streudiagramm
chart-kind-bubble = Blasendiagramm
chart-kind-pie = Kreisdiagramm
chart-kind-donut = Ringdiagramm
chart-kind-sparkline = Sparkline
chart-summary = { $kind }, { $series ->
        [one] 1 Reihe
       *[other] { NUMBER($series) } Reihen
    }
chart-summary-range = { $kind }, { $series ->
        [one] 1 Reihe
       *[other] { NUMBER($series) } Reihen
    }, { $from }–{ $to }
chart-summary-slices = { $kind }, { $count ->
        [one] 1 Segment
       *[other] { NUMBER($count) } Segmente
    }
chart-point = { $x }: { $value }
chart-percent = { $value } %
chart-accounting-negative = -{ $amount }
chart-accounting-zero = -
chart-point-series = { $x }, { $series }: { $value }
chart-point-size = { $point }, Größe { $size }
chart-slice = { $label }: { $share } ({ $value })
chart-slice-series = { $label }, { $series }: { $share } ({ $value })
chart-trend-linear = Linear
chart-trend-exponential = Exponentiell
chart-trend-logarithmic = Logarithmisch
chart-trend-power = Potenz
chart-trend-polynomial = Polynomisch
chart-trend-moving-average = Gleitender Durchschnitt
chart-trendline = Trendlinie ({ $kind })
chart-trendline-series = Trendlinie ({ $kind }), { $series }
chart-trendline-equation = { $trend }: { $equation }
chart-trendline-fit = { $trend }: { $equation }, { $r_squared }
chart-other = Sonstige
chart-state-empty = Keine Daten
chart-state-loading = Daten werden geladen…
chart-state-error = Die Daten konnten nicht geladen werden
chart-table = Datentabelle
chart-column-series = Reihe
chart-column-category = Kategorie
chart-column-x = X
chart-column-value = Wert
chart-column-share = Anteil
chart-column-size = Größe
chart-legend = Legende
chart-legend-secondary = { $series } (Sekundärachse)
chart-list-separator = { ", " }

## Search field.
# The search field's hint while empty.
search-field-placeholder = Suchen
# The search field's clear button (its accessible name).
search-field-clear = Suche löschen

## Alert / confirm.
alert-ok = OK
alert-cancel = Abbrechen

## Links.

## Popover.

# Accessible dismiss action for the notification banner.
notification-banner-dismiss = Schließen

# Native pattern validation, distinct from a valid query with no matches.
find-bar-invalid-pattern = Ungültiges Muster
find-bar-incomplete-pattern = Unvollständiges Muster
find-bar-pattern-limit = Muster zu groß

property-apply = Anwenden

property-cancel = Abbrechen

property-reset = Zurücksetzen

property-mixed = Mehrere Werte

filter-add-rule = Regel hinzufügen

filter-add-group = Gruppe hinzufügen

filter-remove = Entfernen

filter-move-up = Nach oben

filter-move-down = Nach unten

filter-match = Verknüpfung

filter-field = Feld

filter-operator = Operator

filter-value = Wert

filter-add-value = Wert hinzufügen

property-search = Eigenschaften suchen

filter-move-to-group = In Gruppe verschieben

# Read-only text comparison
diff-original = Original
diff-modified = Geändert
diff-unified = Vereinheitlichter Vergleich
diff-side-by-side = Nebeneinander
diff-previous = Vorherige Änderung
diff-next = Nächste Änderung
diff-cancel = Vergleich abbrechen
diff-pending = Vergleich läuft…
diff-executor-required = Große Vergleiche benötigen einen asynchronen Executor.
diff-cancelled = Vergleich abgebrochen
diff-size-limit = Die Eingaben überschreiten die Größenbegrenzung.
diff-work-limit = Der Vergleich überschreitet die Aufwandsbegrenzung.
diff-hunk-summary = Änderung { NUMBER($current) } von { NUMBER($total) }: − Original { $original }; + geändert { $modified }
diff-change-count = { $count ->
    [one] { NUMBER($count) } Änderung
   *[other] { NUMBER($count) } Änderungen
}
diff-empty-range = nach Zeile { NUMBER($line) }
diff-line-range = Zeilen { NUMBER($start) }–{ NUMBER($end) }

# Canvas editors
timeline-title = Zeitleiste
timeline-ruler = Zeitlineal; zum Verschieben des Abspielkopfs ziehen
timeline-earlier = Früher verschieben
timeline-later = Später verschieben
timeline-playhead = Abspielkopf (Ticks)
timeline-start = Beginn (Ticks)
timeline-end = Ende (Ticks)
timeline-track = Spur-ID
editor-zoom-in = Vergrößern
editor-zoom-out = Verkleinern
editor-cancel = Bearbeitung abbrechen
editor-no-selection = Ein bearbeitbares Objekt auswählen
editor-name = Name
timeline-marker-time = Marker-Zeitpunkt
graph-title = Knotengraph
graph-node = Knoten
graph-input = Eingang
graph-output = Ausgang
graph-edge = Verbindung
graph-port-help = Ausgang und dann Eingang aktivieren; Escape bricht ab.
graph-connecting = Verbinden von Anschluss
graph-connect-help = Ausgang und Eingang wählen, um ohne Ziehen zu verbinden.
graph-connect = Verbinden
graph-unlimited = Unbegrenzte Verbindungen
graph-position-x = X
graph-position-y = Y
editor-locked = Gesperrt
editor-delete = Auswahl löschen
editor-copy = Knoten kopieren
editor-paste = Knoten einfügen

image-source-failed = Das Bild konnte nicht gelesen oder dekodiert werden.

scene-fit = Einpassen (Pos1)
scene-logical-size = 100 % logisch
scene-device-size = 1:1 Gerätepixel
scene-rotate-left = Nach links drehen
scene-rotate-right = Nach rechts drehen
scene-reset-rotation = Drehung zurücksetzen
scene-mode-fit = Einpassen
scene-mode-manual = Manuell
scene-set-zoom = Zoom setzen (%)
scene-zoom-status = { $mode }: { NUMBER($percent) }%

tree-grid-toggle = Zeile auf- oder zuklappen

# Physical print preview; page layout and output share the accepted document.
preview-title = Druckvorschau
preview-previous = Vorherige Seite
preview-next = Nächste Seite
preview-page-status = Seite { NUMBER($page) } von { NUMBER($count) }
preview-selected-page = { $page } (aktuell)
preview-go-page = Gehe zu Seite
preview-fit-page = Ganze Seite
preview-fit-width = Seitenbreite
preview-actual-size = 100 %
preview-zoom-status = { NUMBER($percent) } %
preview-page-canvas = Druckseite. Bild auf und Bild ab blättern; Pfeiltasten verschieben; Plus und Minus zoomen.
preview-thumbnails = Seitenminiaturen
preview-export = Als PDF exportieren
preview-print = Drucken…
preview-print-pending = Wird gedruckt…
preview-print-completed = Druckauftrag abgeschlossen
preview-print-cancelled = Drucken abgebrochen
preview-print-failed = Drucken fehlgeschlagen: { $reason }
preview-source-text = Quelltext des Dokuments
preview-page-setup = Seite einrichten
preview-setup-unavailable = Die Seiteneinrichtung erfordert ein eigenes Dokument und keinen laufenden Druckauftrag.
preview-source-changed = Das Dokument wurde geändert; abbrechen, um die Seiteneinrichtung neu zu laden.
preview-paper = Papier
preview-letter = US-Letter
preview-a4 = A4
preview-custom = Benutzerdefiniert
preview-orientation = Ausrichtung
preview-portrait = Hochformat
preview-landscape = Querformat
preview-width = Papierbreite
preview-height = Papierhöhe
preview-margin-top = Oberer Rand
preview-margin-right = Rechter Rand
preview-margin-bottom = Unterer Rand
preview-margin-left = Linker Rand
preview-units = Maße in Dokumenteinheiten; PDF-Punkte pro Einheit bleiben beim Anwenden erhalten. Abschnittsüberschreibungen bleiben Teil des Dokuments.
preview-print-unsupported = Drucken ist auf dieser Plattform nicht verfügbar.
preview-print-invalid-pdf = Der Drucker konnte das vorbereitete PDF nicht öffnen.
preview-thumbnail = Seite { NUMBER($page) }
preview-current-thumbnail = • Seite { NUMBER($page) }
preview-page-hint = Seite
preview-document-text = Dokumenttext

# Buildout widget messages: filter labels, validation and edit errors shown in
# each widget's error summary, and construction errors. filter-error-depth and
# filter-error-size spell filter_builder's MAX_DEPTH (8) and MAX_NODES (200).
filter-op-equals = gleich
filter-op-not-equals = ungleich
filter-op-less = kleiner als
filter-op-less-equal = höchstens
filter-op-greater = größer als
filter-op-greater-equal = mindestens
filter-op-between = zwischen
filter-op-in = in
filter-op-contains = enthält
filter-op-starts-with = beginnt mit
filter-op-ends-with = endet mit
filter-op-is-null = ist null
filter-op-is-not-null = ist nicht null
filter-logic-and = UND
filter-logic-or = ODER
filter-group-name = Gruppe { NUMBER($id) }
filter-value-numbered = Wert { NUMBER($index) }
filter-rule-removed = Regel entfernt
filter-error-duplicate-field = Doppelte Schemafeld-ID
filter-error-choice-type = Auswahltyp weicht vom Feld ab
filter-error-depth = Die maximale Verschachtelungstiefe beträgt 8
filter-error-duplicate-node = Doppelte Knoten-ID
filter-error-empty-group = Diese Gruppe benötigt eine Regel
filter-error-unknown-field = Unbekanntes Feld
filter-error-operator-incompatible = Operator ist mit dem Feld nicht kompatibel
filter-error-operands-required = Erforderliche Operanden vervollständigen
filter-error-operand-invalid = Ungültiger Operandentyp oder ungültige Auswahl
filter-error-bounds-order = Untergrenze überschreitet Obergrenze
filter-error-size = Die maximale Filtergröße beträgt 200 Knoten
filter-error-applied-changed = Der angewendete Filter wurde geändert; abbrechen, um neu zu laden
filter-error-ids-exhausted = Die Filterknoten-IDs sind erschöpft
filter-error-no-fields = Keine Felder verfügbar
filter-error-unknown-group = Unbekannte Gruppe
filter-error-unknown-node = Unbekannter Knoten oder unbekannte Wurzel
filter-error-move-into-self = Ein Knoten kann nicht in sich selbst verschoben werden
filter-error-move-into-descendant = Eine Gruppe kann nicht in eine ihrer Untergruppen verschoben werden
filter-error-invalid-destination = Ungültige Zielposition
filter-error-earlier-operand = Zuerst den vorherigen Operanden vervollständigen
property-error-source-changed = Die Quelle wurde geändert; abbrechen, um neu zu laden.
property-error-read-only = Diese Eigenschaft ist schreibgeschützt.
property-error-revision-changed = Die Revision des Ziels oder der Quelle wurde geändert; abbrechen, um neu zu laden.
property-error-unavailable = Diese Eigenschaft ist nicht verfügbar.
property-error-no-default = Kein Standardwert verfügbar.
property-error-duplicate-id = Doppelte Eigenschafts-ID im Inspektor: { $id }
editor-preparation-invalid = Ungültigen Wert vor dem Anwenden korrigieren.
editor-preparation-composing = Texteingabe vor dem Anwenden abschließen.
editor-preparation-disabled = Dieses Feld ist deaktiviert.
number-field-mixed-values = Mehrere Werte
number-field-no-selection = Keine Auswahl
number-field-edit-not-applied = Die Änderung konnte nicht angewendet werden
number-field-value-required = Eine Zahl ist erforderlich
number-field-invalid-number = Ungültige Zahl
number-field-not-finite = Die Zahl muss endlich sein
editor-error-document-unavailable = Dokument ist nicht verfügbar
editor-error-finish-current-edit = Zuerst die aktuelle Bearbeitung abschließen oder abbrechen
editor-error-document-changed = Das Dokument wurde während dieser Bearbeitung geändert
editor-error-revision-exhausted = Dokumentrevisionen erschöpft
editor-error-gesture-rejected = Die Geste wurde abgelehnt
editor-error-select-object = Ein Objekt auswählen
editor-error-object-removed = Objekt wurde entfernt
graph-node-locked-label = { $label } (gesperrt)
graph-error-finish-node-edit-first = Zuerst die Knotenbearbeitung abschließen oder abbrechen
graph-error-node-edit-active = Eine Knotenbearbeitung ist bereits aktiv
graph-error-finish-connection-first = Zuerst die Verbindung abschließen oder abbrechen
graph-error-node-removed = Knoten wurde entfernt
graph-error-node-locked = Knoten ist gesperrt
graph-error-finish-node-edit = Zuerst die Knotenbearbeitung abschließen
graph-error-output-port-removed = Ausgangsanschluss wurde entfernt
graph-error-input-port-removed = Eingangsanschluss wurde entfernt
graph-error-start-from-output = Bei einem Ausgangsanschluss beginnen
graph-error-connection-changed = Der Graph wurde während dieser Verbindung geändert
graph-error-graph-changed = Der Graph wurde während dieser Bearbeitung geändert
graph-error-port-removed = Anschluss wurde entfernt
graph-error-edge-removed = Verbindung wurde entfernt
graph-error-choose-output-port = Zuerst einen Ausgangsanschluss wählen
graph-error-choose-output = Zuerst einen Ausgang wählen
graph-error-select-node = Einen Knoten auswählen
graph-error-clipboard-empty = Die Zwischenablage enthält keinen Graphtext
graph-error-no-active-move = Keine aktive Knotenverschiebung
graph-error-size-limit = Größenbegrenzung des Graphen überschritten
graph-error-ids-unique = Graph-IDs müssen ungleich null und eindeutig sein
graph-error-invalid-node = Ungültige Knotenposition oder -beschriftung
graph-error-invalid-port = Ein Anschluss benötigt einen vorhandenen Knoten und einen begrenzten Typschlüssel
graph-error-type-mismatch = Einen Ausgang mit einem Eingang desselben Typs verbinden
graph-error-duplicate-connection = Diese Verbindung besteht bereits
graph-error-port-capacity = Anschlusskapazität überschritten
graph-error-cycle = Dieser Graph erlaubt keine gerichteten Zyklen
graph-error-paste-offset = Der Einfügeversatz muss endlich sein
graph-error-ids-exhausted = Graph-IDs erschöpft
graph-error-clipboard-version = Nicht unterstützte Version der Graph-Zwischenablage
graph-error-copy-selection = Vorhandene Knoten zum Kopieren auswählen
graph-error-clipboard-size = Größenbegrenzung der Graph-Zwischenablage überschritten
timeline-error-timebase = Ungültige Zeitbasis oder Bildrate
timeline-error-timebase-inexact = Die Zeitbasis kann dieses Bild nicht exakt darstellen
timeline-error-time-overflow = Überlauf der Zeitleistenzeit
timeline-error-ticks-positive = Ticks pro Sekunde müssen positiv sein
timeline-error-size-limit = Größenbegrenzung der Zeitleiste überschritten
timeline-error-ids-unique = Zeitleisten-IDs müssen ungleich null und eindeutig sein
timeline-error-invalid-clip = Ein Clip benötigt eine vorhandene Spur und ein positives halboffenes Intervall
timeline-error-clip-duration-overflow = Überlauf der Clipdauer
timeline-error-duration-overflow = Überlauf der Dauer
timeline-error-clip-removed = Clip wurde entfernt
timeline-error-clip-locked = Clip oder Spur ist gesperrt
timeline-error-track-removed = Spur wurde entfernt
timeline-error-track-not-empty = Nur leere, nicht gesperrte Spuren können entfernt werden
timeline-error-target-track-locked = Zielspur ist gesperrt
timeline-error-track-locked = Spur ist gesperrt
timeline-error-marker-removed = Marker wurde entfernt
timeline-error-coordinate-not-finite = Zeitleistenkoordinate ist nicht endlich
timeline-error-coordinate-overflow = Überlauf der Zeitleistenkoordinate
timeline-error-finish-pointer-edit = Zuerst die Zeigerbearbeitung abschließen oder abbrechen
timeline-error-clip-edit-active = Eine Clipbearbeitung ist bereits aktiv
timeline-error-edit-active = Eine Bearbeitung ist bereits aktiv
timeline-error-no-target-track = Keine Zielspur
timeline-error-select-clip = Einen Clip auswählen
timeline-error-select-clip-or-marker = Einen Clip oder Marker auswählen
timeline-error-no-active-clip-edit = Keine aktive Clipbearbeitung
timeline-error-preview-active-clip = Die Vorschau muss den aktiven Clip verschieben oder trimmen
timeline-error-snap-positive = Die Rasterschrittweite muss positiv sein
preview-error-unavailable = Keine vorbereiteten Druckseiten verfügbar
preview-error-busy = Ein Druckauftrag ist noch ausstehend
preview-error-retired = Die Druckvorschau wurde entfernt
preview-error-invalid-setup = Die Seiteneinrichtung erfordert ein Dokument und gültiges Papier sowie gültige Ränder
tree-grid-error-tree-column = Die Baumspalte muss eine der deklarierten Spalten sein
tree-grid-error-duplicate-column = Spalten-IDs müssen eindeutig sein

menu-shortcut-shadowed = Tastenkürzel überlagert
menu-shortcut-focused-editor = Fokussierter Editor
menu-shortcut-unavailable = Tastenkürzel nicht verfügbar

# Typed token selection
token-retired = Dieses Auswahlfeld wurde entfernt.
token-read-only = Dieses Feld ist schreibgeschützt.
token-invalid-source = Auswahl- und Optionsschlüssel müssen eindeutig sein.
token-duplicate = Dieser Eintrag ist bereits ausgewählt.
token-unavailable = Dieser Eintrag ist für diesen Vorgang nicht verfügbar.
token-limit = Die maximale Anzahl wurde erreicht.
token-added = { $item } hinzugefügt.
token-removed = { $item } entfernt.
token-cleared = Alle entfernbaren Einträge entfernt.
token-title = Ausgewählte Einträge
token-missing-label = Nicht verfügbare Auswahl
token-clear = Entfernbare Einträge löschen
token-query = Eintrag hinzufügen

# Native Kanban board
kanban-invalid-source = Board-IDs müssen eindeutig sein und auf vorhandene Spalten verweisen.
kanban-card-missing = Diese Karte wurde entfernt.
kanban-column-missing = Diese Spalte wurde entfernt.
kanban-locked = Diese Karte oder Spalte ist gesperrt.
kanban-target-missing = Die Zielkarte wurde entfernt oder verschoben.
kanban-retired = Dieses Board wurde entfernt.
kanban-read-only = Dieses Board ist schreibgeschützt.
kanban-conflict = Das Board wurde während des Verschiebens geändert.
kanban-moved = { $item } nach { $column } verschoben.
kanban-title = Board
kanban-empty = Keine Karten
kanban-to-column = In Spalte verschieben
kanban-up = Nach oben
kanban-down = Nach unten
kanban-top = An den Anfang
kanban-bottom = Ans Ende
kanban-move = Verschieben…
kanban-card-name = { $item }, { $column }
kanban-selected = Ausgewählte Karte
kanban-card = Karte
kanban-before = Vor Karte verschieben

# Pivot aggregation and civil schedule controls.
pivot-title = Pivot-Tabelle
pivot-total = Gesamtsumme
pivot-missing = Fehlend
pivot-error = Aggregationsfehler
pivot-config = Pivot konfigurieren
pivot-conflict = Die bestätigte Konfiguration wurde geändert. Zum Neuladen abbrechen.
pivot-rows = Zeilendimensionen
pivot-columns = Spaltendimensionen
pivot-measures = Kennzahlen
pivot-group = Gruppe
pivot-drill = Quelldatensätze anzeigen
pivot-retired = Die Pivot-Ansicht wurde entfernt.
schedule-title = Terminplan
schedule-limit = Das Aufnahmelimit des Terminplans wurde überschritten.
schedule-invalid = Ungültiger Termin oder Datumsbereich.
schedule-fold = Diese Uhrzeit tritt zweimal auf. Zeitversatz wählen.
schedule-gap = Diese Uhrzeit existiert in der gewählten Zone nicht.
schedule-loading = Termine werden geladen oder dieser Zeitraum ist unvollständig.
schedule-missing = Dieser Termin ist nicht mehr vorhanden.
schedule-locked = Gesperrter Termin
schedule-zone-error = Zeitzonenfehler
schedule-retired = Der Terminplan wurde entfernt.
schedule-read-only = Dieser Terminplan ist schreibgeschützt.
schedule-conflict = Der Terminplan wurde geändert. Zum Neuladen abbrechen.
schedule-incomplete = Diesen Zeitraum vor dem Bearbeiten laden.
schedule-finish-edit = Den aktuellen Terminentwurf zuerst übernehmen oder verwerfen.
schedule-applied = Terminplan aktualisiert.
schedule-new = Neuer Termin
schedule-select = Termin auswählen oder erstellen.
schedule-empty = Keine Termine in diesem Zeitraum.
schedule-skipped = Dieses Kalenderdatum wurde in dieser Zone übersprungen.
schedule-day-ended = Dieser lokale Tag ist zu Ende.
schedule-edit-event = Termin bearbeiten
schedule-all-day = Ganztägig (Enddatum ausgeschlossen)
schedule-event-title = Termintitel
schedule-start-date = Startdatum
schedule-start-time = Startzeit
schedule-end-date = Enddatum (ausgeschlossen)
schedule-end-time = Endzeit
schedule-start = Beginn
schedule-end = Ende
schedule-start-fold = Vorkommen der Startzeit
schedule-end-fold = Vorkommen der Endzeit
schedule-require-choice = Bei wiederholter Uhrzeit wählen
schedule-earlier = Früherer Zeitpunkt
schedule-later = Späterer Zeitpunkt
schedule-delete = Termin löschen
schedule-previous = Vorheriger Zeitraum
schedule-next = Nächster Zeitraum
schedule-date = Angezeigtes Datum
schedule-agenda = Terminliste
schedule-day = Tag
schedule-week = Woche
schedule-mode = Terminansicht
schedule-zone = Anzeigezeitzone
schedule-create = Termin erstellen
schedule-move-previous = Zum vorherigen Datum verschieben
schedule-move-next = Zum nächsten Datum verschieben
schedule-extend = Um 15 Minuten / einen Tag verlängern
schedule-shorten = Um 15 Minuten / einen Tag verkürzen
schedule-selected = Ausgewählter Termin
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
pivot-invalid-spec = Ungültige Pivot-Konfiguration.
pivot-unavailable = Quelldaten sind nicht verfügbar.
pivot-limit = Aggregationslimit überschritten.
pivot-duplicate = Quelldatenschlüssel müssen eindeutig sein.
pivot-type = Ein Quellwert hat den falschen Feldtyp.
pivot-nonfinite = Ein Zahlenwert ist nicht endlich.
pivot-overflow = Der aggregierte Wert überschreitet seinen Zahlenbereich.
pivot-source-changed = Die Quelle wurde während der Aggregation geändert.
schedule-unknown-zone = Unbekannte Zeitzone.
schedule-invalid-clock = Ungültiges Kalenderdatum oder ungültige Uhrzeit.
schedule-out-of-range = Die Zeit liegt außerhalb des unterstützten Bereichs.

# Paged collection status and native actions.
paging-loaded = { NUMBER($loaded) } geladen
paging-loaded-total = { NUMBER($loaded) } von { NUMBER($total) } geladen
paging-loading = Wird geladen
paging-failed = Laden fehlgeschlagen
paging-retired = Laden beendet
paging-cancelled = Laden abgebrochen
paging-end = Alle Einträge geladen
paging-limit = Speichergrenze erreicht
paging-more = Weitere verfügbar
paging-load-more = Mehr laden
paging-retry = Erneut versuchen
paging-pause = Automatisches Laden pausieren
paging-resume = Automatisches Laden fortsetzen
paging-paused = Automatisches Laden pausiert

paging-retained = { NUMBER($retained) } in diesem Fenster gespeichert
paging-retention-blocked = Aufbewahrte Einträge werden noch verwendet. Bearbeitung abschließen oder weiterscrollen, dann erneut versuchen

paging-load-before = Frühere laden
paging-retry-before = Frühere Einträge erneut laden
paging-loading-before = Frühere Einträge werden geladen

content-status-loading = Wird geladen…
content-status-refreshing = Wird aktualisiert…
content-status-empty = Noch keine Einträge
content-status-filtered-empty = Keine Einträge entsprechen dem aktuellen Filter
content-status-failed = Laden fehlgeschlagen
content-status-interrupted = Laden wurde unterbrochen
content-status-retired = Nicht mehr verfügbar

# The component preview runner's own toolbar.
preview-controls = Vorschau-Steuerelemente
preview-reset-fixture = Fixture zurücksetzen
preview-appearance-light = Hell
preview-appearance-dark = Dunkel
preview-appearance-system = System
document-action-save = Sichern
document-action-save-as = Sichern unter …
document-close-title = Änderungen vor dem Schließen sichern?
document-close-save = Änderungen sichern
document-close-discard = Änderungen verwerfen
document-close-cancel = Weiter bearbeiten
document-untitled = Ohne Titel
document-error-busy = Ein anderer Dokumentvorgang läuft noch
document-error-unsettled = Schließe die Texteingabe oder die Bearbeitungsvorschau ab, bevor du sicherst oder schließt
document-error-retired = Dieses Dokument wurde geschlossen
document-error-stale = Das Dokument wurde geändert; bestätige den Vorgang erneut
document-error-no-location = Wähle mit „Sichern unter“ einen Speicherort
document-error-external-change = Die Datei wurde auf dem Datenträger geändert; wähle „Sichern unter“ oder überschreibe sie ausdrücklich
