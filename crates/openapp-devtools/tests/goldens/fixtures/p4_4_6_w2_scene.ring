# openapp-devtools ring fixture v1 — one TraceRecord per line (see tests/common/ring_fixture.rs)
S	1	-	effect::run	1000	-	0	file=s:<src>	line=u:0	effect_id=u:1
X	1	-		2000	7417	0
S	2	-	effect::run	3000	-	0	file=s:<src>	line=u:0	effect_id=u:2
X	2	-		4000	1625	0
S	3	-	effect::run	5000	-	0	file=s:<src>	line=u:0	effect_id=u:3
X	3	-		6000	417	0
S	4	-	effect::run	7000	-	0	file=s:<src>	line=u:0	effect_id=u:4
X	4	-		8000	1292	0
S	5	-	widget::register_children	9000	-	0	file=s:<src>	line=u:0	type_name=s:SignalRoot
X	5	-		10000	2250	0
S	6	-	widget::register_text_model	11000	-	0	file=s:<src>	line=u:0	type_name=s:SignalRoot
X	6	-		12000	250	0
S	7	-	widget::bind_widget_id	13000	-	0	file=s:<src>	line=u:0	type_name=s:SignalRoot
X	7	-		14000	250	0
S	8	-	widget::mount	15000	-	0	file=s:<src>	line=u:0	type_name=s:SignalRoot
X	8	-		16000	1375	0
S	9	-	signal::flush	17000	-	0	file=s:<src>	line=u:0
E	-	9	signal::flush.counts	18000	-	0	file=s:<src>	line=u:0	n_signals=u:0	n_subscribers=u:0
X	9	-		19000	3250	0
E	-	-	signal::set	20000	-	1	file=s:<src>	line=u:0	signal=u:1	prev=d:Size { width: 0.0, height: 0.0 }	new=d:Size { width: 800.0, height: 600.0 }
S	10	-	window_size::sync	21000	-	1	file=s:<src>	line=u:0
E	-	10	signal::set	22000	-	1	file=s:<src>	line=u:0	signal=u:2	prev=d:Size { width: 0.0, height: 0.0 }	new=d:Size { width: 800.0, height: 600.0 }
X	10	-		23000	7459	1
S	11	-	frame	24000	-	1	file=s:<src>	line=u:0	frame_no=u:1	window_id=u:1
S	12	11	signal::flush	25000	-	1	file=s:<src>	line=u:0
E	-	12	signal::flush.counts	26000	-	1	file=s:<src>	line=u:0	n_signals=u:2	n_subscribers=u:0
X	12	-		27000	1208	1
S	13	11	dialog::reconcile	28000	-	1	file=s:<src>	line=u:0
X	13	-		29000	1375	1
S	14	11	grid_editor::reconcile	30000	-	1	file=s:<src>	line=u:0
X	14	-		31000	500	1
S	15	11	rebuild::pass	32000	-	1	file=s:<src>	line=u:0
X	15	-		33000	1250	1
S	16	11	layout::pass	34000	-	1	file=s:<src>	line=u:0
S	17	16	layout::reconcile	35000	-	1	file=s:<src>	line=u:0	root=u:1	n_nodes=u:1
S	18	17	layout::measure_context	36000	-	1	file=s:<src>	line=u:0	id=u:1	type_name=s:SignalRoot
X	18	-		37000	292	1
X	17	-		38000	10208	1
S	19	16	layout::solve	39000	-	1	file=s:<src>	line=u:0	root=u:1	root_kind=s:window	n_dirty_subtrees=u:1	solve_skipped=b:false
X	19	-		40000	4416	1
S	20	16	layout::commit	41000	-	1	file=s:<src>	line=u:0	widget=u:1	type_name=s:SignalRoot	commit_cache_hit=b:false	width=f:800.0	height=f:600.0	min_width=s:None	min_height=s:None	max_width=s:None	max_height=s:None
X	20	-		42000	2416	1
X	16	-		43000	38958	1
S	21	11	paint::pass	44000	-	1	file=s:<src>	line=u:0
E	-	21	paint::damage_rect	45000	-	1	file=s:<src>	line=u:0	w=f:800.0	h=f:600.0	full_repaint=u:1	rect_count=u:1
S	22	21	widget::paint	46000	-	1	file=s:<src>	line=u:0	widget=u:1	type_name=s:SignalRoot
E	-	22	signal::set	47000	-	1	file=s:<src>	line=u:0	signal=u:3	prev=d:0	new=d:1
E	-	22	widget::paint	48000	-	1	file=s:<src>	line=u:0	widget_id=u:1	glyph_count=u:0	fill_pixel_count=u:480000
X	22	-		49000	37000	1
S	23	21	widget::paint_over_children	50000	-	1	file=s:<src>	line=u:0	widget=u:1	type_name=s:SignalRoot
X	23	-		51000	417	1
E	-	21	frame::complete	52000	-	1	file=s:<src>	line=u:0	non_blank_pixel_ratio=f:1.0	fill_pixel_count=u:480000	glyph_count=u:0	viewport_pixels=u:480000
X	21	-		53000	81750	1
E	-	11	accesskit::publish	54000	-	1	file=s:<src>	line=u:0	nodes=u:0	frame_no=u:1
X	11	-		55000	136125	1
E	-	-	wake::next	56000	-	0	file=s:<src>	line=u:0	reason=s:idle
S	24	-	signal::flush	57000	-	0	file=s:<src>	line=u:0
E	-	24	signal::flush.counts	58000	-	0	file=s:<src>	line=u:0	n_signals=u:0	n_subscribers=u:0
X	24	-		59000	625	0
S	25	-	frame	60000	-	1	file=s:<src>	line=u:0	frame_no=u:2	window_id=u:1
S	26	25	signal::flush	61000	-	1	file=s:<src>	line=u:0
E	-	26	signal::flush.counts	62000	-	1	file=s:<src>	line=u:0	n_signals=u:0	n_subscribers=u:0
X	26	-		63000	458	1
S	27	25	dialog::reconcile	64000	-	1	file=s:<src>	line=u:0
X	27	-		65000	250	1
S	28	25	grid_editor::reconcile	66000	-	1	file=s:<src>	line=u:0
X	28	-		67000	250	1
S	29	25	rebuild::pass	68000	-	1	file=s:<src>	line=u:0
X	29	-		69000	250	1
S	30	25	layout::pass	70000	-	1	file=s:<src>	line=u:0
S	31	30	layout::solve	71000	-	1	file=s:<src>	line=u:0	root=u:1	root_kind=s:window	n_dirty_subtrees=u:0	solve_skipped=b:true
X	31	-		72000	333	1
X	30	-		73000	3458	1
S	32	25	paint::pass	74000	-	1	file=s:<src>	line=u:0
E	-	32	paint::idle_skip	75000	-	1	file=s:<src>	line=u:0	window_id=u:1
X	32	-		76000	6542	1
E	-	25	accesskit::publish	77000	-	1	file=s:<src>	line=u:0	nodes=u:0	frame_no=u:2
X	25	-		78000	12625	1
E	-	-	wake::next	79000	-	0	file=s:<src>	line=u:0	reason=s:idle
S	33	-	effect::run	80000	-	0	file=s:<src>	line=u:0	effect_id=u:5
X	33	-		81000	625	0
S	34	-	effect::run	82000	-	0	file=s:<src>	line=u:0	effect_id=u:6
X	34	-		83000	333	0
S	35	-	effect::run	84000	-	0	file=s:<src>	line=u:0	effect_id=u:7
X	35	-		85000	250	0
S	36	-	effect::run	86000	-	0	file=s:<src>	line=u:0	effect_id=u:8
X	36	-		87000	417	0
S	37	-	widget::register_children	88000	-	0	file=s:<src>	line=u:0	type_name=s:RepaintChainPaneWidget
X	37	-		89000	583	0
S	38	-	widget::register_text_model	90000	-	0	file=s:<src>	line=u:0	type_name=s:RepaintChainPaneWidget
X	38	-		91000	250	0
S	39	-	widget::bind_widget_id	92000	-	0	file=s:<src>	line=u:0	type_name=s:RepaintChainPaneWidget
X	39	-		93000	250	0
S	40	-	widget::mount	94000	-	0	file=s:<src>	line=u:0	type_name=s:RepaintChainPaneWidget
X	40	-		95000	625	0
S	41	-	signal::flush	96000	-	0	file=s:<src>	line=u:0
E	-	41	signal::flush.counts	97000	-	0	file=s:<src>	line=u:0	n_signals=u:0	n_subscribers=u:0
X	41	-		98000	667	0
E	-	-	signal::set	99000	-	1	file=s:<src>	line=u:0	signal=u:4	prev=d:Size { width: 0.0, height: 0.0 }	new=d:Size { width: 800.0, height: 600.0 }
S	42	-	window_size::sync	100000	-	1	file=s:<src>	line=u:0
E	-	42	signal::set	101000	-	1	file=s:<src>	line=u:0	signal=u:5	prev=d:Size { width: 0.0, height: 0.0 }	new=d:Size { width: 800.0, height: 600.0 }
X	42	-		102000	5417	1
S	43	-	frame	103000	-	1	file=s:<src>	line=u:0	frame_no=u:1	window_id=u:1
S	44	43	signal::flush	104000	-	1	file=s:<src>	line=u:0
E	-	44	signal::flush.counts	105000	-	1	file=s:<src>	line=u:0	n_signals=u:2	n_subscribers=u:0
X	44	-		106000	792	1
S	45	43	dialog::reconcile	107000	-	1	file=s:<src>	line=u:0
X	45	-		108000	208	1
S	46	43	grid_editor::reconcile	109000	-	1	file=s:<src>	line=u:0
X	46	-		110000	208	1
S	47	43	rebuild::pass	111000	-	1	file=s:<src>	line=u:0
X	47	-		112000	208	1
S	48	43	layout::pass	113000	-	1	file=s:<src>	line=u:0
S	49	48	layout::reconcile	114000	-	1	file=s:<src>	line=u:0	root=u:1	n_nodes=u:1
S	50	49	layout::measure_context	115000	-	1	file=s:<src>	line=u:0	id=u:1	type_name=s:RepaintChainPaneWidget
X	50	-		116000	292	1
X	49	-		117000	3792	1
S	51	48	layout::solve	118000	-	1	file=s:<src>	line=u:0	root=u:1	root_kind=s:window	n_dirty_subtrees=u:1	solve_skipped=b:false
X	51	-		119000	1666	1
S	52	48	layout::commit	120000	-	1	file=s:<src>	line=u:0	widget=u:1	type_name=s:RepaintChainPaneWidget	commit_cache_hit=b:false	width=f:800.0	height=f:600.0	min_width=s:None	min_height=s:None	max_width=s:None	max_height=s:None
X	52	-		121000	833	1
X	48	-		122000	11458	1
S	53	43	paint::pass	123000	-	1	file=s:<src>	line=u:0
E	-	53	paint::damage_rect	124000	-	1	file=s:<src>	line=u:0	w=f:800.0	h=f:600.0	full_repaint=u:1	rect_count=u:1
S	54	53	widget::paint	125000	-	1	file=s:<src>	line=u:0	widget=u:1	type_name=s:RepaintChainPaneWidget
E	-	54	widget::paint	126000	-	1	file=s:<src>	line=u:0	widget_id=u:1	glyph_count=u:294	fill_pixel_count=u:550880
X	54	-		127000	2196042	1
S	55	53	widget::paint_over_children	128000	-	1	file=s:<src>	line=u:0	widget=u:1	type_name=s:RepaintChainPaneWidget
X	55	-		129000	458	1
E	-	53	frame::complete	130000	-	1	file=s:<src>	line=u:0	non_blank_pixel_ratio=f:1.0	fill_pixel_count=u:550880	glyph_count=u:294	viewport_pixels=u:480000
X	53	-		131000	2234709	1
E	-	43	accesskit::publish	132000	-	1	file=s:<src>	line=u:0	nodes=u:0	frame_no=u:1
X	43	-		133000	2249666	1
E	-	-	wake::next	134000	-	0	file=s:<src>	line=u:0	reason=s:idle
