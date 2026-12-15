# openapp-widgets crate-bundle catalog — ja (Japanese).
#
# Locale-distinct translations of the en-US source bundle (covered by the
# localized widget end-to-end tests).

# DefaultTextContextMenu
context-menu-cut          = 切り取り
context-menu-copy         = コピー
context-menu-paste        = 貼り付け
context-menu-select-all   = すべて選択

# Correction menu — Add to Dictionary / Ignore (machine-translated)
context-menu-add-to-dictionary = 辞書に追加
context-menu-ignore-spelling   = 無視

# FormDialog action-row labels
form-dialog-apply         = 適用
form-dialog-cancel        = キャンセル

# FindBar placeholder + button labels
find-bar-placeholder      = 検索
find-bar-replace          = 置換
find-bar-replace-all      = 全置換
find-bar-replace-with     = 置換後の文字列

# FindBar match counter — `$current` / `$total` plural-bearing args.
find-bar-no-matches       = 一致なし
find-bar-match-counter    = { NUMBER($total) } 件中 { NUMBER($current) } 件目

# Virtualized-collection selection readout (collection_a11y.rs) — the audible
# `value` the ListView / TableView / VirtualList / Tree / open-list container
# node speaks. See the en-US bundle for the per-key semantics. Japanese has a
# single CLDR plural category, so `-size` needs no `[one]` variant.
collection-readout-size   = { $count } 件
collection-readout-row-of = { NUMBER($total) } 行中 { NUMBER($position) } 行目
collection-readout-cardinality = { NUMBER($total) } 件中 { NUMBER($count) } 件を選択

# 並べ替え可能な列見出し (table_view.rs) — en-US カタログ参照。
table-header-sorted-ascending = 昇順で並べ替え済み
table-header-sorted-descending = 降順で並べ替え済み

# Named overlay container (toast.rs) — en-US カタログ参照。
toast-overlay-container-label = 通知

# Operable split divider (splitter.rs / split_view.rs) — the default accessible
# NAME of the divider a user moves (AxRole::Splitter), so VoiceOver
# announces "Divider, splitter" instead of an unnamed control.
split-divider-label = 区切り線

# DateTimePicker halves (date_time_picker.rs): each half names itself; the
# composite's own label names the group around them.
date-time-picker-date-label = 日付
date-time-picker-time-label = 時刻

# TimePicker の入力中のフィールド: フィールド名、時刻。
time-picker-field-hour = 時
time-picker-field-minute = 分
time-picker-field-second = 秒
time-picker-field-day-period = 午前/午後
time-picker-value = { $field }、{ $time }

# Percent readout: CLDR's percent pattern for the language.
percent-readout = { NUMBER($value) }%

ranged-readout = { $value }（最小 { $min }、最大 { $max }）
ranged-span-readout = { $low } – { $high }
progress-busy-readout = 処理中
progress-spinner-name = 読み込み中
toolbar-overflow-label = その他

# Chrome words: the Wizard's footer, the About dialog, an empty
# dynamic submenu, the colour picker's cleared colour, the split button's
# caret, the command palettes.
wizard-back                  = 戻る
wizard-next                  = 次へ
wizard-finish                = 完了
wizard-cancel                = キャンセル
wizard-step-of               = ステップ { NUMBER($step) }/{ NUMBER($count) }
wizard-step-titled           = ステップ { NUMBER($step) }/{ NUMBER($count) }：{ $title }
about-dialog-ok              = OK
about-dialog-name            = バージョン情報
menu-empty-submenu           = 項目なし
color-picker-no-color        = 色なし
split-button-show-options    = オプションを表示
command-palette-placeholder  = コマンドを入力…
command-palette-toggle-title = コマンドパレットの表示/非表示
command-palette-search-label = コマンドを検索

# Platform menus
menu-undo            = 取り消す
menu-redo            = やり直す
menu-cut             = 切り取り
menu-copy            = コピー
menu-paste           = 貼り付け
menu-select-all      = すべて選択
menu-close-window    = ウインドウを閉じる
menu-minimize        = しまう
menu-zoom            = 拡大/縮小
menu-quit            = 終了
menu-file            = ファイル
menu-edit            = 編集
menu-window          = ウインドウ
menu-help            = ヘルプ
menu-app-about       = { $app }について
menu-app-hide        = { $app }を非表示
menu-app-hide-others = ほかを非表示
menu-app-show-all    = すべてを表示
menu-app-quit        = { $app }を終了

# SheetView
sheet-true  = TRUE
sheet-false = FALSE

# Off-macOS standard application actions (lsvc-06).
menu-about = このアプリについて
menu-preferences = 設定…
# Required field marker, a separate label part at the label face.
form-field-required-marker = 必須

# Native relative page references, frozen into prepared field glyphs.
doc-field-above = 上
doc-field-below = 下
doc-field-on-page = { "{page}" } ページ

# Native spreadsheet cell editor
sheet-cell-editor = セルエディター
## グラフ — en-US カタログ参照。
chart-kind-line = 折れ線グラフ
chart-kind-area = 面グラフ
chart-kind-bar = 棒グラフ
chart-kind-scatter = 散布図
chart-kind-bubble = バブルチャート
chart-kind-pie = 円グラフ
chart-kind-donut = ドーナツグラフ
chart-kind-sparkline = スパークライン
chart-summary = { $kind }、{ NUMBER($series) } 系列
chart-summary-range = { $kind }、{ NUMBER($series) } 系列、{ $from }–{ $to }
chart-summary-slices = { $kind }、{ NUMBER($count) } 区分
chart-point = { $x }：{ $value }
chart-percent = { $value }%
chart-accounting-negative = ({ $amount })
chart-accounting-zero = -
chart-point-series = { $x }、{ $series }：{ $value }
chart-point-size = { $point }、サイズ { $size }
chart-slice = { $label }：{ $share }（{ $value }）
chart-slice-series = { $label }、{ $series }：{ $share }（{ $value }）
chart-trend-linear = 線形
chart-trend-exponential = 指数
chart-trend-logarithmic = 対数
chart-trend-power = 累乗
chart-trend-polynomial = 多項式
chart-trend-moving-average = 移動平均
chart-trendline = 近似曲線（{ $kind }）
chart-trendline-series = 近似曲線（{ $kind }）、{ $series }
chart-trendline-equation = { $trend }：{ $equation }
chart-trendline-fit = { $trend }：{ $equation }、{ $r_squared }
chart-other = その他
chart-state-empty = データがありません
chart-state-loading = データを読み込み中…
chart-state-error = データを読み込めませんでした
chart-table = データ表
chart-column-series = 系列
chart-column-category = カテゴリ
chart-column-x = X
chart-column-value = 値
chart-column-share = 割合
chart-column-size = サイズ
chart-legend = 凡例
chart-legend-secondary = { $series }（第 2 軸）
chart-list-separator = 、

## Search field.
# The search field's hint while empty.
search-field-placeholder = 検索
# The search field's clear button (its accessible name).
search-field-clear = 検索をクリア

## Alert / confirm.
alert-ok = OK
alert-cancel = キャンセル

## Links.

## Popover.

# Accessible dismiss action for the notification banner.
notification-banner-dismiss = 閉じる

# Native pattern validation, distinct from a valid query with no matches.
find-bar-invalid-pattern = 無効なパターン
find-bar-incomplete-pattern = 未完成のパターン
find-bar-pattern-limit = パターンが大きすぎます

property-apply = 適用

property-cancel = キャンセル

property-reset = リセット

property-mixed = 複数の値

filter-add-rule = ルールを追加

filter-add-group = グループを追加

filter-remove = 削除

filter-move-up = 上に移動

filter-move-down = 下に移動

filter-match = 条件

filter-field = フィールド

filter-operator = 演算子

filter-value = 値

filter-add-value = 値を追加

property-search = プロパティを検索

filter-move-to-group = グループに移動

# Read-only text comparison
diff-original = 元のテキスト
diff-modified = 変更後
diff-unified = 統合差分
diff-side-by-side = 左右に表示
diff-previous = 前の変更
diff-next = 次の変更
diff-cancel = 比較をキャンセル
diff-pending = 比較中…
diff-executor-required = 大きなテキストの比較には非同期エグゼキューターが必要です。
diff-cancelled = 比較をキャンセルしました
diff-size-limit = 入力がサイズ制限を超えています。
diff-work-limit = 比較が処理量の制限を超えています。
diff-hunk-summary = 変更 { NUMBER($current) } / { NUMBER($total) }：− 元のテキスト { $original }；+ 変更後 { $modified }
diff-change-count = { NUMBER($count) } 件の変更
diff-empty-range = { NUMBER($line) } 行目の後
diff-line-range = { NUMBER($start) }～{ NUMBER($end) } 行

# Canvas editors
timeline-title = タイムライン
timeline-ruler = 時間ルーラー：ドラッグして再生ヘッドを移動
timeline-earlier = 前に移動
timeline-later = 後に移動
timeline-playhead = 再生ヘッド（ティック）
timeline-start = 開始（ティック）
timeline-end = 終了（ティック）
timeline-track = トラック ID
editor-zoom-in = 拡大
editor-zoom-out = 縮小
editor-cancel = 編集をキャンセル
editor-no-selection = 編集するオブジェクトを選択
editor-name = 名前
timeline-marker-time = マーカーの時刻
graph-title = ノードグラフ
graph-node = ノード
graph-input = 入力
graph-output = 出力
graph-edge = 接続
graph-port-help = 出力を有効にしてから入力を有効にすると接続します。Escape でキャンセル。
graph-connecting = 接続元のポート
graph-connect-help = 出力と入力を選択すると、ドラッグせずに接続できます。
graph-connect = 接続
graph-unlimited = 接続数の制限なし
graph-position-x = X
graph-position-y = Y
editor-locked = ロック中
editor-delete = 選択項目を削除
editor-copy = ノードをコピー
editor-paste = ノードを貼り付け

image-source-failed = 画像を読み込むかデコードできませんでした。

scene-fit = 全体表示 (Home)
scene-logical-size = 論理 100%
scene-device-size = デバイスピクセル 1:1
scene-rotate-left = 左に回転
scene-rotate-right = 右に回転
scene-reset-rotation = 回転をリセット
scene-mode-fit = 全体表示
scene-mode-manual = 手動
scene-set-zoom = 倍率を設定 (%)
scene-zoom-status = { $mode }: { NUMBER($percent) }%

tree-grid-toggle = 行を展開または折りたたむ

# Physical print preview; page layout and output share the accepted document.
preview-title = 印刷プレビュー
preview-previous = 前のページ
preview-next = 次のページ
preview-page-status = { NUMBER($page) } / { NUMBER($count) } ページ
preview-selected-page = { $page }（現在）
preview-go-page = ページへ移動
preview-fit-page = ページ全体
preview-fit-width = 幅に合わせる
preview-actual-size = 100%
preview-zoom-status = { NUMBER($percent) }%
preview-page-canvas = 印刷ページ。Page Up と Page Down で移動、矢印キーでパン、プラスとマイナスでズーム。
preview-thumbnails = ページのサムネイル
preview-export = PDF を書き出す
preview-print = プリント…
preview-print-pending = プリント中…
preview-print-completed = プリントジョブが完了しました
preview-print-cancelled = プリントをキャンセルしました
preview-print-failed = プリントに失敗しました: { $reason }
preview-source-text = 書類のソーステキスト
preview-page-setup = ページ設定
preview-setup-unavailable = ページ設定には所有する書類が必要で、保留中のプリントジョブがない必要があります。
preview-source-changed = 書類が変更されました。キャンセルしてページ設定を再読み込みしてください。
preview-paper = 用紙
preview-letter = US レター
preview-a4 = A4
preview-custom = カスタム
preview-orientation = 方向
preview-portrait = 縦
preview-landscape = 横
preview-width = 用紙の幅
preview-height = 用紙の高さ
preview-margin-top = 上余白
preview-margin-right = 右余白
preview-margin-bottom = 下余白
preview-margin-left = 左余白
preview-units = 寸法は書類の単位を使用します。適用時に単位あたりの PDF ポイントは保持されます。セクションの上書きは書類の一部として残ります。
preview-print-unsupported = このプラットフォームではプリントを利用できません。
preview-print-invalid-pdf = プリンタは準備された PDF を開けませんでした。
preview-thumbnail = { NUMBER($page) } ページ
preview-current-thumbnail = • { NUMBER($page) } ページ
preview-page-hint = ページ
preview-document-text = 書類のテキスト

# Buildout widget messages: filter labels, validation and edit errors shown in
# each widget's error summary, and construction errors. filter-error-depth and
# filter-error-size spell filter_builder's MAX_DEPTH (8) and MAX_NODES (200).
filter-op-equals = 等しい
filter-op-not-equals = 等しくない
filter-op-less = より小さい
filter-op-less-equal = 以下
filter-op-greater = より大きい
filter-op-greater-equal = 以上
filter-op-between = 範囲内
filter-op-in = いずれかに一致
filter-op-contains = 含む
filter-op-starts-with = で始まる
filter-op-ends-with = で終わる
filter-op-is-null = null である
filter-op-is-not-null = null でない
filter-logic-and = かつ
filter-logic-or = または
filter-group-name = グループ { NUMBER($id) }
filter-value-numbered = 値 { NUMBER($index) }
filter-rule-removed = ルールを削除しました
filter-error-duplicate-field = スキーマのフィールド ID が重複しています
filter-error-choice-type = 選択肢の型がフィールドと異なります
filter-error-depth = ネストの深さは最大 8 です
filter-error-duplicate-node = ノード ID が重複しています
filter-error-empty-group = このグループにはルールが必要です
filter-error-unknown-field = 不明なフィールドです
filter-error-operator-incompatible = 演算子がフィールドと互換性がありません
filter-error-operands-required = 必須のオペランドを入力してください
filter-error-operand-invalid = オペランドの型または選択肢が無効です
filter-error-bounds-order = 下限が上限を超えています
filter-error-size = フィルターのサイズは最大 200 ノードです
filter-error-applied-changed = 適用済みのフィルターが変更されました。キャンセルして再読み込みしてください
filter-error-ids-exhausted = フィルターのノード ID を使い切りました
filter-error-no-fields = 利用できるフィールドがありません
filter-error-unknown-group = 不明なグループです
filter-error-unknown-node = 不明なノードまたはルートです
filter-error-move-into-self = ノードをそれ自身の中に移動することはできません
filter-error-move-into-descendant = グループをその子孫の中に移動することはできません
filter-error-invalid-destination = 移動先の位置が無効です
filter-error-earlier-operand = 先に前のオペランドを入力してください
property-error-source-changed = ソースが変更されました。キャンセルして再読み込みしてください。
property-error-read-only = このプロパティは読み取り専用です。
property-error-revision-changed = ターゲットまたはソースのリビジョンが変更されました。キャンセルして再読み込みしてください。
property-error-unavailable = このプロパティは利用できません。
property-error-no-default = デフォルト値がありません。
property-error-duplicate-id = インスペクタのプロパティ ID が重複しています: { $id }
editor-preparation-invalid = 適用する前に無効な値を修正してください。
editor-preparation-composing = 適用する前に入力中の文字を確定してください。
editor-preparation-disabled = このフィールドは無効です。
number-field-mixed-values = 複数の値
number-field-no-selection = 選択なし
number-field-edit-not-applied = 編集を適用できませんでした
number-field-value-required = 数値を入力してください
number-field-invalid-number = 無効な数値です
number-field-not-finite = 数値は有限である必要があります
editor-error-document-unavailable = 書類を利用できません
editor-error-finish-current-edit = 先に現在の編集を完了またはキャンセルしてください
editor-error-document-changed = この編集中に書類が変更されました
editor-error-revision-exhausted = 書類のリビジョンを使い切りました
editor-error-gesture-rejected = ジェスチャが拒否されました
editor-error-select-object = オブジェクトを選択してください
editor-error-object-removed = オブジェクトが削除されました
graph-node-locked-label = { $label }（ロック中）
graph-error-finish-node-edit-first = 先にノードの編集を完了またはキャンセルしてください
graph-error-node-edit-active = ノードの編集がすでに進行中です
graph-error-finish-connection-first = 先に接続を完了またはキャンセルしてください
graph-error-node-removed = ノードが削除されました
graph-error-node-locked = ノードはロックされています
graph-error-finish-node-edit = 先にノードの編集を完了してください
graph-error-output-port-removed = 出力ポートが削除されました
graph-error-input-port-removed = 入力ポートが削除されました
graph-error-start-from-output = 出力ポートから開始してください
graph-error-connection-changed = この接続中にグラフが変更されました
graph-error-graph-changed = この編集中にグラフが変更されました
graph-error-port-removed = ポートが削除されました
graph-error-edge-removed = 接続が削除されました
graph-error-choose-output-port = 先に出力ポートを選択してください
graph-error-choose-output = 先に出力を選択してください
graph-error-select-node = ノードを選択してください
graph-error-clipboard-empty = クリップボードにグラフのテキストがありません
graph-error-no-active-move = 進行中のノード移動はありません
graph-error-size-limit = グラフのサイズ制限を超えました
graph-error-ids-unique = グラフの ID は 0 以外で一意である必要があります
graph-error-invalid-node = ノードの位置またはラベルが無効です
graph-error-invalid-port = ポートには既存のノードと上限のある型キーが必要です
graph-error-type-mismatch = 出力は同じ型の入力に接続してください
graph-error-duplicate-connection = この接続はすでに存在します
graph-error-port-capacity = ポートの容量を超えました
graph-error-cycle = このグラフでは有向サイクルは許可されていません
graph-error-paste-offset = 貼り付けのオフセットは有限の値である必要があります
graph-error-ids-exhausted = グラフの ID を使い切りました
graph-error-clipboard-version = サポートされていないグラフクリップボードのバージョンです
graph-error-copy-selection = コピーする既存のノードを選択してください
graph-error-clipboard-size = グラフクリップボードのサイズ制限を超えました
timeline-error-timebase = タイムベースまたはフレームレートが無効です
timeline-error-timebase-inexact = このタイムベースではこのフレームを正確に表せません
timeline-error-time-overflow = タイムラインの時間がオーバーフローしました
timeline-error-ticks-positive = 1 秒あたりのティック数は正の値である必要があります
timeline-error-size-limit = タイムラインのサイズ制限を超えました
timeline-error-ids-unique = タイムラインの ID は 0 以外で一意である必要があります
timeline-error-invalid-clip = クリップには既存のトラックと正の長さの半開区間が必要です
timeline-error-clip-duration-overflow = クリップの長さがオーバーフローしました
timeline-error-duration-overflow = 長さがオーバーフローしました
timeline-error-clip-removed = クリップが削除されました
timeline-error-clip-locked = クリップまたはトラックがロックされています
timeline-error-track-removed = トラックが削除されました
timeline-error-track-not-empty = 削除できるのはロックされていない空のトラックだけです
timeline-error-target-track-locked = 対象のトラックがロックされています
timeline-error-track-locked = トラックがロックされています
timeline-error-marker-removed = マーカーが削除されました
timeline-error-coordinate-not-finite = タイムラインの座標が有限の値ではありません
timeline-error-coordinate-overflow = タイムラインの座標がオーバーフローしました
timeline-error-finish-pointer-edit = 先にポインタによる編集を完了またはキャンセルしてください
timeline-error-clip-edit-active = クリップの編集がすでに進行中です
timeline-error-edit-active = 編集がすでに進行中です
timeline-error-no-target-track = 対象のトラックがありません
timeline-error-select-clip = クリップを選択してください
timeline-error-select-clip-or-marker = クリップまたはマーカーを選択してください
timeline-error-no-active-clip-edit = 進行中のクリップ編集はありません
timeline-error-preview-active-clip = プレビューでは進行中のクリップを移動またはトリミングする必要があります
timeline-error-snap-positive = スナップの間隔は正の値である必要があります
preview-error-unavailable = 準備済みのプリントページがありません
preview-error-busy = プリントジョブがまだ保留中です
preview-error-retired = 印刷プレビューは削除されました
preview-error-invalid-setup = ページ設定には書類と有効な用紙/余白が必要です
tree-grid-error-tree-column = ツリー列は宣言された列のいずれかである必要があります
tree-grid-error-duplicate-column = 列 ID は一意である必要があります

menu-shortcut-shadowed = ショートカットが上書きされています
menu-shortcut-focused-editor = フォーカス中のエディター
menu-shortcut-unavailable = ショートカットは使用できません

# Typed token selection
token-retired = この選択フィールドは削除されました。
token-read-only = このフィールドは読み取り専用です。
token-invalid-source = 選択と候補のキーは一意である必要があります。
token-duplicate = この項目は選択済みです。
token-unavailable = この項目ではこの操作を実行できません。
token-limit = 選択数の上限に達しました。
token-added = { $item } を追加しました。
token-removed = { $item } を削除しました。
token-cleared = 削除可能な項目をすべて削除しました。
token-title = 選択した項目
token-missing-label = 利用できない選択項目
token-clear = 削除可能な項目をクリア
token-query = 項目を追加

# Native Kanban board
kanban-invalid-source = 識別子は一意で、存在する列を参照する必要があります。
kanban-card-missing = このカードは削除されました。
kanban-column-missing = この列は削除されました。
kanban-locked = このカードまたは列はロックされています。
kanban-target-missing = 移動先のカードは削除されたか、列が変更されました。
kanban-retired = このボードは削除されました。
kanban-read-only = このボードは読み取り専用です。
kanban-conflict = 移動中にボードが変更されました。
kanban-moved = { $item } を { $column } に移動しました。
kanban-title = ボード
kanban-empty = カードはありません
kanban-to-column = 列に移動
kanban-up = 上へ移動
kanban-down = 下へ移動
kanban-top = 先頭へ移動
kanban-bottom = 末尾へ移動
kanban-move = 移動…
kanban-card-name = { $item }、{ $column }
kanban-selected = 選択したカード
kanban-card = カード
kanban-before = カードの前へ移動

# Pivot aggregation and civil schedule controls.
pivot-title = ピボットテーブル
pivot-total = 総計
pivot-missing = 欠損
pivot-error = 集計エラー
pivot-config = ピボットを設定
pivot-conflict = 確定済みの設定が変更されました。キャンセルして再読み込みしてください。
pivot-rows = 行のディメンション
pivot-columns = 列のディメンション
pivot-measures = 集計値
pivot-group = グループ
pivot-drill = 元のレコードを表示
pivot-retired = ピボットビューは削除されました。
schedule-title = 予定表
schedule-limit = 予定表の上限を超えました。
schedule-invalid = 予定または日付範囲が無効です。
schedule-fold = この時刻は2回あります。オフセットを選択してください。
schedule-gap = 選択したタイムゾーンにこの時刻は存在しません。
schedule-loading = 予定を読み込み中か、この期間のデータが不完全です。
schedule-missing = この予定は存在しません。
schedule-locked = ロックされた予定
schedule-zone-error = タイムゾーンのエラー
schedule-retired = 予定表は削除されました。
schedule-read-only = この予定表は読み取り専用です。
schedule-conflict = 予定表が変更されました。キャンセルして再読み込みしてください。
schedule-incomplete = 予定を編集する前にこの期間を読み込んでください。
schedule-finish-edit = 現在の予定の下書きを適用またはキャンセルしてください。
schedule-applied = 予定表を更新しました。
schedule-new = 新しい予定
schedule-select = 予定を選択するか作成してください。
schedule-empty = この期間に予定はありません。
schedule-skipped = このタイムゾーンではこの日付はスキップされました。
schedule-day-ended = この地域の一日は終了しました。
schedule-edit-event = 予定を編集
schedule-all-day = 終日（終了日は含まない）
schedule-event-title = 予定のタイトル
schedule-start-date = 開始日
schedule-start-time = 開始時刻
schedule-end-date = 終了日（含まない）
schedule-end-time = 終了時刻
schedule-start = 開始
schedule-end = 終了
schedule-start-fold = 開始時刻の出現順
schedule-end-fold = 終了時刻の出現順
schedule-require-choice = 時刻が繰り返す場合は選択
schedule-earlier = 早い方の時刻
schedule-later = 遅い方の時刻
schedule-delete = 予定を削除
schedule-previous = 前の期間
schedule-next = 次の期間
schedule-date = 表示する日付
schedule-agenda = 予定一覧
schedule-day = 日
schedule-week = 週
schedule-mode = 予定表の表示形式
schedule-zone = 表示タイムゾーン
schedule-create = 予定を作成
schedule-move-previous = 前の日付に移動
schedule-move-next = 次の日付に移動
schedule-extend = 15分／1日延長
schedule-shorten = 15分／1日短縮
schedule-selected = 選択された予定
# Composition of already-translated parts: order and separators.
pivot-column-name = { $path } · { $measure }
pivot-error-detail = { $label }：{ $error }
# A validation summary row: the field's name, then its message.
form-validation-summary-row = { $label }：{ $message }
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
schedule-fold-choice = { $label }：{ $earlier } ({ $earlier_unix }) / { $later } ({ $later_unix })
pivot-invalid-spec = ピボットの設定が無効です。
pivot-unavailable = 元データを利用できません。
pivot-limit = 集計の上限を超えました。
pivot-duplicate = 元レコードのキーは一意にしてください。
pivot-type = 元データの値の型が違います。
pivot-nonfinite = 数値が有限ではありません。
pivot-overflow = 集計値が数値の範囲を超えました。
pivot-source-changed = 集計中に元データが変更されました。
schedule-unknown-zone = 不明なタイムゾーンです。
schedule-invalid-clock = 日付または時刻が無効です。
schedule-out-of-range = 時刻が対応範囲外です。

# Paged collection status and native actions.
paging-loaded = { NUMBER($loaded) } 件読み込み済み
paging-loaded-total = { NUMBER($total) } 件中 { NUMBER($loaded) } 件読み込み済み
paging-loading = 読み込み中
paging-failed = 読み込みに失敗しました
paging-retired = 読み込みを停止しました
paging-cancelled = 読み込みをキャンセルしました
paging-end = すべて読み込み済み
paging-limit = 保持上限に達しました
paging-more = 続きがあります
paging-load-more = さらに読み込む
paging-retry = 再試行
paging-pause = 自動読み込みを一時停止
paging-resume = 自動読み込みを再開
paging-paused = 自動読み込みを一時停止中

paging-retained = このウィンドウに { NUMBER($retained) } 件保持
paging-retention-blocked = 保持されている項目は使用中です。編集を終了するか先へスクロールしてから再試行してください

paging-load-before = 前の項目を読み込む
paging-retry-before = 前の項目を再試行
paging-loading-before = 前の項目を読み込み中

content-status-loading = 読み込み中…
content-status-refreshing = 更新中…
content-status-empty = まだ何もありません
content-status-filtered-empty = 現在のフィルタに一致する項目はありません
content-status-failed = 読み込めませんでした
content-status-interrupted = 読み込みが中断されました
content-status-retired = 利用できなくなりました

# The component preview runner's own toolbar.
preview-controls = プレビューのコントロール
preview-reset-fixture = フィクスチャをリセット
preview-appearance-light = ライト
preview-appearance-dark = ダーク
preview-appearance-system = システム
document-action-save = 保存
document-action-save-as = 別名で保存…
document-close-title = 閉じる前に変更を保存しますか？
document-close-save = 変更を保存
document-close-discard = 変更を破棄
document-close-cancel = 編集を続ける
document-untitled = 名称未設定
document-error-busy = 書類の別の操作が進行中です
document-error-unsettled = 保存または閉じる前に、入力の変換または編集プレビューを完了してください
document-error-retired = この書類は閉じられました
document-error-stale = 書類が変更されました。操作をもう一度確認してください
document-error-no-location = 「別名で保存」で保存場所を選んでください
document-error-external-change = ファイルがディスク上で変更されました。「別名で保存」を選ぶか、明示的に上書きしてください
