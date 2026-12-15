# openapp-devtools ring fixture v1 — one TraceRecord per line (see tests/common/ring_fixture.rs)
S	1	-	effect::run	1000	-	0	file=s:<src>	line=u:0	effect_id=u:1
X	1	-		2000	8500	0
S	2	-	effect::run	3000	-	0	file=s:<src>	line=u:0	effect_id=u:2
X	2	-		4000	1417	0
S	3	-	effect::run	5000	-	0	file=s:<src>	line=u:0	effect_id=u:3
X	3	-		6000	334	0
S	4	-	effect::run	7000	-	0	file=s:<src>	line=u:0	effect_id=u:4
X	4	-		8000	1459	0
S	5	-	widget::register_children	9000	-	0	file=s:<src>	line=u:0	type_name=s:HitRoot
X	5	-		10000	2500	0
S	6	-	widget::register_text_model	11000	-	0	file=s:<src>	line=u:0	type_name=s:HitRoot
X	6	-		12000	250	0
S	7	-	widget::bind_widget_id	13000	-	0	file=s:<src>	line=u:0	type_name=s:HitRoot
X	7	-		14000	208	0
S	8	-	widget::mount	15000	-	0	file=s:<src>	line=u:0	type_name=s:HitRoot
X	8	-		16000	1500	0
S	9	-	signal::flush	17000	-	0	file=s:<src>	line=u:0
E	-	9	signal::flush.counts	18000	-	0	file=s:<src>	line=u:0	n_signals=u:0	n_subscribers=u:0
X	9	-		19000	3708	0
E	-	-	signal::set	20000	-	1	file=s:<src>	line=u:0	signal=u:1	prev=d:Size { width: 0.0, height: 0.0 }	new=d:Size { width: 800.0, height: 600.0 }
S	10	-	window_size::sync	21000	-	1	file=s:<src>	line=u:0
E	-	10	signal::set	22000	-	1	file=s:<src>	line=u:0	signal=u:2	prev=d:Size { width: 0.0, height: 0.0 }	new=d:Size { width: 800.0, height: 600.0 }
X	10	-		23000	7083	1
S	11	-	frame	24000	-	1	file=s:<src>	line=u:0	frame_no=u:1	window_id=u:1
S	12	11	signal::flush	25000	-	1	file=s:<src>	line=u:0
E	-	12	signal::flush.counts	26000	-	1	file=s:<src>	line=u:0	n_signals=u:2	n_subscribers=u:0
X	12	-		27000	1125	1
S	13	11	dialog::reconcile	28000	-	1	file=s:<src>	line=u:0
X	13	-		29000	1292	1
S	14	11	grid_editor::reconcile	30000	-	1	file=s:<src>	line=u:0
X	14	-		31000	459	1
S	15	11	rebuild::pass	32000	-	1	file=s:<src>	line=u:0
X	15	-		33000	1334	1
S	16	11	layout::pass	34000	-	1	file=s:<src>	line=u:0
S	17	16	layout::reconcile	35000	-	1	file=s:<src>	line=u:0	root=u:1	n_nodes=u:1
S	18	17	layout::measure_context	36000	-	1	file=s:<src>	line=u:0	id=u:1	type_name=s:HitRoot
X	18	-		37000	375	1
X	17	-		38000	9500	1
S	19	16	layout::solve	39000	-	1	file=s:<src>	line=u:0	root=u:1	root_kind=s:window	n_dirty_subtrees=u:1	solve_skipped=b:false
X	19	-		40000	4542	1
S	20	16	layout::commit	41000	-	1	file=s:<src>	line=u:0	widget=u:1	type_name=s:HitRoot	commit_cache_hit=b:false	width=f:800.0	height=f:600.0	min_width=s:None	min_height=s:None	max_width=s:None	max_height=s:None
X	20	-		42000	2292	1
X	16	-		43000	38125	1
S	21	11	paint::pass	44000	-	1	file=s:<src>	line=u:0
E	-	21	paint::damage_rect	45000	-	1	file=s:<src>	line=u:0	w=f:800.0	h=f:600.0	full_repaint=u:1	rect_count=u:1
S	22	21	widget::paint	46000	-	1	file=s:<src>	line=u:0	widget=u:1	type_name=s:HitRoot
E	-	22	widget::paint	47000	-	1	file=s:<src>	line=u:0	widget_id=u:1	glyph_count=u:0	fill_pixel_count=u:480000
X	22	-		48000	30458	1
S	23	21	widget::paint_over_children	49000	-	1	file=s:<src>	line=u:0	widget=u:1	type_name=s:HitRoot
X	23	-		50000	292	1
E	-	21	frame::complete	51000	-	1	file=s:<src>	line=u:0	non_blank_pixel_ratio=f:1.0	fill_pixel_count=u:480000	glyph_count=u:0	viewport_pixels=u:480000
X	21	-		52000	74709	1
E	-	11	accesskit::publish	53000	-	1	file=s:<src>	line=u:0	nodes=u:0	frame_no=u:1
X	11	-		54000	128583	1
E	-	-	wake::next	55000	-	0	file=s:<src>	line=u:0	reason=s:idle
S	24	-	frame	56000	-	1	file=s:<src>	line=u:0	frame_no=u:2	window_id=u:1
E	-	24	runtime::dispatch_event	57000	-	1	file=s:<src>	line=u:0	window_id=u:1	event_kind=s:mouse_down
E	-	24	runtime::mark_paint_dirty	58000	-	1	file=s:<src>	line=u:0	widget=u:1
S	25	24	event::dispatch	59000	-	1	file=s:<src>	line=u:0	target=u:1	kind=s:mouse_down	pos_x=f:400.0	pos_y=f:300.0
S	26	25	event::dispatch::capture	60000	-	1	file=s:<src>	line=u:0
X	26	-		61000	292	1
S	27	25	event::dispatch::target	62000	-	1	file=s:<src>	line=u:0
S	28	27	widget::handle	63000	-	1	file=s:<src>	line=u:0	widget=u:1	type_name=s:HitRoot	phase=s:target
E	-	28	widget::handle.result	64000	-	1	file=s:<src>	line=u:0	result=s:Handled
X	28	-		65000	792	1
X	27	-		66000	1125	1
E	-	25	event::dispatch.handled_by	67000	-	1	file=s:<src>	line=u:0	handled_by=u:28
X	25	-		68000	3667	1
S	29	24	signal::flush	69000	-	1	file=s:<src>	line=u:0
E	-	29	signal::flush.counts	70000	-	1	file=s:<src>	line=u:0	n_signals=u:0	n_subscribers=u:0
X	29	-		71000	750	1
S	30	24	dialog::reconcile	72000	-	1	file=s:<src>	line=u:0
X	30	-		73000	250	1
S	31	24	grid_editor::reconcile	74000	-	1	file=s:<src>	line=u:0
X	31	-		75000	250	1
S	32	24	rebuild::pass	76000	-	1	file=s:<src>	line=u:0
X	32	-		77000	250	1
S	33	24	layout::pass	78000	-	1	file=s:<src>	line=u:0
S	34	33	layout::solve	79000	-	1	file=s:<src>	line=u:0	root=u:1	root_kind=s:window	n_dirty_subtrees=u:0	solve_skipped=b:true
X	34	-		80000	334	1
X	33	-		81000	2958	1
S	35	24	paint::pass	82000	-	1	file=s:<src>	line=u:0
E	-	35	paint::damage_rect	83000	-	1	file=s:<src>	line=u:0	w=f:800.0	h=f:600.0	full_repaint=u:1	rect_count=u:1
S	36	35	widget::paint	84000	-	1	file=s:<src>	line=u:0	widget=u:1	type_name=s:HitRoot
E	-	36	widget::paint	85000	-	1	file=s:<src>	line=u:0	widget_id=u:1	glyph_count=u:0	fill_pixel_count=u:480000
X	36	-		86000	27042	1
S	37	35	widget::paint_over_children	87000	-	1	file=s:<src>	line=u:0	widget=u:1	type_name=s:HitRoot
X	37	-		88000	292	1
E	-	35	frame::complete	89000	-	1	file=s:<src>	line=u:0	non_blank_pixel_ratio=f:1.0	fill_pixel_count=u:480000	glyph_count=u:0	viewport_pixels=u:480000
X	35	-		90000	359250	1
E	-	24	accesskit::publish	91000	-	1	file=s:<src>	line=u:0	nodes=u:0	frame_no=u:2
X	24	-		92000	378875	1
E	-	-	wake::next	93000	-	0	file=s:<src>	line=u:0	reason=s:idle
S	38	-	effect::run	94000	-	0	file=s:<src>	line=u:0	effect_id=u:5
X	38	-		95000	416	0
S	39	-	effect::run	96000	-	0	file=s:<src>	line=u:0	effect_id=u:6
X	39	-		97000	542	0
S	40	-	effect::run	98000	-	0	file=s:<src>	line=u:0	effect_id=u:7
X	40	-		99000	250	0
S	41	-	effect::run	100000	-	0	file=s:<src>	line=u:0	effect_id=u:8
X	41	-		101000	375	0
S	42	-	widget::register_children	102000	-	0	file=s:<src>	line=u:0	type_name=s:HitTestReplayPaneWidget
X	42	-		103000	500	0
S	43	-	widget::register_text_model	104000	-	0	file=s:<src>	line=u:0	type_name=s:HitTestReplayPaneWidget
X	43	-		105000	375	0
S	44	-	widget::bind_widget_id	106000	-	0	file=s:<src>	line=u:0	type_name=s:HitTestReplayPaneWidget
X	44	-		107000	250	0
S	45	-	widget::mount	108000	-	0	file=s:<src>	line=u:0	type_name=s:HitTestReplayPaneWidget
X	45	-		109000	625	0
S	46	-	signal::flush	110000	-	0	file=s:<src>	line=u:0
E	-	46	signal::flush.counts	111000	-	0	file=s:<src>	line=u:0	n_signals=u:0	n_subscribers=u:0
X	46	-		112000	625	0
E	-	-	signal::set	113000	-	1	file=s:<src>	line=u:0	signal=u:3	prev=d:Size { width: 0.0, height: 0.0 }	new=d:Size { width: 800.0, height: 600.0 }
S	47	-	window_size::sync	114000	-	1	file=s:<src>	line=u:0
E	-	47	signal::set	115000	-	1	file=s:<src>	line=u:0	signal=u:4	prev=d:Size { width: 0.0, height: 0.0 }	new=d:Size { width: 800.0, height: 600.0 }
X	47	-		116000	4666	1
S	48	-	frame	117000	-	1	file=s:<src>	line=u:0	frame_no=u:1	window_id=u:1
S	49	48	signal::flush	118000	-	1	file=s:<src>	line=u:0
E	-	49	signal::flush.counts	119000	-	1	file=s:<src>	line=u:0	n_signals=u:2	n_subscribers=u:0
X	49	-		120000	750	1
S	50	48	dialog::reconcile	121000	-	1	file=s:<src>	line=u:0
X	50	-		122000	208	1
S	51	48	grid_editor::reconcile	123000	-	1	file=s:<src>	line=u:0
X	51	-		124000	208	1
S	52	48	rebuild::pass	125000	-	1	file=s:<src>	line=u:0
X	52	-		126000	208	1
S	53	48	layout::pass	127000	-	1	file=s:<src>	line=u:0
S	54	53	layout::reconcile	128000	-	1	file=s:<src>	line=u:0	root=u:1	n_nodes=u:1
S	55	54	layout::measure_context	129000	-	1	file=s:<src>	line=u:0	id=u:1	type_name=s:HitTestReplayPaneWidget
X	55	-		130000	250	1
X	54	-		131000	3750	1
S	56	53	layout::solve	132000	-	1	file=s:<src>	line=u:0	root=u:1	root_kind=s:window	n_dirty_subtrees=u:1	solve_skipped=b:false
X	56	-		133000	1625	1
S	57	53	layout::commit	134000	-	1	file=s:<src>	line=u:0	widget=u:1	type_name=s:HitTestReplayPaneWidget	commit_cache_hit=b:false	width=f:800.0	height=f:600.0	min_width=s:None	min_height=s:None	max_width=s:None	max_height=s:None
X	57	-		135000	875	1
X	53	-		136000	11542	1
S	58	48	paint::pass	137000	-	1	file=s:<src>	line=u:0
E	-	58	paint::damage_rect	138000	-	1	file=s:<src>	line=u:0	w=f:800.0	h=f:600.0	full_repaint=u:1	rect_count=u:1
S	59	58	widget::paint	139000	-	1	file=s:<src>	line=u:0	widget=u:1	type_name=s:HitTestReplayPaneWidget
E	-	59	widget::paint	140000	-	1	file=s:<src>	line=u:0	widget_id=u:1	glyph_count=u:119	fill_pixel_count=u:499570
X	59	-		141000	1904708	1
S	60	58	widget::paint_over_children	142000	-	1	file=s:<src>	line=u:0	widget=u:1	type_name=s:HitTestReplayPaneWidget
X	60	-		143000	458	1
E	-	58	frame::complete	144000	-	1	file=s:<src>	line=u:0	non_blank_pixel_ratio=f:1.0	fill_pixel_count=u:499570	glyph_count=u:119	viewport_pixels=u:480000
X	58	-		145000	1940875	1
E	-	48	accesskit::publish	146000	-	1	file=s:<src>	line=u:0	nodes=u:0	frame_no=u:1
X	48	-		147000	1955500	1
E	-	-	wake::next	148000	-	0	file=s:<src>	line=u:0	reason=s:idle
