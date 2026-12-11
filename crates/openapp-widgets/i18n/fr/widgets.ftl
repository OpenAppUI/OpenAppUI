# openapp-widgets crate-bundle catalog — fr (French).
#
# Locale-distinct translations of the en-US source bundle. The dual-locale
# acceptance gate cross-checks these against en-US: the placeholder and at least
# one button label MUST paint different glyphs under fr vs en, so hardcoding
# either locale's strings fails the other.

# DefaultTextContextMenu
context-menu-cut          = Couper
context-menu-copy         = Copier
context-menu-paste        = Coller
context-menu-select-all   = Tout sélectionner

# Correction menu — Add to Dictionary / Ignore (machine-translated)
context-menu-add-to-dictionary = Ajouter au dictionnaire
context-menu-ignore-spelling   = Ignorer

# FormDialog action-row labels
form-dialog-apply         = Appliquer
form-dialog-cancel        = Annuler

# FindBar placeholder + button labels. The button labels are distinct
# single/short glyphs per action so the per-label distinguishability leg holds.
find-bar-placeholder      = Rechercher
find-bar-replace          = Remplacer
find-bar-replace-all      = Tout remplacer
find-bar-replace-with     = Remplacer par

# FindBar match counter — `$current` / `$total` plural-bearing args.
find-bar-no-matches       = Aucun résultat
find-bar-match-counter    = { NUMBER($current) } sur { NUMBER($total) }

# Virtualized-collection selection readout (collection_a11y.rs) — the audible
# `value` the ListView / TableView / VirtualList / Tree / open-list container
# node speaks. See the en-US bundle for the per-key semantics; `-size` is the
# singular-aware size floor, `-row-of` locates a single selection (1-based),
# `-cardinality` counts a multi-selection.
# CLDR `many` (1 000 000, …) takes « de » (machine-translated).
collection-readout-size   = { $count ->
        [one] 1 élément
        [many] { $count } d’éléments
       *[other] { $count } éléments
    }
collection-readout-row-of = Ligne { NUMBER($position) } sur { NUMBER($total) }
collection-readout-cardinality = { NUMBER($count) } sur { NUMBER($total) } sélectionnés

# En-tête de colonne triable (table_view.rs) — voir le catalogue en-US.
table-header-sorted-ascending = Tri croissant
table-header-sorted-descending = Tri décroissant

# Named overlay container (toast.rs) — voir le catalogue en-US.
toast-overlay-container-label = Notifications

# Operable split divider (splitter.rs / split_view.rs) — the default accessible
# NAME of the divider a user moves (AxRole::Splitter), so VoiceOver
# announces "Divider, splitter" instead of an unnamed control.
split-divider-label = Séparateur

# DateTimePicker halves (date_time_picker.rs): each half names itself; the
# composite's own label names the group around them.
date-time-picker-date-label = Date
date-time-picker-time-label = Heure

# TimePicker : champ actif — nom du champ, puis l’heure.
time-picker-field-hour = Heure
time-picker-field-minute = Minute
time-picker-field-second = Seconde
time-picker-field-day-period = Cadran
time-picker-value = { $field }, { $time }

# Percent readout: CLDR's percent pattern for the language.
percent-readout = { NUMBER($value) } %

ranged-readout = { $value } (minimum { $min }, maximum { $max })
ranged-span-readout = { $low } – { $high }
progress-busy-readout = En cours
progress-spinner-name = Chargement
toolbar-overflow-label = Plus

# Chrome words: the Wizard's footer, the About dialog, an empty
# dynamic submenu, the colour picker's cleared colour, the split button's
# caret, the command palettes.
wizard-back                  = Précédent
wizard-next                  = Suivant
wizard-finish                = Terminer
wizard-cancel                = Annuler
wizard-step-of               = Étape { NUMBER($step) } sur { NUMBER($count) }
wizard-step-titled           = Étape { NUMBER($step) } sur { NUMBER($count) } : { $title }
about-dialog-ok              = OK
about-dialog-name            = À propos
menu-empty-submenu           = Aucun élément
color-picker-no-color        = Aucune couleur
split-button-show-options    = Afficher les options
command-palette-placeholder  = Saisissez une commande…
command-palette-toggle-title = Afficher ou masquer la palette de commandes
command-palette-search-label = Rechercher des commandes

# Platform menus
menu-undo            = Annuler
menu-redo            = Rétablir
menu-cut             = Couper
menu-copy            = Copier
menu-paste           = Coller
menu-select-all      = Tout sélectionner
menu-close-window    = Fermer la fenêtre
menu-minimize        = Placer dans le Dock
menu-zoom            = Réduire/agrandir
menu-quit            = Quitter
menu-file            = Fichier
menu-edit            = Édition
menu-window          = Fenêtre
menu-help            = Aide
menu-app-about       = À propos de { $app }
menu-app-hide        = Masquer { $app }
menu-app-hide-others = Masquer les autres
menu-app-show-all    = Tout afficher
menu-app-quit        = Quitter { $app }

# SheetView
sheet-true  = VRAI
sheet-false = FAUX

# Off-macOS standard application actions (lsvc-06).
menu-about = À propos
menu-preferences = Préférences…
# Required field marker, a separate label part at the label face.
form-field-required-marker = requis

# Native relative page references, frozen into prepared field glyphs.
doc-field-above = ci-dessus
doc-field-below = ci-dessous
doc-field-on-page = à la page { "{page}" }

# Native spreadsheet cell editor
sheet-cell-editor = Éditeur de cellule
## Graphiques — voir le catalogue en-US.
chart-kind-line = Graphique en courbes
chart-kind-area = Graphique en aires
chart-kind-bar = Graphique à barres
chart-kind-scatter = Nuage de points
chart-kind-bubble = Graphique à bulles
chart-kind-pie = Graphique en secteurs
chart-kind-donut = Graphique en anneau
chart-kind-sparkline = Sparkline
chart-summary = { $kind }, { $series ->
        [one] 1 série
        [many] { NUMBER($series) } de séries
       *[other] { NUMBER($series) } séries
    }
chart-summary-range = { $kind }, { $series ->
        [one] 1 série
        [many] { NUMBER($series) } de séries
       *[other] { NUMBER($series) } séries
    }, { $from }–{ $to }
chart-summary-slices = { $kind }, { $count ->
        [one] 1 secteur
        [many] { NUMBER($count) } de secteurs
       *[other] { NUMBER($count) } secteurs
    }
chart-point = { $x }: { $value }
chart-percent = { $value } %
chart-accounting-negative = ({ $amount })
chart-accounting-zero = -
chart-point-series = { $x }, { $series }: { $value }
chart-point-size = { $point }, taille { $size }
chart-slice = { $label }: { $share } ({ $value })
chart-slice-series = { $label }, { $series }: { $share } ({ $value })
chart-trend-linear = Linéaire
chart-trend-exponential = Exponentielle
chart-trend-logarithmic = Logarithmique
chart-trend-power = Puissance
chart-trend-polynomial = Polynomiale
chart-trend-moving-average = Moyenne mobile
chart-trendline = Courbe de tendance ({ $kind })
chart-trendline-series = Courbe de tendance ({ $kind }), { $series }
chart-trendline-equation = { $trend }: { $equation }
chart-trendline-fit = { $trend }: { $equation }, { $r_squared }
chart-other = Autres
chart-state-empty = Aucune donnée
chart-state-loading = Chargement des données…
chart-state-error = Impossible de charger les données
chart-table = Tableau de données
chart-column-series = Série
chart-column-category = Catégorie
chart-column-x = X
chart-column-value = Valeur
chart-column-share = Part
chart-column-size = Taille
chart-legend = Légende
chart-legend-secondary = { $series } (axe secondaire)
chart-list-separator = { ", " }

## Search field.
# The search field's hint while empty.
search-field-placeholder = Rechercher
# The search field's clear button (its accessible name).
search-field-clear = Effacer la recherche

## Alert / confirm.
alert-ok = OK
alert-cancel = Annuler

## Links.

## Popover.

# Accessible dismiss action for the notification banner.
notification-banner-dismiss = Fermer

# Native pattern validation, distinct from a valid query with no matches.
find-bar-invalid-pattern = Motif invalide
find-bar-incomplete-pattern = Motif incomplet
find-bar-pattern-limit = Motif trop grand

property-apply = Appliquer

property-cancel = Annuler

property-reset = Réinitialiser

property-mixed = Plusieurs valeurs

filter-add-rule = Ajouter une règle

filter-add-group = Ajouter un groupe

filter-remove = Supprimer

filter-move-up = Monter

filter-move-down = Descendre

filter-match = Correspondance

filter-field = Champ

filter-operator = Opérateur

filter-value = Valeur

filter-add-value = Ajouter une valeur

property-search = Rechercher des propriétés

filter-move-to-group = Déplacer vers le groupe

# Read-only text comparison
diff-original = Original
diff-modified = Modifié
diff-unified = Diff unifié
diff-side-by-side = Côte à côte
diff-previous = Modification précédente
diff-next = Modification suivante
diff-cancel = Annuler la comparaison
diff-pending = Comparaison…
diff-executor-required = Les grandes comparaisons nécessitent un exécuteur asynchrone.
diff-cancelled = Comparaison annulée
diff-size-limit = Les entrées dépassent la taille limite.
diff-work-limit = La comparaison dépasse la limite de calcul.
diff-hunk-summary = Modification { NUMBER($current) } sur { NUMBER($total) } : − original { $original } ; + modifié { $modified }
diff-change-count = { $count ->
    [one] { NUMBER($count) } modification
    [many] { NUMBER($count) } de modifications
   *[other] { NUMBER($count) } modifications
}
diff-empty-range = après la ligne { NUMBER($line) }
diff-line-range = lignes { NUMBER($start) }–{ NUMBER($end) }

# Canvas editors
timeline-title = Chronologie
timeline-ruler = Règle temporelle ; faire glisser pour déplacer la tête de lecture
timeline-earlier = Déplacer plus tôt
timeline-later = Déplacer plus tard
timeline-playhead = Tête de lecture (ticks)
timeline-start = Début (ticks)
timeline-end = Fin (ticks)
timeline-track = Identifiant de piste
editor-zoom-in = Agrandir
editor-zoom-out = Réduire
editor-cancel = Annuler la modification
editor-no-selection = Sélectionner un objet modifiable
editor-name = Nom
timeline-marker-time = Position du marqueur
graph-title = Graphe de nœuds
graph-node = Nœud
graph-input = Entrée
graph-output = Sortie
graph-edge = Connexion
graph-port-help = Activer une sortie puis une entrée pour les relier ; Échap annule.
graph-connecting = Connexion depuis le port
graph-connect-help = Choisir une sortie et une entrée pour les relier sans glisser.
graph-connect = Connecter
graph-unlimited = Connexions illimitées
graph-position-x = X
graph-position-y = Y
editor-locked = Verrouillé
editor-delete = Supprimer la sélection
editor-copy = Copier le nœud
editor-paste = Coller les nœuds

image-source-failed = Impossible de lire ou de décoder l’image.

scene-fit = Ajuster (Début)
scene-logical-size = 100 % logique
scene-device-size = Pixels physiques 1:1
scene-rotate-left = Tourner à gauche
scene-rotate-right = Tourner à droite
scene-reset-rotation = Réinitialiser la rotation
scene-mode-fit = Ajusté
scene-mode-manual = Manuel
scene-set-zoom = Définir le zoom (%)
scene-zoom-status = { $mode }: { NUMBER($percent) }%

tree-grid-toggle = Développer ou réduire la ligne

# Physical print preview; page layout and output share the accepted document.
preview-title = Aperçu avant impression
preview-previous = Page précédente
preview-next = Page suivante
preview-page-status = Page { NUMBER($page) } sur { NUMBER($count) }
preview-selected-page = { $page } (actuelle)
preview-go-page = Aller à la page
preview-fit-page = Page entière
preview-fit-width = Pleine largeur
preview-actual-size = 100 %
preview-zoom-status = { NUMBER($percent) } %
preview-page-canvas = Page imprimée. Page précédente et Page suivante naviguent ; les flèches déplacent ; plus et moins zooment.
preview-thumbnails = Miniatures des pages
preview-export = Exporter en PDF
preview-print = Imprimer…
preview-print-pending = Impression…
preview-print-completed = Tâche d’impression terminée
preview-print-cancelled = Impression annulée
preview-print-failed = Échec de l’impression : { $reason }
preview-source-text = Texte source du document
preview-page-setup = Mise en page
preview-setup-unavailable = La mise en page nécessite un document possédé et aucune impression en cours.
preview-source-changed = Le document a changé ; annulez pour recharger la mise en page.
preview-paper = Papier
preview-letter = Lettre US
preview-a4 = A4
preview-custom = Personnalisé
preview-orientation = Orientation
preview-portrait = Portrait
preview-landscape = Paysage
preview-width = Largeur du papier
preview-height = Hauteur du papier
preview-margin-top = Marge supérieure
preview-margin-right = Marge droite
preview-margin-bottom = Marge inférieure
preview-margin-left = Marge gauche
preview-units = Les dimensions sont en unités du document ; les points PDF par unité sont conservés à l’application. Les remplacements de section restent dans le document.
preview-print-unsupported = L’impression n’est pas disponible sur cette plateforme.
preview-print-invalid-pdf = L’imprimante n’a pas pu ouvrir le PDF préparé.
preview-thumbnail = Page { NUMBER($page) }
preview-current-thumbnail = • Page { NUMBER($page) }
preview-page-hint = Page
preview-document-text = Texte du document

# Buildout widget messages: filter labels, validation and edit errors shown in
# each widget's error summary, and construction errors. filter-error-depth and
# filter-error-size spell filter_builder's MAX_DEPTH (8) and MAX_NODES (200).
filter-op-equals = égal à
filter-op-not-equals = différent de
filter-op-less = inférieur à
filter-op-less-equal = au plus
filter-op-greater = supérieur à
filter-op-greater-equal = au moins
filter-op-between = entre
filter-op-in = parmi
filter-op-contains = contient
filter-op-starts-with = commence par
filter-op-ends-with = se termine par
filter-op-is-null = est nul
filter-op-is-not-null = n’est pas nul
filter-logic-and = ET
filter-logic-or = OU
filter-group-name = Groupe { NUMBER($id) }
filter-value-numbered = Valeur { NUMBER($index) }
filter-rule-removed = Règle supprimée
filter-error-duplicate-field = Identifiant de champ de schéma en double
filter-error-choice-type = Le type de choix diffère de celui du champ
filter-error-depth = La profondeur d’imbrication maximale est de 8
filter-error-duplicate-node = Identifiant de nœud en double
filter-error-empty-group = Ce groupe nécessite une règle
filter-error-unknown-field = Champ inconnu
filter-error-operator-incompatible = L’opérateur est incompatible avec le champ
filter-error-operands-required = Compléter les opérandes requis
filter-error-operand-invalid = Type d’opérande ou choix non valide
filter-error-bounds-order = La borne inférieure dépasse la borne supérieure
filter-error-size = La taille maximale du filtre est de 200 nœuds
filter-error-applied-changed = Le filtre appliqué a changé ; annulez pour recharger
filter-error-ids-exhausted = Les identifiants de nœud du filtre sont épuisés
filter-error-no-fields = Aucun champ disponible
filter-error-unknown-group = Groupe inconnu
filter-error-unknown-node = Nœud ou racine inconnus
filter-error-move-into-self = Impossible de déplacer un nœud dans lui-même
filter-error-move-into-descendant = Impossible de déplacer un groupe dans l’un de ses descendants
filter-error-invalid-destination = Position de destination non valide
filter-error-earlier-operand = Compléter d’abord l’opérande précédent
property-error-source-changed = La source a changé ; annulez pour recharger.
property-error-read-only = Cette propriété est en lecture seule.
property-error-revision-changed = La révision de la cible ou de la source a changé ; annulez pour recharger.
property-error-unavailable = Cette propriété n’est pas disponible.
property-error-no-default = Aucune valeur par défaut n’est disponible.
property-error-duplicate-id = Identifiant de propriété d’inspecteur en double : { $id }
editor-preparation-invalid = Corriger la valeur non valide avant d’appliquer.
editor-preparation-composing = Terminer la composition du texte avant d’appliquer.
editor-preparation-disabled = Ce champ est désactivé.
number-field-mixed-values = Valeurs multiples
number-field-no-selection = Aucune sélection
number-field-edit-not-applied = La modification n’a pas pu être appliquée
number-field-value-required = Un nombre est requis
number-field-invalid-number = Nombre non valide
number-field-not-finite = Le nombre doit être fini
editor-error-document-unavailable = Le document n’est pas disponible
editor-error-finish-current-edit = Terminer ou annuler d’abord la modification en cours
editor-error-document-changed = Le document a changé pendant cette modification
editor-error-revision-exhausted = Révisions du document épuisées
editor-error-gesture-rejected = Le geste a été refusé
editor-error-select-object = Sélectionner un objet
editor-error-object-removed = L’objet a été supprimé
graph-node-locked-label = { $label } (verrouillé)
graph-error-finish-node-edit-first = Terminer ou annuler d’abord la modification du nœud
graph-error-node-edit-active = Une modification de nœud est déjà en cours
graph-error-finish-connection-first = Terminer ou annuler d’abord la connexion
graph-error-node-removed = Le nœud a été supprimé
graph-error-node-locked = Le nœud est verrouillé
graph-error-finish-node-edit = Terminer d’abord la modification du nœud
graph-error-output-port-removed = Le port de sortie a été supprimé
graph-error-input-port-removed = Le port d’entrée a été supprimé
graph-error-start-from-output = Commencer depuis un port de sortie
graph-error-connection-changed = Le graphe a changé pendant cette connexion
graph-error-graph-changed = Le graphe a changé pendant cette modification
graph-error-port-removed = Le port a été supprimé
graph-error-edge-removed = La connexion a été supprimée
graph-error-choose-output-port = Choisir d’abord un port de sortie
graph-error-choose-output = Choisir d’abord une sortie
graph-error-select-node = Sélectionner un nœud
graph-error-clipboard-empty = Le presse-papiers ne contient pas de texte de graphe
graph-error-no-active-move = Aucun déplacement de nœud en cours
graph-error-size-limit = Taille limite du graphe dépassée
graph-error-ids-unique = Les identifiants du graphe doivent être non nuls et uniques
graph-error-invalid-node = Position ou libellé de nœud non valide
graph-error-invalid-port = Un port nécessite un nœud existant et une clé de type bornée
graph-error-type-mismatch = Relier une sortie à une entrée du même type
graph-error-duplicate-connection = Cette connexion existe déjà
graph-error-port-capacity = Capacité du port dépassée
graph-error-cycle = Ce graphe n’autorise pas les cycles orientés
graph-error-paste-offset = Le décalage de collage doit être fini
graph-error-ids-exhausted = Identifiants du graphe épuisés
graph-error-clipboard-version = Version du presse-papiers de graphe non prise en charge
graph-error-copy-selection = Sélectionner des nœuds existants à copier
graph-error-clipboard-size = Taille limite du presse-papiers de graphe dépassée
timeline-error-timebase = Base de temps ou fréquence d’images non valide
timeline-error-timebase-inexact = La base de temps ne peut pas représenter exactement cette image
timeline-error-time-overflow = Dépassement de capacité du temps de la chronologie
timeline-error-ticks-positive = Le nombre de ticks par seconde doit être positif
timeline-error-size-limit = Taille limite de la chronologie dépassée
timeline-error-ids-unique = Les identifiants de la chronologie doivent être non nuls et uniques
timeline-error-invalid-clip = Un clip nécessite une piste existante et un intervalle semi-ouvert positif
timeline-error-clip-duration-overflow = Dépassement de capacité de la durée du clip
timeline-error-duration-overflow = Dépassement de capacité de la durée
timeline-error-clip-removed = Le clip a été supprimé
timeline-error-clip-locked = Le clip ou la piste est verrouillé
timeline-error-track-removed = La piste a été supprimée
timeline-error-track-not-empty = Seules les pistes vides et non verrouillées peuvent être supprimées
timeline-error-target-track-locked = La piste cible est verrouillée
timeline-error-track-locked = La piste est verrouillée
timeline-error-marker-removed = Le marqueur a été supprimé
timeline-error-coordinate-not-finite = La coordonnée de la chronologie n’est pas finie
timeline-error-coordinate-overflow = Dépassement de capacité de la coordonnée de la chronologie
timeline-error-finish-pointer-edit = Terminer ou annuler d’abord la modification au pointeur
timeline-error-clip-edit-active = Une modification de clip est déjà en cours
timeline-error-edit-active = Une modification est déjà en cours
timeline-error-no-target-track = Aucune piste cible
timeline-error-select-clip = Sélectionner un clip
timeline-error-select-clip-or-marker = Sélectionner un clip ou un marqueur
timeline-error-no-active-clip-edit = Aucune modification de clip en cours
timeline-error-preview-active-clip = L’aperçu doit déplacer ou rogner le clip actif
timeline-error-snap-positive = Le pas d’aimantation doit être positif
preview-error-unavailable = Aucune page d’impression préparée n’est disponible
preview-error-busy = Une tâche d’impression est toujours en attente
preview-error-retired = L’aperçu avant impression a été supprimé
preview-error-invalid-setup = La mise en page nécessite un document ainsi qu’un papier et des marges valides
tree-grid-error-tree-column = La colonne d’arborescence doit être l’une des colonnes déclarées
tree-grid-error-duplicate-column = Les identifiants de colonne doivent être uniques

menu-shortcut-shadowed = Raccourci masqué
menu-shortcut-focused-editor = Éditeur actif
menu-shortcut-unavailable = Raccourci indisponible

# Typed token selection
token-retired = Ce champ de sélection a été supprimé.
token-read-only = Ce champ est en lecture seule.
token-invalid-source = Les identifiants de sélection et des options doivent être uniques.
token-duplicate = Cet élément est déjà sélectionné.
token-unavailable = Cet élément est indisponible pour cette opération.
token-limit = La limite de sélection est atteinte.
token-added = { $item } ajouté.
token-removed = { $item } supprimé.
token-cleared = Tous les éléments supprimables ont été retirés.
token-title = Éléments sélectionnés
token-missing-label = Sélection indisponible
token-clear = Effacer les éléments supprimables
token-query = Ajouter un élément

# Native Kanban board
kanban-invalid-source = Les identifiants doivent être uniques et référencer des colonnes existantes.
kanban-card-missing = Cette carte a été supprimée.
kanban-column-missing = Cette colonne a été supprimée.
kanban-locked = Cette carte ou colonne est verrouillée.
kanban-target-missing = La carte cible a été supprimée ou déplacée.
kanban-retired = Ce tableau a été supprimé.
kanban-read-only = Ce tableau est en lecture seule.
kanban-conflict = Le tableau a changé pendant le déplacement.
kanban-moved = { $item } déplacé vers { $column }.
kanban-title = Tableau
kanban-empty = Aucune carte
kanban-to-column = Déplacer vers une colonne
kanban-up = Monter
kanban-down = Descendre
kanban-top = Déplacer au début
kanban-bottom = Déplacer à la fin
kanban-move = Déplacer…
kanban-card-name = { $item }, { $column }
kanban-selected = Carte sélectionnée
kanban-card = Carte
kanban-before = Déplacer avant une carte

# Pivot aggregation and civil schedule controls.
pivot-title = Tableau croisé
pivot-total = Total général
pivot-missing = Manquant
pivot-error = Erreur d’agrégation
pivot-config = Configurer le tableau croisé
pivot-conflict = La configuration acceptée a changé ; annulez pour recharger.
pivot-rows = Dimensions des lignes
pivot-columns = Dimensions des colonnes
pivot-measures = Mesures
pivot-group = Groupe
pivot-drill = Afficher les enregistrements source
pivot-retired = Le tableau croisé a été retiré.
schedule-title = Planning
schedule-limit = La limite du planning est dépassée.
schedule-invalid = Rendez-vous ou plage de dates non valide.
schedule-fold = Cette heure existe deux fois. Choisissez un décalage.
schedule-gap = Cette heure n’existe pas dans le fuseau choisi.
schedule-loading = Les rendez-vous chargent ou cette période est incomplète.
schedule-missing = Ce rendez-vous n’existe plus.
schedule-locked = Rendez-vous verrouillé
schedule-zone-error = Erreur de fuseau horaire
schedule-retired = Le planning a été retiré.
schedule-read-only = Ce planning est en lecture seule.
schedule-conflict = Le planning a changé ; annulez pour recharger.
schedule-incomplete = Chargez cette période avant de modifier les rendez-vous.
schedule-finish-edit = Appliquez ou annulez d’abord le brouillon actuel.
schedule-applied = Planning mis à jour.
schedule-new = Nouveau rendez-vous
schedule-select = Sélectionnez ou créez un rendez-vous.
schedule-empty = Aucun rendez-vous dans cette période.
schedule-skipped = Cette date civile a été sautée dans ce fuseau.
schedule-day-ended = Cette journée locale est terminée.
schedule-edit-event = Modifier le rendez-vous
schedule-all-day = Toute la journée (date de fin exclue)
schedule-event-title = Titre du rendez-vous
schedule-start-date = Date de début
schedule-start-time = Heure de début
schedule-end-date = Date de fin (exclue)
schedule-end-time = Heure de fin
schedule-start = Début
schedule-end = Fin
schedule-start-fold = Occurrence de l’heure de début
schedule-end-fold = Occurrence de l’heure de fin
schedule-require-choice = Choisissez si l’heure se répète
schedule-earlier = Instant antérieur
schedule-later = Instant ultérieur
schedule-delete = Supprimer le rendez-vous
schedule-previous = Période précédente
schedule-next = Période suivante
schedule-date = Date affichée
schedule-agenda = Agenda
schedule-day = Jour
schedule-week = Semaine
schedule-mode = Présentation du planning
schedule-zone = Fuseau horaire d’affichage
schedule-create = Créer un rendez-vous
schedule-move-previous = Déplacer à la date précédente
schedule-move-next = Déplacer à la date suivante
schedule-extend = Prolonger de 15 minutes / un jour
schedule-shorten = Réduire de 15 minutes / un jour
schedule-selected = Rendez-vous sélectionné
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
pivot-invalid-spec = Configuration du tableau croisé non valide.
pivot-unavailable = Les données source sont indisponibles.
pivot-limit = Limite d’agrégation dépassée.
pivot-duplicate = Les clés source doivent être uniques.
pivot-type = Une valeur source a un type incorrect.
pivot-nonfinite = Une valeur numérique n’est pas finie.
pivot-overflow = La valeur agrégée dépasse sa plage numérique.
pivot-source-changed = La source a changé pendant l’agrégation.
schedule-unknown-zone = Fuseau horaire inconnu.
schedule-invalid-clock = Date civile ou heure non valide.
schedule-out-of-range = L’heure est hors de la plage prise en charge.

# Paged collection status and native actions.
paging-loaded = { NUMBER($loaded) } éléments chargés
paging-loaded-total = { NUMBER($loaded) } sur { NUMBER($total) } chargés
paging-loading = Chargement
paging-failed = Échec du chargement
paging-retired = Chargement arrêté
paging-cancelled = Chargement annulé
paging-end = Tous les éléments sont chargés
paging-limit = Limite de conservation atteinte
paging-more = Autres éléments disponibles
paging-load-more = Charger plus
paging-retry = Réessayer
paging-pause = Suspendre le chargement automatique
paging-resume = Reprendre le chargement automatique
paging-paused = Chargement automatique suspendu

paging-retained = { NUMBER($retained) } conservés dans cette fenêtre
paging-retention-blocked = Des éléments conservés sont encore utilisés. Terminez la modification ou faites défiler, puis réessayez

paging-load-before = Charger les précédents
paging-retry-before = Réessayer les éléments précédents
paging-loading-before = Chargement des éléments précédents

content-status-loading = Chargement…
content-status-refreshing = Actualisation…
content-status-empty = Rien pour l’instant
content-status-filtered-empty = Aucun élément ne correspond au filtre actuel
content-status-failed = Impossible de charger
content-status-interrupted = Le chargement a été interrompu
content-status-retired = N’est plus disponible

# The component preview runner's own toolbar.
preview-controls = Commandes de l’aperçu
preview-reset-fixture = Réinitialiser la fixture
preview-appearance-light = Clair
preview-appearance-dark = Sombre
preview-appearance-system = Système
document-action-save = Enregistrer
document-action-save-as = Enregistrer sous…
document-close-title = Enregistrer les modifications avant de fermer ?
document-close-save = Enregistrer les modifications
document-close-discard = Ignorer les modifications
document-close-cancel = Continuer la modification
document-untitled = Sans titre
document-error-busy = Une autre opération sur le document est en cours
document-error-unsettled = Terminez la composition ou l’aperçu de modification avant d’enregistrer ou de fermer
document-error-retired = Ce document a été fermé
document-error-stale = Le document a changé ; confirmez de nouveau l’opération
document-error-no-location = Choisissez un emplacement avec Enregistrer sous
document-error-external-change = Le fichier a changé sur le disque ; choisissez Enregistrer sous ou écrasez-le explicitement
