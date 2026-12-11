# openapp-devtools ring fixture v1 — one TraceRecord per line (see tests/common/ring_fixture.rs)
S	1	-	effect::run	1000	-	0	file=s:<src>	line=u:0	effect_id=u:1
X	1	-		2000	250	0
S	2	-	effect::run	3000	-	0	file=s:<src>	line=u:0	effect_id=u:2
X	2	-		4000	250	0
S	3	-	effect::run	5000	-	0	file=s:<src>	line=u:0	effect_id=u:3
X	3	-		6000	250	0
S	4	-	effect::run	7000	-	0	file=s:<src>	line=u:0	effect_id=u:4
X	4	-		8000	250	0
S	5	-	widget::register_children	9000	-	0	file=s:<src>	line=u:0	type_name=s:SignalRoot
X	5	-		10000	250	0
S	6	-	widget::register_text_model	11000	-	0	file=s:<src>	line=u:0	type_name=s:SignalRoot
X	6	-		12000	250	0
S	7	-	widget::bind_widget_id	13000	-	0	file=s:<src>	line=u:0	type_name=s:SignalRoot
X	7	-		14000	250	0
S	8	-	widget::mount	15000	-	0	file=s:<src>	line=u:0	type_name=s:SignalRoot
X	8	-		16000	250	0
S	9	-	signal::flush	17000	-	0	file=s:<src>	line=u:0
E	-	9	signal::flush.counts	18000	-	0	file=s:<src>	line=u:0	n_signals=u:5	n_subscribers=u:0
X	9	-		19000	500	0
E	-	-	signal::set	20000	-	1	file=s:<src>	line=u:0	signal=u:1	prev=d:Size { width: 0.0, height: 0.0 }	new=d:Size { width: 800.0, height: 600.0 }
S	10	-	window_size::sync	21000	-	1	file=s:<src>	line=u:0
E	-	10	signal::set	22000	-	1	file=s:<src>	line=u:0	signal=u:2	prev=d:Size { width: 0.0, height: 0.0 }	new=d:Size { width: 800.0, height: 600.0 }
X	10	-		23000	500	1
S	11	-	frame	24000	-	1	file=s:<src>	line=u:0	frame_no=u:1	window_id=u:1
S	12	11	signal::flush	25000	-	1	file=s:<src>	line=u:0
E	-	12	signal::flush.counts	26000	-	1	file=s:<src>	line=u:0	n_signals=u:2	n_subscribers=u:0
X	12	-		27000	500	1
S	13	11	dialog::reconcile	28000	-	1	file=s:<src>	line=u:0
X	13	-		29000	250	1
S	14	11	grid_editor::reconcile	30000	-	1	file=s:<src>	line=u:0
X	14	-		31000	250	1
S	15	11	rebuild::pass	32000	-	1	file=s:<src>	line=u:0
X	15	-		33000	250	1
S	16	11	layout::pass	34000	-	1	file=s:<src>	line=u:0
S	17	16	layout::reconcile	35000	-	1	file=s:<src>	line=u:0	root=u:1	n_nodes=u:1
S	18	17	layout::measure_context	36000	-	1	file=s:<src>	line=u:0	id=u:1	type_name=s:SignalRoot
X	18	-		37000	250	1
X	17	-		38000	750	1
S	19	16	layout::solve	39000	-	1	file=s:<src>	line=u:0	root=u:1	root_kind=s:window	n_dirty_subtrees=u:1	solve_skipped=b:false
X	19	-		40000	250	1
S	20	16	layout::commit	41000	-	1	file=s:<src>	line=u:0	widget=u:1	type_name=s:SignalRoot	commit_cache_hit=b:false	width=f:800.0	height=f:600.0	min_width=s:None	min_height=s:None	max_width=s:None	max_height=s:None
X	20	-		42000	250	1
X	16	-		43000	2250	1
S	21	11	paint::pass	44000	-	1	file=s:<src>	line=u:0
E	-	21	paint::damage_rect	45000	-	1	file=s:<src>	line=u:0	w=f:800.0	h=f:600.0	full_repaint=u:1	rect_count=u:1
S	22	21	widget::paint	46000	-	1	file=s:<src>	line=u:0	widget=u:1	type_name=s:SignalRoot
E	-	22	signal::set	47000	-	1	file=s:<src>	line=u:0	signal=u:3	prev=d:0	new=d:1
E	-	22	widget::paint	48000	-	1	file=s:<src>	line=u:0	widget_id=u:1	glyph_count=u:0	fill_pixel_count=u:480000
X	22	-		49000	750	1
S	23	21	widget::paint_over_children	50000	-	1	file=s:<src>	line=u:0	widget=u:1	type_name=s:SignalRoot
X	23	-		51000	250	1
E	-	21	frame::complete	52000	-	1	file=s:<src>	line=u:0	non_blank_pixel_ratio=f:1.0	fill_pixel_count=u:480000	glyph_count=u:0	viewport_pixels=u:480000
X	21	-		53000	2250	1
E	-	11	accesskit::publish	54000	-	1	file=s:<src>	line=u:0	nodes=u:0	frame_no=u:1
X	11	-		55000	7750	1
E	-	-	wake::next	56000	-	0	file=s:<src>	line=u:0	reason=s:idle
S	24	-	signal::flush	57000	-	0	file=s:<src>	line=u:0
E	-	24	signal::flush.counts	58000	-	0	file=s:<src>	line=u:0	n_signals=u:0	n_subscribers=u:0
X	24	-		59000	500	0
S	25	-	frame	60000	-	1	file=s:<src>	line=u:0	frame_no=u:2	window_id=u:1
S	26	25	signal::flush	61000	-	1	file=s:<src>	line=u:0
E	-	26	signal::flush.counts	62000	-	1	file=s:<src>	line=u:0	n_signals=u:0	n_subscribers=u:0
X	26	-		63000	500	1
S	27	25	dialog::reconcile	64000	-	1	file=s:<src>	line=u:0
X	27	-		65000	250	1
S	28	25	grid_editor::reconcile	66000	-	1	file=s:<src>	line=u:0
X	28	-		67000	250	1
S	29	25	rebuild::pass	68000	-	1	file=s:<src>	line=u:0
X	29	-		69000	250	1
S	30	25	layout::pass	70000	-	1	file=s:<src>	line=u:0
S	31	30	layout::solve	71000	-	1	file=s:<src>	line=u:0	root=u:1	root_kind=s:window	n_dirty_subtrees=u:0	solve_skipped=b:true
X	31	-		72000	250	1
X	30	-		73000	750	1
S	32	25	paint::pass	74000	-	1	file=s:<src>	line=u:0
E	-	32	paint::idle_skip	75000	-	1	file=s:<src>	line=u:0	window_id=u:1
X	32	-		76000	500	1
E	-	25	accesskit::publish	77000	-	1	file=s:<src>	line=u:0	nodes=u:0	frame_no=u:2
X	25	-		78000	4500	1
E	-	-	wake::next	79000	-	0	file=s:<src>	line=u:0	reason=s:idle
S	33	-	signal::flush	80000	-	0	file=s:<src>	line=u:0
E	-	33	signal::flush.counts	81000	-	0	file=s:<src>	line=u:0	n_signals=u:0	n_subscribers=u:0
X	33	-		82000	500	0
S	34	-	frame	83000	-	1	file=s:<src>	line=u:0	frame_no=u:3	window_id=u:1
S	35	34	signal::flush	84000	-	1	file=s:<src>	line=u:0
E	-	35	signal::flush.counts	85000	-	1	file=s:<src>	line=u:0	n_signals=u:0	n_subscribers=u:0
X	35	-		86000	500	1
S	36	34	dialog::reconcile	87000	-	1	file=s:<src>	line=u:0
X	36	-		88000	250	1
S	37	34	grid_editor::reconcile	89000	-	1	file=s:<src>	line=u:0
X	37	-		90000	250	1
S	38	34	rebuild::pass	91000	-	1	file=s:<src>	line=u:0
X	38	-		92000	250	1
S	39	34	layout::pass	93000	-	1	file=s:<src>	line=u:0
S	40	39	layout::solve	94000	-	1	file=s:<src>	line=u:0	root=u:1	root_kind=s:window	n_dirty_subtrees=u:0	solve_skipped=b:true
X	40	-		95000	250	1
X	39	-		96000	750	1
S	41	34	paint::pass	97000	-	1	file=s:<src>	line=u:0
E	-	41	paint::idle_skip	98000	-	1	file=s:<src>	line=u:0	window_id=u:1
X	41	-		99000	500	1
E	-	34	accesskit::publish	100000	-	1	file=s:<src>	line=u:0	nodes=u:0	frame_no=u:3
X	34	-		101000	4500	1
E	-	-	wake::next	102000	-	0	file=s:<src>	line=u:0	reason=s:idle
E	-	-	runtime::dropped	103000	-	0	file=s:<src>	line=u:0	window_id=u:1	runtime_lifetime_frames=u:3
S	42	-	window_size::unregister	104000	-	0	file=s:<src>	line=u:0
E	-	42	signal::set	105000	-	0	file=s:<src>	line=u:0	signal=u:2	prev=d:Size { width: 800.0, height: 600.0 }	new=d:Size { width: 0.0, height: 0.0 }
X	42	-		106000	500	0
S	43	-	effect::run	107000	-	0	file=s:<src>	line=u:0	effect_id=u:5
X	43	-		108000	6958	0
E	-	-	signal::set	109000	-	0	file=s:<src>	line=u:0	signal=u:4	prev=d:None	new=d:Some(Instant { tv_sec: 93761, tv_nsec: 656902583 })
E	-	-	signal::set	110000	-	0	file=s:<src>	line=u:0	signal=u:5	prev=d:Some(Rect { origin: Point { x: 0.0, y: 0.0 }, size: Size { width: 800.0, height: 600.0 } })	new=d:None
E	-	-	runtime::dropped	111000	-	0	file=s:<src>	line=u:0	window_id=u:1	runtime_lifetime_frames=u:2
S	44	-	window_size::unregister	112000	-	0	file=s:<src>	line=u:0
E	-	44	signal::set	113000	-	0	file=s:<src>	line=u:0	signal=u:6	prev=d:Size { width: 800.0, height: 600.0 }	new=d:Size { width: 0.0, height: 0.0 }
X	44	-		114000	13167	0
