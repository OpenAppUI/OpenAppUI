# openapp-devtools ring fixture v1 — one TraceRecord per line (see tests/common/ring_fixture.rs)
S	1	-	effect::run	1000	-	0	file=s:<src>	line=u:0	effect_id=u:1
X	1	-		2000	9542	0
S	2	-	effect::run	3000	-	0	file=s:<src>	line=u:0	effect_id=u:2
X	2	-		4000	1500	0
S	3	-	effect::run	5000	-	0	file=s:<src>	line=u:0	effect_id=u:3
X	3	-		6000	625	0
S	4	-	effect::run	7000	-	0	file=s:<src>	line=u:0	effect_id=u:4
X	4	-		8000	1417	0
S	5	-	widget::register_children	9000	-	0	file=s:<src>	line=u:0	type_name=s:SignalRoot
X	5	-		10000	2209	0
S	6	-	widget::register_text_model	11000	-	0	file=s:<src>	line=u:0	type_name=s:SignalRoot
X	6	-		12000	209	0
S	7	-	widget::bind_widget_id	13000	-	0	file=s:<src>	line=u:0	type_name=s:SignalRoot
X	7	-		14000	208	0
S	8	-	widget::mount	15000	-	0	file=s:<src>	line=u:0	type_name=s:SignalRoot
X	8	-		16000	2084	0
S	9	-	signal::flush	17000	-	0	file=s:<src>	line=u:0
E	-	9	signal::flush.counts	18000	-	0	file=s:<src>	line=u:0	n_signals=u:0	n_subscribers=u:0
X	9	-		19000	3750	0
E	-	-	signal::set	20000	-	1	file=s:<src>	line=u:0	signal=u:1	prev=d:Size { width: 0.0, height: 0.0 }	new=d:Size { width: 800.0, height: 600.0 }
S	10	-	window_size::sync	21000	-	1	file=s:<src>	line=u:0
E	-	10	signal::set	22000	-	1	file=s:<src>	line=u:0	signal=u:2	prev=d:Size { width: 0.0, height: 0.0 }	new=d:Size { width: 800.0, height: 600.0 }
X	10	-		23000	6958	1
S	11	-	frame	24000	-	1	file=s:<src>	line=u:0	frame_no=u:1	window_id=u:1
S	12	11	signal::flush	25000	-	1	file=s:<src>	line=u:0
E	-	12	signal::flush.counts	26000	-	1	file=s:<src>	line=u:0	n_signals=u:2	n_subscribers=u:0
X	12	-		27000	1459	1
S	13	11	dialog::reconcile	28000	-	1	file=s:<src>	line=u:0
X	13	-		29000	1709	1
S	14	11	grid_editor::reconcile	30000	-	1	file=s:<src>	line=u:0
X	14	-		31000	708	1
S	15	11	rebuild::pass	32000	-	1	file=s:<src>	line=u:0
X	15	-		33000	1416	1
S	16	11	layout::pass	34000	-	1	file=s:<src>	line=u:0
S	17	16	layout::reconcile	35000	-	1	file=s:<src>	line=u:0	root=u:1	n_nodes=u:1
S	18	17	layout::measure_context	36000	-	1	file=s:<src>	line=u:0	id=u:1	type_name=s:SignalRoot
X	18	-		37000	333	1
X	17	-		38000	12750	1
S	19	16	layout::solve	39000	-	1	file=s:<src>	line=u:0	root=u:1	root_kind=s:window	n_dirty_subtrees=u:1	solve_skipped=b:false
X	19	-		40000	7750	1
S	20	16	layout::commit	41000	-	1	file=s:<src>	line=u:0	widget=u:1	type_name=s:SignalRoot	commit_cache_hit=b:false	width=f:800.0	height=f:600.0	min_width=s:None	min_height=s:None	max_width=s:None	max_height=s:None
X	20	-		42000	2416	1
X	16	-		43000	50333	1
S	21	11	paint::pass	44000	-	1	file=s:<src>	line=u:0
E	-	21	paint::damage_rect	45000	-	1	file=s:<src>	line=u:0	w=f:800.0	h=f:600.0	full_repaint=u:1	rect_count=u:1
S	22	21	widget::paint	46000	-	1	file=s:<src>	line=u:0	widget=u:1	type_name=s:SignalRoot
E	-	22	signal::set	47000	-	1	file=s:<src>	line=u:0	signal=u:3	prev=d:0	new=d:1
E	-	22	widget::paint	48000	-	1	file=s:<src>	line=u:0	widget_id=u:1	glyph_count=u:0	fill_pixel_count=u:480000
X	22	-		49000	37416	1
S	23	21	widget::paint_over_children	50000	-	1	file=s:<src>	line=u:0	widget=u:1	type_name=s:SignalRoot
X	23	-		51000	250	1
E	-	21	frame::complete	52000	-	1	file=s:<src>	line=u:0	non_blank_pixel_ratio=f:1.0	fill_pixel_count=u:480000	glyph_count=u:0	viewport_pixels=u:480000
X	21	-		53000	86917	1
E	-	11	accesskit::publish	54000	-	1	file=s:<src>	line=u:0	nodes=u:0	frame_no=u:1
X	11	-		55000	155417	1
E	-	-	wake::next	56000	-	0	file=s:<src>	line=u:0	reason=s:idle
S	24	-	signal::flush	57000	-	0	file=s:<src>	line=u:0
E	-	24	signal::flush.counts	58000	-	0	file=s:<src>	line=u:0	n_signals=u:0	n_subscribers=u:0
X	24	-		59000	708	0
S	25	-	frame	60000	-	1	file=s:<src>	line=u:0	frame_no=u:2	window_id=u:1
S	26	25	signal::flush	61000	-	1	file=s:<src>	line=u:0
E	-	26	signal::flush.counts	62000	-	1	file=s:<src>	line=u:0	n_signals=u:0	n_subscribers=u:0
X	26	-		63000	417	1
S	27	25	dialog::reconcile	64000	-	1	file=s:<src>	line=u:0
X	27	-		65000	250	1
S	28	25	grid_editor::reconcile	66000	-	1	file=s:<src>	line=u:0
X	28	-		67000	250	1
S	29	25	rebuild::pass	68000	-	1	file=s:<src>	line=u:0
X	29	-		69000	209	1
S	30	25	layout::pass	70000	-	1	file=s:<src>	line=u:0
S	31	30	layout::solve	71000	-	1	file=s:<src>	line=u:0	root=u:1	root_kind=s:window	n_dirty_subtrees=u:0	solve_skipped=b:true
X	31	-		72000	334	1
X	30	-		73000	3583	1
S	32	25	paint::pass	74000	-	1	file=s:<src>	line=u:0
E	-	32	paint::damage_rect	75000	-	1	file=s:<src>	line=u:0	w=f:800.0	h=f:600.0	full_repaint=u:1	rect_count=u:1
S	33	32	widget::paint	76000	-	1	file=s:<src>	line=u:0	widget=u:1	type_name=s:SignalRoot
E	-	33	signal::set	77000	-	1	file=s:<src>	line=u:0	signal=u:3	prev=d:1	new=d:2
E	-	33	widget::paint	78000	-	1	file=s:<src>	line=u:0	widget_id=u:1	glyph_count=u:0	fill_pixel_count=u:480000
X	33	-		79000	30291	1
S	34	32	widget::paint_over_children	80000	-	1	file=s:<src>	line=u:0	widget=u:1	type_name=s:SignalRoot
X	34	-		81000	250	1
E	-	32	frame::complete	82000	-	1	file=s:<src>	line=u:0	non_blank_pixel_ratio=f:1.0	fill_pixel_count=u:480000	glyph_count=u:0	viewport_pixels=u:480000
X	32	-		83000	65000	1
E	-	25	accesskit::publish	84000	-	1	file=s:<src>	line=u:0	nodes=u:0	frame_no=u:2
X	25	-		85000	71166	1
E	-	-	wake::next	86000	-	0	file=s:<src>	line=u:0	reason=s:idle
S	35	-	effect::run	87000	-	0	file=s:<src>	line=u:0	effect_id=u:5
X	35	-		88000	625	0
S	36	-	effect::run	89000	-	0	file=s:<src>	line=u:0	effect_id=u:6
X	36	-		90000	292	0
S	37	-	effect::run	91000	-	0	file=s:<src>	line=u:0	effect_id=u:7
X	37	-		92000	375	0
S	38	-	effect::run	93000	-	0	file=s:<src>	line=u:0	effect_id=u:8
X	38	-		94000	458	0
S	39	-	widget::register_children	95000	-	0	file=s:<src>	line=u:0	type_name=s:DirtyDiffPaneWidget
X	39	-		96000	500	0
S	40	-	widget::register_text_model	97000	-	0	file=s:<src>	line=u:0	type_name=s:DirtyDiffPaneWidget
X	40	-		98000	375	0
S	41	-	widget::bind_widget_id	99000	-	0	file=s:<src>	line=u:0	type_name=s:DirtyDiffPaneWidget
X	41	-		100000	250	0
S	42	-	widget::mount	101000	-	0	file=s:<src>	line=u:0	type_name=s:DirtyDiffPaneWidget
X	42	-		102000	542	0
S	43	-	signal::flush	103000	-	0	file=s:<src>	line=u:0
E	-	43	signal::flush.counts	104000	-	0	file=s:<src>	line=u:0	n_signals=u:0	n_subscribers=u:0
X	43	-		105000	750	0
E	-	-	signal::set	106000	-	1	file=s:<src>	line=u:0	signal=u:4	prev=d:Size { width: 0.0, height: 0.0 }	new=d:Size { width: 800.0, height: 600.0 }
S	44	-	window_size::sync	107000	-	1	file=s:<src>	line=u:0
E	-	44	signal::set	108000	-	1	file=s:<src>	line=u:0	signal=u:5	prev=d:Size { width: 0.0, height: 0.0 }	new=d:Size { width: 800.0, height: 600.0 }
X	44	-		109000	4458	1
S	45	-	frame	110000	-	1	file=s:<src>	line=u:0	frame_no=u:1	window_id=u:1
S	46	45	signal::flush	111000	-	1	file=s:<src>	line=u:0
E	-	46	signal::flush.counts	112000	-	1	file=s:<src>	line=u:0	n_signals=u:2	n_subscribers=u:0
X	46	-		113000	709	1
S	47	45	dialog::reconcile	114000	-	1	file=s:<src>	line=u:0
X	47	-		115000	208	1
S	48	45	grid_editor::reconcile	116000	-	1	file=s:<src>	line=u:0
X	48	-		117000	208	1
S	49	45	rebuild::pass	118000	-	1	file=s:<src>	line=u:0
X	49	-		119000	250	1
S	50	45	layout::pass	120000	-	1	file=s:<src>	line=u:0
S	51	50	layout::reconcile	121000	-	1	file=s:<src>	line=u:0	root=u:1	n_nodes=u:1
S	52	51	layout::measure_context	122000	-	1	file=s:<src>	line=u:0	id=u:1	type_name=s:DirtyDiffPaneWidget
X	52	-		123000	375	1
X	51	-		124000	5542	1
S	53	50	layout::solve	125000	-	1	file=s:<src>	line=u:0	root=u:1	root_kind=s:window	n_dirty_subtrees=u:1	solve_skipped=b:false
X	53	-		126000	2084	1
S	54	50	layout::commit	127000	-	1	file=s:<src>	line=u:0	widget=u:1	type_name=s:DirtyDiffPaneWidget	commit_cache_hit=b:false	width=f:800.0	height=f:600.0	min_width=s:None	min_height=s:None	max_width=s:None	max_height=s:None
X	54	-		128000	1042	1
X	50	-		129000	15625	1
S	55	45	paint::pass	130000	-	1	file=s:<src>	line=u:0
E	-	55	paint::damage_rect	131000	-	1	file=s:<src>	line=u:0	w=f:800.0	h=f:600.0	full_repaint=u:1	rect_count=u:1
S	56	55	widget::paint	132000	-	1	file=s:<src>	line=u:0	widget=u:1	type_name=s:DirtyDiffPaneWidget
E	-	56	widget::paint	133000	-	1	file=s:<src>	line=u:0	widget_id=u:1	glyph_count=u:146	fill_pixel_count=u:511574
X	56	-		134000	1939208	1
S	57	55	widget::paint_over_children	135000	-	1	file=s:<src>	line=u:0	widget=u:1	type_name=s:DirtyDiffPaneWidget
X	57	-		136000	667	1
E	-	55	frame::complete	137000	-	1	file=s:<src>	line=u:0	non_blank_pixel_ratio=f:1.0	fill_pixel_count=u:511574	glyph_count=u:146	viewport_pixels=u:480000
X	55	-		138000	1977583	1
E	-	45	accesskit::publish	139000	-	1	file=s:<src>	line=u:0	nodes=u:0	frame_no=u:1
X	45	-		140000	1996667	1
E	-	-	wake::next	141000	-	0	file=s:<src>	line=u:0	reason=s:idle
