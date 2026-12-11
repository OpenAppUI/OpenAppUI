# openapp-widgets crate-bundle catalog — es (Spanish).
#
# Locale-distinct translations of the en-US source bundle.
# Machine-translated: no native Spanish speaker has reviewed these strings yet.

# DefaultTextContextMenu
context-menu-cut          = Cortar
context-menu-copy         = Copiar
context-menu-paste        = Pegar
context-menu-select-all   = Seleccionar todo

# Correction menu — Add to Dictionary / Ignore
context-menu-add-to-dictionary = Añadir al diccionario
context-menu-ignore-spelling   = Ignorar

# FormDialog action-row labels
form-dialog-apply         = Aplicar
form-dialog-cancel        = Cancelar

# FindBar placeholder + button labels
find-bar-placeholder      = Buscar
find-bar-replace          = Reemplazar
find-bar-replace-all      = Reemplazar todo
find-bar-replace-with     = Reemplazar por

# FindBar match counter — `$current` / `$total`.
find-bar-no-matches       = Sin coincidencias
find-bar-match-counter    = { NUMBER($current) } de { NUMBER($total) }

# Virtualized-collection selection readout (collection_a11y.rs). Spanish has
# the CLDR categories one, many (1 000 000, …: « de ») and other.
collection-readout-size   = { $count ->
        [one] 1 elemento
        [many] { $count } de elementos
       *[other] { $count } elementos
    }
collection-readout-row-of = Fila { NUMBER($position) } de { NUMBER($total) }
collection-readout-cardinality = { NUMBER($count) } de { NUMBER($total) } seleccionados

# Encabezado de columna ordenable (table_view.rs).
table-header-sorted-ascending = Orden ascendente
table-header-sorted-descending = Orden descendente

# Named overlay container (toast.rs).
toast-overlay-container-label = Notificaciones

# Operable split divider (splitter.rs / split_view.rs).
split-divider-label = Divisor

# DateTimePicker halves (date_time_picker.rs).
date-time-picker-date-label = Fecha
date-time-picker-time-label = Hora

# TimePicker: campo activo — nombre del campo y la hora.
time-picker-field-hour = Hora
time-picker-field-minute = Minuto
time-picker-field-second = Segundo
time-picker-field-day-period = a. m./p. m.
time-picker-value = { $field }, { $time }

# Percent readout: CLDR's percent pattern for the language.
percent-readout = { NUMBER($value) } %

ranged-readout = { $value } (mínimo { $min }, máximo { $max })
ranged-span-readout = { $low } – { $high }
progress-busy-readout = En curso
progress-spinner-name = Cargando
toolbar-overflow-label = Más

# Chrome words: the Wizard's footer, the About dialog, an empty
# dynamic submenu, the colour picker's cleared colour, the split button's
# caret, the command palettes.
wizard-back                  = Atrás
wizard-next                  = Siguiente
wizard-finish                = Finalizar
wizard-cancel                = Cancelar
wizard-step-of               = Paso { NUMBER($step) } de { NUMBER($count) }
wizard-step-titled           = Paso { NUMBER($step) } de { NUMBER($count) }: { $title }
about-dialog-ok              = Aceptar
about-dialog-name            = Acerca de
menu-empty-submenu           = Sin elementos
color-picker-no-color        = Sin color
split-button-show-options    = Mostrar opciones
command-palette-placeholder  = Escribe un comando…
command-palette-toggle-title = Mostrar u ocultar la paleta de comandos
command-palette-search-label = Buscar comandos

# Platform menus
menu-undo            = Deshacer
menu-redo            = Rehacer
menu-cut             = Cortar
menu-copy            = Copiar
menu-paste           = Pegar
menu-select-all      = Seleccionar todo
menu-close-window    = Cerrar ventana
menu-minimize        = Minimizar
menu-zoom            = Zoom
menu-quit            = Salir
menu-file            = Archivo
menu-edit            = Edición
menu-window          = Ventana
menu-help            = Ayuda
menu-app-about       = Acerca de { $app }
menu-app-hide        = Ocultar { $app }
menu-app-hide-others = Ocultar otros
menu-app-show-all    = Mostrar todo
menu-app-quit        = Salir de { $app }

# SheetView
sheet-true  = VERDADERO
sheet-false = FALSO

# Off-macOS standard application actions (lsvc-06).
menu-about = Acerca de
menu-preferences = Preferencias…
# Required field marker, a separate label part at the label face.
form-field-required-marker = obligatorio

# Native relative page references, frozen into prepared field glyphs.
doc-field-above = arriba
doc-field-below = abajo
doc-field-on-page = en la página { "{page}" }

# Native spreadsheet cell editor
sheet-cell-editor = Editor de celda
## Gráficos — texto escrito por máquina, ver en-US.
chart-kind-line = Gráfico de líneas
chart-kind-area = Gráfico de áreas
chart-kind-bar = Gráfico de barras
chart-kind-scatter = Gráfico de dispersión
chart-kind-bubble = Gráfico de burbujas
chart-kind-pie = Gráfico circular
chart-kind-donut = Gráfico de anillo
chart-kind-sparkline = Minigráfico
chart-summary = { $kind }, { $series ->
        [one] 1 serie
        [many] { NUMBER($series) } de series
       *[other] { NUMBER($series) } series
    }
chart-summary-range = { $kind }, { $series ->
        [one] 1 serie
        [many] { NUMBER($series) } de series
       *[other] { NUMBER($series) } series
    }, { $from }–{ $to }
chart-summary-slices = { $kind }, { $count ->
        [one] 1 sector
        [many] { NUMBER($count) } de sectores
       *[other] { NUMBER($count) } sectores
    }
chart-point = { $x }: { $value }
chart-percent = { $value } %
chart-accounting-negative = -{ $amount }
chart-accounting-zero = -
chart-point-series = { $x }, { $series }: { $value }
chart-point-size = { $point }, tamaño { $size }
chart-slice = { $label }: { $share } ({ $value })
chart-slice-series = { $label }, { $series }: { $share } ({ $value })
chart-trend-linear = Lineal
chart-trend-exponential = Exponencial
chart-trend-logarithmic = Logarítmica
chart-trend-power = Potencial
chart-trend-polynomial = Polinómica
chart-trend-moving-average = Media móvil
chart-trendline = Línea de tendencia ({ $kind })
chart-trendline-series = Línea de tendencia ({ $kind }), { $series }
chart-trendline-equation = { $trend }: { $equation }
chart-trendline-fit = { $trend }: { $equation }, { $r_squared }
chart-other = Otros
chart-state-empty = Sin datos
chart-state-loading = Cargando datos…
chart-state-error = No se pudieron cargar los datos
chart-table = Tabla de datos
chart-column-series = Serie
chart-column-category = Categoría
chart-column-x = X
chart-column-value = Valor
chart-column-share = Proporción
chart-column-size = Tamaño
chart-legend = Leyenda
chart-legend-secondary = { $series } (eje secundario)
chart-list-separator = { ", " }

## Search field.
# The search field's hint while empty.
search-field-placeholder = Buscar
# The search field's clear button (its accessible name).
search-field-clear = Borrar búsqueda

## Alert / confirm.
alert-ok = Aceptar
alert-cancel = Cancelar

## Links.

## Popover.

# Accessible dismiss action for the notification banner.
notification-banner-dismiss = Cerrar

# Native pattern validation, distinct from a valid query with no matches.
find-bar-invalid-pattern = Patrón no válido
find-bar-incomplete-pattern = Patrón incompleto
find-bar-pattern-limit = Patrón demasiado grande

property-apply = Aplicar

property-cancel = Cancelar

property-reset = Restablecer

property-mixed = Varios valores

filter-add-rule = Añadir regla

filter-add-group = Añadir grupo

filter-remove = Eliminar

filter-move-up = Subir

filter-move-down = Bajar

filter-match = Coincidencia

filter-field = Campo

filter-operator = Operador

filter-value = Valor

filter-add-value = Añadir valor

property-search = Buscar propiedades

filter-move-to-group = Mover al grupo

# Read-only text comparison
diff-original = Original
diff-modified = Modificado
diff-unified = Diferencias unificadas
diff-side-by-side = En paralelo
diff-previous = Cambio anterior
diff-next = Cambio siguiente
diff-cancel = Cancelar comparación
diff-pending = Comparando…
diff-executor-required = Las comparaciones grandes requieren un ejecutor asíncrono.
diff-cancelled = Comparación cancelada
diff-size-limit = Las entradas superan el límite de tamaño.
diff-work-limit = La comparación supera el límite de cálculo.
diff-hunk-summary = Cambio { NUMBER($current) } de { NUMBER($total) }: − original { $original }; + modificado { $modified }
diff-change-count = { $count ->
    [one] { NUMBER($count) } cambio
    [many] { NUMBER($count) } de cambios
   *[other] { NUMBER($count) } cambios
}
diff-empty-range = después de la línea { NUMBER($line) }
diff-line-range = líneas { NUMBER($start) }–{ NUMBER($end) }

# Canvas editors
timeline-title = Línea de tiempo
timeline-ruler = Regla temporal; arrastra para mover el cabezal
timeline-earlier = Mover antes
timeline-later = Mover después
timeline-playhead = Cabezal (ticks)
timeline-start = Inicio (ticks)
timeline-end = Fin (ticks)
timeline-track = ID de pista
editor-zoom-in = Acercar
editor-zoom-out = Alejar
editor-cancel = Cancelar edición
editor-no-selection = Selecciona un objeto editable
editor-name = Nombre
timeline-marker-time = Tiempo del marcador
graph-title = Grafo de nodos
graph-node = Nodo
graph-input = Entrada
graph-output = Salida
graph-edge = Conexión
graph-port-help = Activa una salida y después una entrada; Escape cancela.
graph-connecting = Conectando desde el puerto
graph-connect-help = Elige una salida y una entrada para conectarlas sin arrastrar.
graph-connect = Conectar
graph-unlimited = Conexiones ilimitadas
graph-position-x = X
graph-position-y = Y
editor-locked = Bloqueado
editor-delete = Eliminar selección
editor-copy = Copiar nodo
editor-paste = Pegar nodos

image-source-failed = No se pudo leer o decodificar la imagen.

scene-fit = Ajustar (Inicio)
scene-logical-size = 100 % lógico
scene-device-size = Píxeles físicos 1:1
scene-rotate-left = Girar a la izquierda
scene-rotate-right = Girar a la derecha
scene-reset-rotation = Restablecer giro
scene-mode-fit = Ajustado
scene-mode-manual = Manual
scene-set-zoom = Establecer zoom (%)
scene-zoom-status = { $mode }: { NUMBER($percent) }%

tree-grid-toggle = Expandir o contraer fila

# Physical print preview; page layout and output share the accepted document.
preview-title = Vista previa de impresión
preview-previous = Página anterior
preview-next = Página siguiente
preview-page-status = Página { NUMBER($page) } de { NUMBER($count) }
preview-selected-page = { $page } (actual)
preview-go-page = Ir a la página
preview-fit-page = Ajustar página
preview-fit-width = Ajustar ancho
preview-actual-size = 100 %
preview-zoom-status = { NUMBER($percent) } %
preview-page-canvas = Página de impresión. Re Pág y Av Pág navegan; las flechas desplazan; más y menos hacen zoom.
preview-thumbnails = Miniaturas de página
preview-export = Exportar PDF
preview-print = Imprimir…
preview-print-pending = Imprimiendo…
preview-print-completed = Trabajo de impresión completado
preview-print-cancelled = Impresión cancelada
preview-print-failed = Error de impresión: { $reason }
preview-source-text = Texto fuente del documento
preview-page-setup = Configurar página
preview-setup-unavailable = Configurar la página requiere un documento propio y ningún trabajo de impresión pendiente.
preview-source-changed = El documento cambió; cancele para recargar la configuración de página.
preview-paper = Papel
preview-letter = Carta EE. UU.
preview-a4 = A4
preview-custom = Personalizado
preview-orientation = Orientación
preview-portrait = Vertical
preview-landscape = Horizontal
preview-width = Ancho del papel
preview-height = Alto del papel
preview-margin-top = Margen superior
preview-margin-right = Margen derecho
preview-margin-bottom = Margen inferior
preview-margin-left = Margen izquierdo
preview-units = Las dimensiones usan unidades del documento; los puntos PDF por unidad se conservan al aplicar. Las anulaciones de sección siguen formando parte del documento.
preview-print-unsupported = La impresión no está disponible en esta plataforma.
preview-print-invalid-pdf = La impresora no pudo abrir el PDF preparado.
preview-thumbnail = Página { NUMBER($page) }
preview-current-thumbnail = • Página { NUMBER($page) }
preview-page-hint = Página
preview-document-text = Texto del documento

# Buildout widget messages: filter labels, validation and edit errors shown in
# each widget's error summary, and construction errors. filter-error-depth and
# filter-error-size spell filter_builder's MAX_DEPTH (8) and MAX_NODES (200).
filter-op-equals = igual a
filter-op-not-equals = distinto de
filter-op-less = menor que
filter-op-less-equal = como máximo
filter-op-greater = mayor que
filter-op-greater-equal = como mínimo
filter-op-between = entre
filter-op-in = en
filter-op-contains = contiene
filter-op-starts-with = empieza por
filter-op-ends-with = termina en
filter-op-is-null = es nulo
filter-op-is-not-null = no es nulo
filter-logic-and = Y
filter-logic-or = O
filter-group-name = Grupo { NUMBER($id) }
filter-value-numbered = Valor { NUMBER($index) }
filter-rule-removed = Regla eliminada
filter-error-duplicate-field = ID de campo de esquema duplicado
filter-error-choice-type = El tipo de opción difiere del campo
filter-error-depth = La profundidad máxima de anidamiento es 8
filter-error-duplicate-node = ID de nodo duplicado
filter-error-empty-group = Este grupo necesita una regla
filter-error-unknown-field = Campo desconocido
filter-error-operator-incompatible = El operador no es compatible con el campo
filter-error-operands-required = Completa los operandos obligatorios
filter-error-operand-invalid = Tipo de operando u opción no válidos
filter-error-bounds-order = El límite inferior supera el límite superior
filter-error-size = El tamaño máximo del filtro es de 200 nodos
filter-error-applied-changed = El filtro aplicado cambió; cancela para recargar
filter-error-ids-exhausted = Se agotaron los ID de nodo del filtro
filter-error-no-fields = No hay campos disponibles
filter-error-unknown-group = Grupo desconocido
filter-error-unknown-node = Nodo o raíz desconocidos
filter-error-move-into-self = No se puede mover un nodo dentro de sí mismo
filter-error-move-into-descendant = No se puede mover un grupo dentro de uno de sus descendientes
filter-error-invalid-destination = Posición de destino no válida
filter-error-earlier-operand = Completa primero el operando anterior
property-error-source-changed = El origen cambió; cancela para recargar.
property-error-read-only = Esta propiedad es de solo lectura.
property-error-revision-changed = La revisión del destino o del origen cambió; cancela para recargar.
property-error-unavailable = Esta propiedad no está disponible.
property-error-no-default = No hay ningún valor predeterminado disponible.
property-error-duplicate-id = ID de propiedad del inspector duplicado: { $id }
editor-preparation-invalid = Corrige el valor no válido antes de aplicar.
editor-preparation-composing = Termina la composición del texto antes de aplicar.
editor-preparation-disabled = Este campo está desactivado.
number-field-mixed-values = Varios valores
number-field-no-selection = Sin selección
number-field-edit-not-applied = No se pudo aplicar la edición
number-field-value-required = Se requiere un número
number-field-invalid-number = Número no válido
number-field-not-finite = El número debe ser finito
editor-error-document-unavailable = El documento no está disponible
editor-error-finish-current-edit = Termina o cancela primero la edición actual
editor-error-document-changed = El documento cambió durante esta edición
editor-error-revision-exhausted = Se agotaron las revisiones del documento
editor-error-gesture-rejected = Se rechazó el gesto
editor-error-select-object = Selecciona un objeto
editor-error-object-removed = Se eliminó el objeto
graph-node-locked-label = { $label } (bloqueado)
graph-error-finish-node-edit-first = Termina o cancela primero la edición del nodo
graph-error-node-edit-active = Ya hay una edición de nodo en curso
graph-error-finish-connection-first = Termina o cancela primero la conexión
graph-error-node-removed = Se eliminó el nodo
graph-error-node-locked = El nodo está bloqueado
graph-error-finish-node-edit = Termina primero la edición del nodo
graph-error-output-port-removed = Se eliminó el puerto de salida
graph-error-input-port-removed = Se eliminó el puerto de entrada
graph-error-start-from-output = Empieza desde un puerto de salida
graph-error-connection-changed = El grafo cambió durante esta conexión
graph-error-graph-changed = El grafo cambió durante esta edición
graph-error-port-removed = Se eliminó el puerto
graph-error-edge-removed = Se eliminó la conexión
graph-error-choose-output-port = Elige primero un puerto de salida
graph-error-choose-output = Elige primero una salida
graph-error-select-node = Selecciona un nodo
graph-error-clipboard-empty = El portapapeles no contiene texto de grafo
graph-error-no-active-move = No hay ningún movimiento de nodo en curso
graph-error-size-limit = Se superó el límite de tamaño del grafo
graph-error-ids-unique = Los ID del grafo deben ser distintos de cero y únicos
graph-error-invalid-node = Posición o etiqueta de nodo no válida
graph-error-invalid-port = Un puerto necesita un nodo existente y una clave de tipo acotada
graph-error-type-mismatch = Conecta una salida a una entrada del mismo tipo
graph-error-duplicate-connection = Esta conexión ya existe
graph-error-port-capacity = Se superó la capacidad del puerto
graph-error-cycle = Este grafo no admite ciclos dirigidos
graph-error-paste-offset = El desplazamiento de pegado debe ser finito
graph-error-ids-exhausted = Se agotaron los ID del grafo
graph-error-clipboard-version = Versión del portapapeles de grafo no compatible
graph-error-copy-selection = Selecciona nodos existentes para copiar
graph-error-clipboard-size = Se superó el límite de tamaño del portapapeles de grafo
timeline-error-timebase = Base de tiempo o velocidad de fotogramas no válida
timeline-error-timebase-inexact = La base de tiempo no puede representar este fotograma con exactitud
timeline-error-time-overflow = Desbordamiento del tiempo de la línea de tiempo
timeline-error-ticks-positive = Los ticks por segundo deben ser positivos
timeline-error-size-limit = Se superó el límite de tamaño de la línea de tiempo
timeline-error-ids-unique = Los ID de la línea de tiempo deben ser distintos de cero y únicos
timeline-error-invalid-clip = Un clip necesita una pista existente y un intervalo semiabierto positivo
timeline-error-clip-duration-overflow = Desbordamiento de la duración del clip
timeline-error-duration-overflow = Desbordamiento de la duración
timeline-error-clip-removed = Se eliminó el clip
timeline-error-clip-locked = El clip o la pista está bloqueado
timeline-error-track-removed = Se eliminó la pista
timeline-error-track-not-empty = Solo se pueden eliminar pistas vacías y desbloqueadas
timeline-error-target-track-locked = La pista de destino está bloqueada
timeline-error-track-locked = La pista está bloqueada
timeline-error-marker-removed = Se eliminó el marcador
timeline-error-coordinate-not-finite = La coordenada de la línea de tiempo no es finita
timeline-error-coordinate-overflow = Desbordamiento de la coordenada de la línea de tiempo
timeline-error-finish-pointer-edit = Termina o cancela primero la edición con el puntero
timeline-error-clip-edit-active = Ya hay una edición de clip en curso
timeline-error-edit-active = Ya hay una edición en curso
timeline-error-no-target-track = No hay pista de destino
timeline-error-select-clip = Selecciona un clip
timeline-error-select-clip-or-marker = Selecciona un clip o un marcador
timeline-error-no-active-clip-edit = No hay ninguna edición de clip en curso
timeline-error-preview-active-clip = La vista previa debe mover o recortar el clip activo
timeline-error-snap-positive = El paso de ajuste debe ser positivo
preview-error-unavailable = No hay páginas de impresión preparadas disponibles
preview-error-busy = Todavía hay un trabajo de impresión pendiente
preview-error-retired = Se eliminó la vista previa de impresión
preview-error-invalid-setup = Configurar la página requiere un documento y un papel y márgenes válidos
tree-grid-error-tree-column = La columna de árbol debe ser una de las columnas declaradas
tree-grid-error-duplicate-column = Los ID de columna deben ser únicos

menu-shortcut-shadowed = Atajo reemplazado
menu-shortcut-focused-editor = Editor enfocado
menu-shortcut-unavailable = Atajo no disponible

# Typed token selection
token-retired = Este campo de selección se ha eliminado.
token-read-only = Este campo es de solo lectura.
token-invalid-source = Las claves de selección y de opciones deben ser únicas.
token-duplicate = Este elemento ya está seleccionado.
token-unavailable = Este elemento no está disponible para esta operación.
token-limit = Se ha alcanzado el límite de selección.
token-added = Se añadió { $item }.
token-removed = Se eliminó { $item }.
token-cleared = Se eliminaron todos los elementos permitidos.
token-title = Elementos seleccionados
token-missing-label = Selección no disponible
token-clear = Borrar elementos permitidos
token-query = Añadir elemento

# Native Kanban board
kanban-invalid-source = Los identificadores deben ser únicos y referenciar columnas existentes.
kanban-card-missing = Esta tarjeta se ha eliminado.
kanban-column-missing = Esta columna se ha eliminado.
kanban-locked = Esta tarjeta o columna está bloqueada.
kanban-target-missing = La tarjeta de destino se ha eliminado o movido.
kanban-retired = Este tablero se ha eliminado.
kanban-read-only = Este tablero es de solo lectura.
kanban-conflict = El tablero cambió durante el movimiento.
kanban-moved = Se movió { $item } a { $column }.
kanban-title = Tablero
kanban-empty = Sin tarjetas
kanban-to-column = Mover a columna
kanban-up = Subir
kanban-down = Bajar
kanban-top = Mover al principio
kanban-bottom = Mover al final
kanban-move = Mover…
kanban-card-name = { $item }, { $column }
kanban-selected = Tarjeta seleccionada
kanban-card = Tarjeta
kanban-before = Mover antes de una tarjeta

# Pivot aggregation and civil schedule controls.
pivot-title = Tabla dinámica
pivot-total = Total general
pivot-missing = Ausente
pivot-error = Error de agregación
pivot-config = Configurar tabla dinámica
pivot-conflict = La configuración aceptada cambió; cancela para recargar.
pivot-rows = Dimensiones de fila
pivot-columns = Dimensiones de columna
pivot-measures = Medidas
pivot-group = Grupo
pivot-drill = Mostrar registros de origen
pivot-retired = La vista dinámica se ha retirado.
schedule-title = Calendario
schedule-limit = Se superó el límite del calendario.
schedule-invalid = Evento o intervalo de fechas no válido.
schedule-fold = Esta hora ocurre dos veces. Elige un desfase.
schedule-gap = Esta hora no existe en la zona seleccionada.
schedule-loading = Se están cargando eventos o este período está incompleto.
schedule-missing = Esta cita ya no existe.
schedule-locked = Cita bloqueada
schedule-zone-error = Error de zona horaria
schedule-retired = El calendario se ha retirado.
schedule-read-only = Este calendario es de solo lectura.
schedule-conflict = El calendario cambió; cancela para recargar.
schedule-incomplete = Carga este período antes de editar citas.
schedule-finish-edit = Aplica o cancela primero el borrador actual.
schedule-applied = Calendario actualizado.
schedule-new = Nueva cita
schedule-select = Selecciona una cita o crea una.
schedule-empty = No hay citas en este período.
schedule-skipped = Esta fecha civil se omitió en esta zona.
schedule-day-ended = Este día local ha terminado.
schedule-edit-event = Editar cita
schedule-all-day = Todo el día (fecha final excluida)
schedule-event-title = Título de la cita
schedule-start-date = Fecha de inicio
schedule-start-time = Hora de inicio
schedule-end-date = Fecha final (excluida)
schedule-end-time = Hora de fin
schedule-start = Inicio
schedule-end = Fin
schedule-start-fold = Ocurrencia de la hora inicial
schedule-end-fold = Ocurrencia de la hora final
schedule-require-choice = Elige si la hora se repite
schedule-earlier = Instante anterior
schedule-later = Instante posterior
schedule-delete = Eliminar cita
schedule-previous = Período anterior
schedule-next = Período siguiente
schedule-date = Fecha visible
schedule-agenda = Agenda
schedule-day = Día
schedule-week = Semana
schedule-mode = Vista del calendario
schedule-zone = Zona horaria de visualización
schedule-create = Crear cita
schedule-move-previous = Mover a la fecha anterior
schedule-move-next = Mover a la fecha siguiente
schedule-extend = Ampliar 15 minutos / un día
schedule-shorten = Reducir 15 minutos / un día
schedule-selected = Cita seleccionada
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
pivot-invalid-spec = Configuración dinámica no válida.
pivot-unavailable = Los datos de origen no están disponibles.
pivot-limit = Se superó el límite de agregación.
pivot-duplicate = Las claves de origen deben ser únicas.
pivot-type = Un valor de origen tiene un tipo incorrecto.
pivot-nonfinite = Un valor numérico no es finito.
pivot-overflow = El valor agregado excede su rango numérico.
pivot-source-changed = El origen cambió durante la agregación.
schedule-unknown-zone = Zona horaria desconocida.
schedule-invalid-clock = Fecha civil u hora no válida.
schedule-out-of-range = La hora está fuera del rango admitido.

# Paged collection status and native actions.
paging-loaded = { NUMBER($loaded) } cargados
paging-loaded-total = { NUMBER($loaded) } de { NUMBER($total) } cargados
paging-loading = Cargando
paging-failed = Error al cargar
paging-retired = Carga detenida
paging-cancelled = Carga cancelada
paging-end = Todos los elementos cargados
paging-limit = Límite de retención alcanzado
paging-more = Hay más disponibles
paging-load-more = Cargar más
paging-retry = Reintentar
paging-pause = Pausar la carga automática
paging-resume = Reanudar la carga automática
paging-paused = Carga automática pausada

paging-retained = { NUMBER($retained) } conservados en esta ventana
paging-retention-blocked = Los registros conservados siguen en uso. Termine la edición o desplácese más allá y vuelva a intentarlo

paging-load-before = Cargar anteriores
paging-retry-before = Reintentar registros anteriores
paging-loading-before = Cargando registros anteriores

content-status-loading = Cargando…
content-status-refreshing = Actualizando…
content-status-empty = Todavía no hay nada
content-status-filtered-empty = Ningún elemento coincide con el filtro actual
content-status-failed = No se pudo cargar
content-status-interrupted = Se interrumpió la carga
content-status-retired = Ya no está disponible

# The component preview runner's own toolbar.
preview-controls = Controles de vista previa
preview-reset-fixture = Restablecer fixture
preview-appearance-light = Claro
preview-appearance-dark = Oscuro
preview-appearance-system = Sistema
document-action-save = Guardar
document-action-save-as = Guardar como…
document-close-title = ¿Guardar los cambios antes de cerrar?
document-close-save = Guardar cambios
document-close-discard = Descartar cambios
document-close-cancel = Seguir editando
document-untitled = Sin título
document-error-busy = Hay otra operación del documento en curso
document-error-unsettled = Termina la composición o la vista previa de la edición antes de guardar o cerrar
document-error-retired = Este documento se ha cerrado
document-error-stale = El documento cambió; confirma la operación de nuevo
document-error-no-location = Elige una ubicación con Guardar como
document-error-external-change = El archivo cambió en el disco; elige Guardar como o sobrescríbelo explícitamente
