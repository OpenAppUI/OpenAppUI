# openapp-widgets crate-bundle catalog — ar (Arabic, RTL).
#
# Locale-distinct translations of the en-US source bundle. Arabic is a
# right-to-left locale; the localized widget end-to-end tests cover it.

# DefaultTextContextMenu
context-menu-cut          = قص
context-menu-copy         = نسخ
context-menu-paste        = لصق
context-menu-select-all   = تحديد الكل

# Correction menu — Add to Dictionary / Ignore (machine-translated)
context-menu-add-to-dictionary = إضافة إلى القاموس
context-menu-ignore-spelling   = تجاهل

# FormDialog action-row labels
form-dialog-apply         = تطبيق
form-dialog-cancel        = إلغاء

# FindBar placeholder + button labels
find-bar-placeholder      = بحث
find-bar-replace          = استبدال
find-bar-replace-all      = استبدال الكل
find-bar-replace-with     = استبدال بـ

# FindBar match counter — `$current` / `$total` plural-bearing args.
find-bar-no-matches       = لا توجد نتائج
find-bar-match-counter    = { NUMBER($current) } من { NUMBER($total) }

# Virtualized-collection selection readout (collection_a11y.rs) — the audible
# `value` the ListView / TableView / VirtualList / Tree / open-list container
# node speaks. See the en-US bundle for the per-key semantics. RTL: Fluent
# wraps every interpolated placeable in FSI…PDI isolates; collection_a11y::
# ax_readout strips them out of the semantic accesskit `value`.
# Every CLDR category of Arabic (zero, one, two, few, many, other); the zero,
# two, few and many forms are machine-translated.
collection-readout-size   = { $count ->
        [zero] لا عناصر
        [one] عنصر واحد
        [two] عنصران
        [few] { $count } عناصر
        [many] { $count } عنصرًا
       *[other] { $count } عنصر
    }
collection-readout-row-of = الصف { NUMBER($position) } من { NUMBER($total) }
collection-readout-cardinality = { NUMBER($count) } من { NUMBER($total) } محدد

# رأس عمود قابل للفرز (table_view.rs) — انظر كتالوج en-US.
table-header-sorted-ascending = مرتبة تصاعديًا
table-header-sorted-descending = مرتبة تنازليًا

# Named overlay container (toast.rs) — انظر كتالوج en-US.
toast-overlay-container-label = الإشعارات

# Operable split divider (splitter.rs / split_view.rs) — the default accessible
# NAME of the divider a user moves (AxRole::Splitter), so VoiceOver
# announces "Divider, splitter" instead of an unnamed control.
split-divider-label = فاصل

# DateTimePicker halves (date_time_picker.rs): each half names itself; the
# composite's own label names the group around them.
date-time-picker-date-label = التاريخ
date-time-picker-time-label = الوقت

# TimePicker: الحقل النشط — اسم الحقل ثم الوقت.
time-picker-field-hour = الساعات
time-picker-field-minute = الدقائق
time-picker-field-second = الثواني
time-picker-field-day-period = ص/م
time-picker-value = { $field }، { $time }

# Percent readout: CLDR's percent pattern for the language.
percent-readout = { NUMBER($value) }٪؜

ranged-readout = { $value } (الحد الأدنى { $min }، الحد الأقصى { $max })
ranged-span-readout = { $low } – { $high }
progress-busy-readout = قيد التنفيذ
progress-spinner-name = جارٍ التحميل
toolbar-overflow-label = المزيد

# Chrome words: the Wizard's footer, the About dialog, an empty
# dynamic submenu, the colour picker's cleared colour, the split button's
# caret, the command palettes.
wizard-back                  = السابق
wizard-next                  = التالي
wizard-finish                = إنهاء
wizard-cancel                = إلغاء
wizard-step-of               = الخطوة { NUMBER($step) } من { NUMBER($count) }
wizard-step-titled           = الخطوة { NUMBER($step) } من { NUMBER($count) }: { $title }
about-dialog-ok              = حسنًا
about-dialog-name            = حول
menu-empty-submenu           = لا توجد عناصر
color-picker-no-color        = بلا لون
split-button-show-options    = إظهار الخيارات
command-palette-placeholder  = اكتب أمرًا…
command-palette-toggle-title = إظهار لوحة الأوامر أو إخفاؤها
command-palette-search-label = البحث في الأوامر

# Platform menus
menu-undo            = تراجع
menu-redo            = إعادة
menu-cut             = قص
menu-copy            = نسخ
menu-paste           = لصق
menu-select-all      = تحديد الكل
menu-close-window    = إغلاق النافذة
menu-minimize        = تصغير
menu-zoom            = تكبير/تصغير
menu-quit            = إنهاء
menu-file            = ملف
menu-edit            = تحرير
menu-window          = نافذة
menu-help            = مساعدة
menu-app-about       = حول { $app }
menu-app-hide        = إخفاء { $app }
menu-app-hide-others = إخفاء الآخرين
menu-app-show-all    = إظهار الكل
menu-app-quit        = إنهاء { $app }

# SheetView
sheet-true  = صحيح
sheet-false = خطأ

# Off-macOS standard application actions (lsvc-06).
menu-about = حول
menu-preferences = التفضيلات…
# Required field marker, a separate label part at the label face.
form-field-required-marker = مطلوب

# Native relative page references, frozen into prepared field glyphs.
doc-field-above = أعلاه
doc-field-below = أدناه
doc-field-on-page = في الصفحة { "{page}" }

# Native spreadsheet cell editor
sheet-cell-editor = محرر الخلية
## المخططات — راجع كتالوج en-US.
chart-kind-line = مخطط خطي
chart-kind-area = مخطط مساحي
chart-kind-bar = مخطط شريطي
chart-kind-scatter = مخطط مبعثر
chart-kind-bubble = مخطط فقاعي
chart-kind-pie = مخطط دائري
chart-kind-donut = مخطط حلقي
chart-kind-sparkline = مخطط مصغّر
chart-summary = { $kind }، { $series ->
        [zero] لا سلاسل
        [one] سلسلة واحدة
        [two] سلسلتان
        [few] { NUMBER($series) } سلاسل
        [many] { NUMBER($series) } سلسلةً
       *[other] { NUMBER($series) } سلسلة
    }
chart-summary-range = { $kind }، { $series ->
        [zero] لا سلاسل
        [one] سلسلة واحدة
        [two] سلسلتان
        [few] { NUMBER($series) } سلاسل
        [many] { NUMBER($series) } سلسلةً
       *[other] { NUMBER($series) } سلسلة
    }، { $from }–{ $to }
chart-summary-slices = { $kind }، { $count ->
        [zero] لا شرائح
        [one] شريحة واحدة
        [two] شريحتان
        [few] { NUMBER($count) } شرائح
        [many] { NUMBER($count) } شريحةً
       *[other] { NUMBER($count) } شريحة
    }
chart-point = { $x }: { $value }
chart-percent = { $value }٪؜
chart-accounting-negative = ({ $amount })
chart-accounting-zero = -
chart-point-series = { $x }، { $series }: { $value }
chart-point-size = { $point }، الحجم { $size }
chart-slice = { $label }: { $share } ({ $value })
chart-slice-series = { $label }، { $series }: { $share } ({ $value })
chart-trend-linear = خطي
chart-trend-exponential = أسي
chart-trend-logarithmic = لوغاريتمي
chart-trend-power = قوة
chart-trend-polynomial = متعدد الحدود
chart-trend-moving-average = متوسط متحرك
chart-trendline = خط الاتجاه ({ $kind })
chart-trendline-series = خط الاتجاه ({ $kind })، { $series }
chart-trendline-equation = { $trend }: { $equation }
chart-trendline-fit = { $trend }: { $equation }، { $r_squared }
chart-other = أخرى
chart-state-empty = لا توجد بيانات
chart-state-loading = جارٍ تحميل البيانات…
chart-state-error = تعذّر تحميل البيانات
chart-table = جدول البيانات
chart-column-series = السلسلة
chart-column-category = الفئة
chart-column-x = س
chart-column-value = القيمة
chart-column-share = النسبة
chart-column-size = الحجم
chart-legend = وسيلة الإيضاح
chart-legend-secondary = { $series } (المحور الثانوي)
chart-list-separator = { "، " }

## Search field.
# The search field's hint while empty.
search-field-placeholder = بحث
# The search field's clear button (its accessible name).
search-field-clear = مسح البحث

## Alert / confirm.
alert-ok = حسنًا
alert-cancel = إلغاء

## Links.

## Popover.

# Accessible dismiss action for the notification banner.
notification-banner-dismiss = إغلاق

# Native pattern validation, distinct from a valid query with no matches.
find-bar-invalid-pattern = نمط غير صالح
find-bar-incomplete-pattern = نمط غير مكتمل
find-bar-pattern-limit = النمط كبير جدًا

property-apply = تطبيق

property-cancel = إلغاء

property-reset = إعادة تعيين

property-mixed = قيم متعددة

filter-add-rule = إضافة قاعدة

filter-add-group = إضافة مجموعة

filter-remove = إزالة

filter-move-up = نقل لأعلى

filter-move-down = نقل لأسفل

filter-match = مطابقة

filter-field = حقل

filter-operator = عامل

filter-value = قيمة

filter-add-value = إضافة قيمة

property-search = البحث في الخصائص

filter-move-to-group = نقل إلى المجموعة

# Read-only text comparison
diff-original = الأصل
diff-modified = المعدّل
diff-unified = الفروق الموحّدة
diff-side-by-side = جنبًا إلى جنب
diff-previous = التغيير السابق
diff-next = التغيير التالي
diff-cancel = إلغاء المقارنة
diff-pending = جارٍ إجراء المقارنة…
diff-executor-required = تتطلب المقارنات الكبيرة منفّذًا غير متزامن.
diff-cancelled = أُلغيت المقارنة
diff-size-limit = تتجاوز المدخلات حد الحجم المسموح.
diff-work-limit = تتجاوز المقارنة حد العمليات المسموح.
diff-hunk-summary = التغيير { NUMBER($current) } من { NUMBER($total) }: − الأصل { $original }؛ + المعدّل { $modified }
diff-change-count = { $count ->
    [zero] لا تغييرات
    [one] تغيير واحد
    [two] تغييران
    [few] { NUMBER($count) } تغييرات
    [many] { NUMBER($count) } تغييرًا
   *[other] { NUMBER($count) } تغيير
}
diff-empty-range = بعد السطر { NUMBER($line) }
diff-line-range = الأسطر { NUMBER($start) }–{ NUMBER($end) }

# Canvas editors
timeline-title = الخط الزمني
timeline-ruler = مسطرة الوقت؛ اسحب لتحريك مؤشر التشغيل
timeline-earlier = نقل إلى وقت أبكر
timeline-later = نقل إلى وقت لاحق
timeline-playhead = مؤشر التشغيل (نبضات)
timeline-start = البداية (نبضات)
timeline-end = النهاية (نبضات)
timeline-track = معرّف المسار
editor-zoom-in = تكبير
editor-zoom-out = تصغير
editor-cancel = إلغاء التعديل
editor-no-selection = اختر كائنًا قابلاً للتعديل
editor-name = الاسم
timeline-marker-time = وقت العلامة
graph-title = مخطط العقد
graph-node = عقدة
graph-input = مدخل
graph-output = مخرج
graph-edge = اتصال
graph-port-help = فعّل مخرجًا ثم مدخلاً للاتصال؛ Escape للإلغاء.
graph-connecting = الاتصال من المنفذ
graph-connect-help = اختر مخرجًا ومدخلاً للاتصال دون سحب.
graph-connect = اتصال
graph-unlimited = اتصالات غير محدودة
graph-position-x = س
graph-position-y = ص
editor-locked = مقفل
editor-delete = حذف المحدد
editor-copy = نسخ العقدة
editor-paste = لصق العقد

image-source-failed = تعذرت قراءة الصورة أو فك ترميزها.

scene-fit = ملاءمة (Home)
scene-logical-size = 100% منطقي
scene-device-size = بكسلات الجهاز 1:1
scene-rotate-left = تدوير لليسار
scene-rotate-right = تدوير لليمين
scene-reset-rotation = إعادة ضبط الدوران
scene-mode-fit = ملاءمة
scene-mode-manual = يدوي
scene-set-zoom = تعيين التكبير (%)
scene-zoom-status = { $mode }: { NUMBER($percent) }%

tree-grid-toggle = توسيع الصف أو طيه

# Physical print preview; page layout and output share the accepted document.
preview-title = معاينة الطباعة
preview-previous = الصفحة السابقة
preview-next = الصفحة التالية
preview-page-status = الصفحة { NUMBER($page) } من { NUMBER($count) }
preview-selected-page = { $page } (الحالية)
preview-go-page = الانتقال إلى الصفحة
preview-fit-page = ملاءمة الصفحة
preview-fit-width = ملاءمة العرض
preview-actual-size = 100٪؜
preview-zoom-status = { NUMBER($percent) }٪؜
preview-page-canvas = صفحة الطباعة. مفتاحا الصفحة السابقة والتالية للتنقل؛ مفاتيح الأسهم للتحريك؛ زائد وناقص للتكبير والتصغير.
preview-thumbnails = مصغرات الصفحات
preview-export = تصدير PDF
preview-print = طباعة…
preview-print-pending = جارٍ الطباعة…
preview-print-completed = اكتملت مهمة الطباعة
preview-print-cancelled = أُلغيت الطباعة
preview-print-failed = فشلت الطباعة: { $reason }
preview-source-text = النص المصدر للمستند
preview-page-setup = إعداد الصفحة
preview-setup-unavailable = يتطلب إعداد الصفحة مستندًا مملوكًا وعدم وجود مهمة طباعة معلقة.
preview-source-changed = تغيّر المستند؛ ألغِ لإعادة تحميل إعداد الصفحة.
preview-paper = الورق
preview-letter = Letter الأمريكي
preview-a4 = A4
preview-custom = مخصص
preview-orientation = الاتجاه
preview-portrait = عمودي
preview-landscape = أفقي
preview-width = عرض الورق
preview-height = ارتفاع الورق
preview-margin-top = الهامش العلوي
preview-margin-right = الهامش الأيمن
preview-margin-bottom = الهامش السفلي
preview-margin-left = الهامش الأيسر
preview-units = تستخدم الأبعاد وحدات المستند؛ تُحفظ نقاط PDF لكل وحدة عند التطبيق. تبقى تجاوزات الأقسام جزءًا من المستند.
preview-print-unsupported = الطباعة غير متاحة على هذا النظام الأساسي.
preview-print-invalid-pdf = تعذّر على الطابعة فتح ملف PDF المُعد.
preview-thumbnail = الصفحة { NUMBER($page) }
preview-current-thumbnail = • الصفحة { NUMBER($page) }
preview-page-hint = الصفحة
preview-document-text = نص المستند

# Buildout widget messages: filter labels, validation and edit errors shown in
# each widget's error summary, and construction errors. filter-error-depth and
# filter-error-size spell filter_builder's MAX_DEPTH (8) and MAX_NODES (200).
filter-op-equals = يساوي
filter-op-not-equals = لا يساوي
filter-op-less = أقل من
filter-op-less-equal = على الأكثر
filter-op-greater = أكبر من
filter-op-greater-equal = على الأقل
filter-op-between = بين
filter-op-in = ضمن
filter-op-contains = يحتوي على
filter-op-starts-with = يبدأ بـ
filter-op-ends-with = ينتهي بـ
filter-op-is-null = فارغ
filter-op-is-not-null = غير فارغ
filter-logic-and = و
filter-logic-or = أو
filter-group-name = المجموعة { NUMBER($id) }
filter-value-numbered = القيمة { NUMBER($index) }
filter-rule-removed = أُزيلت القاعدة
filter-error-duplicate-field = معرّف حقل مخطط البيانات مكرر
filter-error-choice-type = نوع الخيار يختلف عن نوع الحقل
filter-error-depth = الحد الأقصى لعمق التداخل هو 8
filter-error-duplicate-node = معرّف العقدة مكرر
filter-error-empty-group = تحتاج هذه المجموعة إلى قاعدة
filter-error-unknown-field = حقل غير معروف
filter-error-operator-incompatible = العامل غير متوافق مع الحقل
filter-error-operands-required = أكمل المعاملات المطلوبة
filter-error-operand-invalid = نوع المعامل أو الخيار غير صالح
filter-error-bounds-order = الحد الأدنى يتجاوز الحد الأعلى
filter-error-size = الحد الأقصى لحجم التصفية هو 200 عقدة
filter-error-applied-changed = تغيّرت التصفية المطبّقة؛ ألغِ لإعادة التحميل
filter-error-ids-exhausted = نفدت معرّفات عقد التصفية
filter-error-no-fields = لا توجد حقول متاحة
filter-error-unknown-group = مجموعة غير معروفة
filter-error-unknown-node = عقدة أو جذر غير معروف
filter-error-move-into-self = لا يمكن نقل عقدة إلى داخل نفسها
filter-error-move-into-descendant = لا يمكن نقل مجموعة إلى داخل أحد فروعها
filter-error-invalid-destination = موضع الوجهة غير صالح
filter-error-earlier-operand = أكمل المعامل السابق أولاً
property-error-source-changed = تغيّر المصدر؛ ألغِ لإعادة التحميل.
property-error-read-only = هذه الخاصية للقراءة فقط.
property-error-revision-changed = تغيّرت مراجعة الهدف أو المصدر؛ ألغِ لإعادة التحميل.
property-error-unavailable = هذه الخاصية غير متاحة.
property-error-no-default = لا تتوفر قيمة افتراضية.
property-error-duplicate-id = معرّف خاصية مكرر في المفتش: { $id }
editor-preparation-invalid = صحّح القيمة غير الصالحة قبل التطبيق.
editor-preparation-composing = أنهِ تركيب النص قبل التطبيق.
editor-preparation-disabled = هذا الحقل معطّل.
number-field-mixed-values = قيم متعددة
number-field-no-selection = لا يوجد تحديد
number-field-edit-not-applied = تعذّر تطبيق التعديل
number-field-value-required = الرقم مطلوب
number-field-invalid-number = رقم غير صالح
number-field-not-finite = يجب أن يكون الرقم منتهيًا
editor-error-document-unavailable = المستند غير متاح
editor-error-finish-current-edit = أنهِ التعديل الحالي أو ألغِه أولاً
editor-error-document-changed = تغيّر المستند أثناء هذا التعديل
editor-error-revision-exhausted = نفدت مراجعات المستند
editor-error-gesture-rejected = رُفضت الإيماءة
editor-error-select-object = اختر كائنًا
editor-error-object-removed = أُزيل الكائن
graph-node-locked-label = { $label } (مقفل)
graph-error-finish-node-edit-first = أنهِ تعديل العقدة أو ألغِه أولاً
graph-error-node-edit-active = هناك تعديل عقدة جارٍ بالفعل
graph-error-finish-connection-first = أنهِ الاتصال أو ألغِه أولاً
graph-error-node-removed = أُزيلت العقدة
graph-error-node-locked = العقدة مقفلة
graph-error-finish-node-edit = أنهِ تعديل العقدة أولاً
graph-error-output-port-removed = أُزيل منفذ المخرج
graph-error-input-port-removed = أُزيل منفذ المدخل
graph-error-start-from-output = ابدأ من منفذ مخرج
graph-error-connection-changed = تغيّر المخطط أثناء هذا الاتصال
graph-error-graph-changed = تغيّر المخطط أثناء هذا التعديل
graph-error-port-removed = أُزيل المنفذ
graph-error-edge-removed = أُزيل الاتصال
graph-error-choose-output-port = اختر منفذ مخرج أولاً
graph-error-choose-output = اختر مخرجًا أولاً
graph-error-select-node = اختر عقدة
graph-error-clipboard-empty = لا تحتوي الحافظة على نص مخطط
graph-error-no-active-move = لا يوجد نقل عقدة جارٍ
graph-error-size-limit = تم تجاوز حد حجم المخطط
graph-error-ids-unique = يجب أن تكون معرّفات المخطط غير صفرية وفريدة
graph-error-invalid-node = موضع العقدة أو تسميتها غير صالح
graph-error-invalid-port = يحتاج المنفذ إلى عقدة موجودة ومفتاح نوع محدود
graph-error-type-mismatch = صِل مخرجًا بمدخل من النوع نفسه
graph-error-duplicate-connection = هذا الاتصال موجود بالفعل
graph-error-port-capacity = تم تجاوز سعة المنفذ
graph-error-cycle = لا يسمح هذا المخطط بالدورات الموجّهة
graph-error-paste-offset = يجب أن تكون إزاحة اللصق قيمة منتهية
graph-error-ids-exhausted = نفدت معرّفات المخطط
graph-error-clipboard-version = إصدار حافظة المخطط غير مدعوم
graph-error-copy-selection = اختر عقدًا موجودة لنسخها
graph-error-clipboard-size = تم تجاوز حد حجم حافظة المخطط
timeline-error-timebase = الأساس الزمني أو معدل الإطارات غير صالح
timeline-error-timebase-inexact = لا يمكن للأساس الزمني تمثيل هذا الإطار بدقة
timeline-error-time-overflow = تجاوز سعة وقت الخط الزمني
timeline-error-ticks-positive = يجب أن يكون عدد النبضات في الثانية موجبًا
timeline-error-size-limit = تم تجاوز حد حجم الخط الزمني
timeline-error-ids-unique = يجب أن تكون معرّفات الخط الزمني غير صفرية وفريدة
timeline-error-invalid-clip = يحتاج المقطع إلى مسار موجود وفترة نصف مفتوحة موجبة
timeline-error-clip-duration-overflow = تجاوز سعة مدة المقطع
timeline-error-duration-overflow = تجاوز سعة المدة
timeline-error-clip-removed = أُزيل المقطع
timeline-error-clip-locked = المقطع أو المسار مقفل
timeline-error-track-removed = أُزيل المسار
timeline-error-track-not-empty = لا يمكن إزالة إلا المسارات الفارغة غير المقفلة
timeline-error-target-track-locked = المسار الهدف مقفل
timeline-error-track-locked = المسار مقفل
timeline-error-marker-removed = أُزيلت العلامة
timeline-error-coordinate-not-finite = إحداثي الخط الزمني ليس قيمة منتهية
timeline-error-coordinate-overflow = تجاوز سعة إحداثي الخط الزمني
timeline-error-finish-pointer-edit = أنهِ التعديل بالمؤشر أو ألغِه أولاً
timeline-error-clip-edit-active = هناك تعديل مقطع جارٍ بالفعل
timeline-error-edit-active = هناك تعديل جارٍ بالفعل
timeline-error-no-target-track = لا يوجد مسار هدف
timeline-error-select-clip = اختر مقطعًا
timeline-error-select-clip-or-marker = اختر مقطعًا أو علامة
timeline-error-no-active-clip-edit = لا يوجد تعديل مقطع جارٍ
timeline-error-preview-active-clip = يجب أن تنقل المعاينة المقطع النشط أو تقصّه
timeline-error-snap-positive = يجب أن تكون خطوة المحاذاة موجبة
preview-error-unavailable = لا تتوفر صفحات طباعة مُعدّة
preview-error-busy = لا تزال مهمة طباعة معلقة
preview-error-retired = أُزيلت معاينة الطباعة
preview-error-invalid-setup = يتطلب إعداد الصفحة مستندًا وورقًا وهوامش صالحة
tree-grid-error-tree-column = يجب أن يكون عمود الشجرة أحد الأعمدة المُعلنة
tree-grid-error-duplicate-column = يجب أن تكون معرّفات الأعمدة فريدة

menu-shortcut-shadowed = اختصار متجاوز
menu-shortcut-focused-editor = المحرر النشط
menu-shortcut-unavailable = الاختصار غير متاح

# Typed token selection
token-retired = تمت إزالة حقل الاختيار هذا.
token-read-only = هذا الحقل للقراءة فقط.
token-invalid-source = يجب أن تكون مفاتيح الاختيارات والخيارات فريدة.
token-duplicate = هذا العنصر محدد بالفعل.
token-unavailable = هذا العنصر غير متاح لهذه العملية.
token-limit = تم الوصول إلى الحد الأقصى للاختيارات.
token-added = تمت إضافة { $item }.
token-removed = تمت إزالة { $item }.
token-cleared = تمت إزالة جميع العناصر القابلة للإزالة.
token-title = العناصر المحددة
token-missing-label = اختيار غير متاح
token-clear = مسح العناصر القابلة للإزالة
token-query = إضافة عنصر

# Native Kanban board
kanban-invalid-source = يجب أن تكون المعرفات فريدة وتشير إلى أعمدة موجودة.
kanban-card-missing = تمت إزالة هذه البطاقة.
kanban-column-missing = تمت إزالة هذا العمود.
kanban-locked = هذه البطاقة أو هذا العمود مقفل.
kanban-target-missing = تمت إزالة البطاقة المستهدفة أو نقلها إلى عمود آخر.
kanban-retired = تمت إزالة هذه اللوحة.
kanban-read-only = هذه اللوحة للقراءة فقط.
kanban-conflict = تغيرت اللوحة أثناء النقل.
kanban-moved = تم نقل { $item } إلى { $column }.
kanban-title = اللوحة
kanban-empty = لا توجد بطاقات
kanban-to-column = نقل إلى عمود
kanban-up = نقل لأعلى
kanban-down = نقل لأسفل
kanban-top = نقل إلى البداية
kanban-bottom = نقل إلى النهاية
kanban-move = نقل…
kanban-card-name = { $item }، { $column }
kanban-selected = البطاقة المحددة
kanban-card = بطاقة
kanban-before = نقل قبل بطاقة

# Pivot aggregation and civil schedule controls.
pivot-title = جدول محوري
pivot-total = الإجمالي العام
pivot-missing = مفقود
pivot-error = خطأ في التجميع
pivot-config = تكوين الجدول المحوري
pivot-conflict = تغير الجدول المقبول؛ ألغِ لإعادة التحميل.
pivot-rows = أبعاد الصفوف
pivot-columns = أبعاد الأعمدة
pivot-measures = المقاييس
pivot-group = مجموعة
pivot-drill = عرض السجلات المصدر
pivot-retired = أزيل عرض الجدول المحوري.
schedule-title = الجدول الزمني
schedule-limit = تم تجاوز حد قبول الجدول.
schedule-invalid = حدث أو نطاق تاريخ غير صالح.
schedule-fold = يتكرر هذا الوقت مرتين. اختر فرق التوقيت.
schedule-gap = هذا الوقت غير موجود في المنطقة المختارة.
schedule-loading = يتم تحميل الأحداث أو أن هذه الفترة غير مكتملة.
schedule-missing = لم يعد هذا الحدث موجودًا.
schedule-locked = حدث مقفل
schedule-zone-error = خطأ في المنطقة الزمنية
schedule-retired = أزيل الجدول الزمني.
schedule-read-only = هذا الجدول للقراءة فقط.
schedule-conflict = تغير الجدول؛ ألغِ لإعادة التحميل.
schedule-incomplete = حمّل هذه الفترة قبل تعديل المواعيد.
schedule-finish-edit = طبّق مسودة الحدث الحالية أو ألغِها أولاً.
schedule-applied = تم تحديث الجدول.
schedule-new = موعد جديد
schedule-select = اختر موعدًا أو أنشئ موعدًا.
schedule-empty = لا توجد مواعيد في هذه الفترة.
schedule-skipped = تم تخطي هذا التاريخ المدني في هذه المنطقة.
schedule-day-ended = انتهى هذا اليوم المحلي.
schedule-edit-event = تعديل الموعد
schedule-all-day = طوال اليوم (تاريخ النهاية غير مشمول)
schedule-event-title = عنوان الموعد
schedule-start-date = تاريخ البداية
schedule-start-time = وقت البداية
schedule-end-date = تاريخ النهاية (غير مشمول)
schedule-end-time = وقت النهاية
schedule-start = البداية
schedule-end = النهاية
schedule-start-fold = تكرار وقت البداية
schedule-end-fold = تكرار وقت النهاية
schedule-require-choice = اختر إذا تكرر الوقت
schedule-earlier = اللحظة الأسبق
schedule-later = اللحظة اللاحقة
schedule-delete = حذف الموعد
schedule-previous = الفترة السابقة
schedule-next = الفترة التالية
schedule-date = التاريخ المعروض
schedule-agenda = قائمة المواعيد
schedule-day = يوم
schedule-week = أسبوع
schedule-mode = طريقة عرض الجدول
schedule-zone = المنطقة الزمنية للعرض
schedule-create = إنشاء موعد
schedule-move-previous = نقل إلى التاريخ السابق
schedule-move-next = نقل إلى التاريخ التالي
schedule-extend = تمديد 15 دقيقة / يوم واحد
schedule-shorten = تقليص 15 دقيقة / يوم واحد
schedule-selected = الموعد المحدد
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
pivot-invalid-spec = مواصفات الجدول المحوري غير صالحة.
pivot-unavailable = بيانات المصدر غير متاحة.
pivot-limit = تم تجاوز حد التجميع.
pivot-duplicate = يجب أن تكون مفاتيح السجلات فريدة.
pivot-type = قيمة مصدر من نوع غير صحيح.
pivot-nonfinite = قيمة رقمية غير منتهية.
pivot-overflow = تتجاوز القيمة المجمعة نطاقها الرقمي.
pivot-source-changed = تغير المصدر أثناء التجميع.
schedule-unknown-zone = منطقة زمنية غير معروفة.
schedule-invalid-clock = تاريخ مدني أو وقت غير صالح.
schedule-out-of-range = الوقت خارج النطاق المدعوم.

# Paged collection status and native actions.
paging-loaded = تم تحميل { NUMBER($loaded) }
paging-loaded-total = تم تحميل { NUMBER($loaded) } من { NUMBER($total) }
paging-loading = جارٍ التحميل
paging-failed = تعذر التحميل
paging-retired = توقف التحميل
paging-cancelled = أُلغي التحميل
paging-end = تم تحميل جميع العناصر
paging-limit = تم بلوغ حد الاحتفاظ
paging-more = تتوفر عناصر أخرى
paging-load-more = تحميل المزيد
paging-retry = إعادة المحاولة
paging-pause = إيقاف التحميل التلقائي مؤقتًا
paging-resume = استئناف التحميل التلقائي
paging-paused = التحميل التلقائي متوقف مؤقتًا

paging-retained = تم الاحتفاظ بـ { NUMBER($retained) } في هذه النافذة
paging-retention-blocked = لا تزال السجلات السابقة قيد الاستخدام. أكمل التحرير أو مرر بعدها، ثم أعد المحاولة

paging-load-before = تحميل السابق
paging-retry-before = إعادة محاولة السجلات السابقة
paging-loading-before = جارٍ تحميل السجلات السابقة

content-status-loading = جارٍ التحميل…
content-status-refreshing = جارٍ التحديث…
content-status-empty = لا يوجد شيء بعد
content-status-filtered-empty = لا توجد عناصر تطابق عامل التصفية الحالي
content-status-failed = تعذر التحميل
content-status-interrupted = تمت مقاطعة التحميل
content-status-retired = لم يعد متاحًا

# The component preview runner's own toolbar.
preview-controls = عناصر التحكم في المعاينة
preview-reset-fixture = إعادة تعيين الحالة
preview-appearance-light = فاتح
preview-appearance-dark = داكن
preview-appearance-system = النظام
document-action-save = حفظ
document-action-save-as = حفظ باسم…
document-close-title = هل تريد حفظ التغييرات قبل الإغلاق؟
document-close-save = حفظ التغييرات
document-close-discard = تجاهل التغييرات
document-close-cancel = متابعة التحرير
document-untitled = بدون عنوان
document-error-busy = هناك عملية أخرى على المستند قيد التنفيذ
document-error-unsettled = أنهِ إدخال النص أو معاينة التعديل قبل الحفظ أو الإغلاق
document-error-retired = تم إغلاق هذا المستند
document-error-stale = تغيّر المستند؛ أكّد العملية مرة أخرى
document-error-no-location = اختر موقعًا باستخدام «حفظ باسم»
document-error-external-change = تغيّر الملف على القرص؛ اختر «حفظ باسم» أو استبدله صراحةً
