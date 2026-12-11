# openapp-devtools ring fixture v1 — one TraceRecord per line (see tests/common/ring_fixture.rs)
S	1	-	effect::run	1000	-	0	file=s:<src>	line=u:0	effect_id=u:1
X	1	-		2000	9292	0
S	2	-	effect::run	3000	-	0	file=s:<src>	line=u:0	effect_id=u:2
X	2	-		4000	2667	0
S	3	-	effect::run	5000	-	0	file=s:<src>	line=u:0	effect_id=u:3
X	3	-		6000	667	0
S	4	-	effect::run	7000	-	0	file=s:<src>	line=u:0	effect_id=u:4
X	4	-		8000	1500	0
S	5	-	widget::register_children	9000	-	0	file=s:<src>	line=u:0	type_name=s:SignalRoot
X	5	-		10000	2375	0
S	6	-	widget::register_text_model	11000	-	0	file=s:<src>	line=u:0	type_name=s:SignalRoot
X	6	-		12000	417	0
S	7	-	widget::bind_widget_id	13000	-	0	file=s:<src>	line=u:0	type_name=s:SignalRoot
X	7	-		14000	1167	0
S	8	-	widget::mount	15000	-	0	file=s:<src>	line=u:0	type_name=s:SignalRoot
X	8	-		16000	2500	0
S	9	-	signal::flush	17000	-	0	file=s:<src>	line=u:0
E	-	9	signal::flush.counts	18000	-	0	file=s:<src>	line=u:0	n_signals=u:0	n_subscribers=u:0
X	9	-		19000	3959	0
E	-	-	signal::set	20000	-	1	file=s:<src>	line=u:0	signal=u:1	prev=d:Size { width: 0.0, height: 0.0 }	new=d:Size { width: 800.0, height: 600.0 }
S	10	-	window_size::sync	21000	-	1	file=s:<src>	line=u:0
E	-	10	signal::set	22000	-	1	file=s:<src>	line=u:0	signal=u:2	prev=d:Size { width: 0.0, height: 0.0 }	new=d:Size { width: 800.0, height: 600.0 }
X	10	-		23000	7333	1
S	11	-	frame	24000	-	1	file=s:<src>	line=u:0	frame_no=u:1	window_id=u:1
S	12	11	signal::flush	25000	-	1	file=s:<src>	line=u:0
E	-	12	signal::flush.counts	26000	-	1	file=s:<src>	line=u:0	n_signals=u:2	n_subscribers=u:0
X	12	-		27000	1542	1
S	13	11	dialog::reconcile	28000	-	1	file=s:<src>	line=u:0
X	13	-		29000	1500	1
S	14	11	grid_editor::reconcile	30000	-	1	file=s:<src>	line=u:0
X	14	-		31000	458	1
S	15	11	rebuild::pass	32000	-	1	file=s:<src>	line=u:0
X	15	-		33000	1500	1
S	16	11	layout::pass	34000	-	1	file=s:<src>	line=u:0
S	17	16	layout::reconcile	35000	-	1	file=s:<src>	line=u:0	root=u:1	n_nodes=u:1
S	18	17	layout::measure_context	36000	-	1	file=s:<src>	line=u:0	id=u:1	type_name=s:SignalRoot
X	18	-		37000	334	1
X	17	-		38000	11334	1
S	19	16	layout::solve	39000	-	1	file=s:<src>	line=u:0	root=u:1	root_kind=s:window	n_dirty_subtrees=u:1	solve_skipped=b:false
X	19	-		40000	4833	1
S	20	16	layout::commit	41000	-	1	file=s:<src>	line=u:0	widget=u:1	type_name=s:SignalRoot	commit_cache_hit=b:false	width=f:800.0	height=f:600.0	min_width=s:None	min_height=s:None	max_width=s:None	max_height=s:None
X	20	-		42000	2250	1
X	16	-		43000	43208	1
S	21	11	paint::pass	44000	-	1	file=s:<src>	line=u:0
E	-	21	paint::damage_rect	45000	-	1	file=s:<src>	line=u:0	w=f:800.0	h=f:600.0	full_repaint=u:1	rect_count=u:1
S	22	21	widget::paint	46000	-	1	file=s:<src>	line=u:0	widget=u:1	type_name=s:SignalRoot
E	-	22	signal::set	47000	-	1	file=s:<src>	line=u:0	signal=u:3	prev=d:0	new=d:1
E	-	22	widget::paint	48000	-	1	file=s:<src>	line=u:0	widget_id=u:1	glyph_count=u:0	fill_pixel_count=u:480000
X	22	-		49000	38000	1
S	23	21	widget::paint_over_children	50000	-	1	file=s:<src>	line=u:0	widget=u:1	type_name=s:SignalRoot
X	23	-		51000	333	1
E	-	21	frame::complete	52000	-	1	file=s:<src>	line=u:0	non_blank_pixel_ratio=f:1.0	fill_pixel_count=u:480000	glyph_count=u:0	viewport_pixels=u:480000
X	21	-		53000	84875	1
E	-	11	accesskit::publish	54000	-	1	file=s:<src>	line=u:0	nodes=u:0	frame_no=u:1
X	11	-		55000	145667	1
E	-	-	wake::next	56000	-	0	file=s:<src>	line=u:0	reason=s:idle
S	24	-	signal::flush	57000	-	0	file=s:<src>	line=u:0
E	-	24	signal::flush.counts	58000	-	0	file=s:<src>	line=u:0	n_signals=u:0	n_subscribers=u:0
X	24	-		59000	625	0
S	25	-	frame	60000	-	1	file=s:<src>	line=u:0	frame_no=u:2	window_id=u:1
S	26	25	signal::flush	61000	-	1	file=s:<src>	line=u:0
E	-	26	signal::flush.counts	62000	-	1	file=s:<src>	line=u:0	n_signals=u:0	n_subscribers=u:0
X	26	-		63000	417	1
S	27	25	dialog::reconcile	64000	-	1	file=s:<src>	line=u:0
X	27	-		65000	250	1
S	28	25	grid_editor::reconcile	66000	-	1	file=s:<src>	line=u:0
X	28	-		67000	250	1
S	29	25	rebuild::pass	68000	-	1	file=s:<src>	line=u:0
X	29	-		69000	250	1
S	30	25	layout::pass	70000	-	1	file=s:<src>	line=u:0
S	31	30	layout::solve	71000	-	1	file=s:<src>	line=u:0	root=u:1	root_kind=s:window	n_dirty_subtrees=u:0	solve_skipped=b:true
X	31	-		72000	333	1
X	30	-		73000	3500	1
S	32	25	paint::pass	74000	-	1	file=s:<src>	line=u:0
E	-	32	paint::damage_rect	75000	-	1	file=s:<src>	line=u:0	w=f:800.0	h=f:600.0	full_repaint=u:1	rect_count=u:1
S	33	32	widget::paint	76000	-	1	file=s:<src>	line=u:0	widget=u:1	type_name=s:SignalRoot
E	-	33	signal::set	77000	-	1	file=s:<src>	line=u:0	signal=u:3	prev=d:1	new=d:2
E	-	33	widget::paint	78000	-	1	file=s:<src>	line=u:0	widget_id=u:1	glyph_count=u:0	fill_pixel_count=u:480000
X	33	-		79000	30209	1
S	34	32	widget::paint_over_children	80000	-	1	file=s:<src>	line=u:0	widget=u:1	type_name=s:SignalRoot
X	34	-		81000	250	1
E	-	32	frame::complete	82000	-	1	file=s:<src>	line=u:0	non_blank_pixel_ratio=f:1.0	fill_pixel_count=u:480000	glyph_count=u:0	viewport_pixels=u:480000
X	32	-		83000	65375	1
E	-	25	accesskit::publish	84000	-	1	file=s:<src>	line=u:0	nodes=u:0	frame_no=u:2
X	25	-		85000	71625	1
E	-	-	wake::next	86000	-	0	file=s:<src>	line=u:0	reason=s:idle
E	-	-	signal::set	87000	-	0	file=s:<src>	line=u:0	signal=u:4	prev=d:Size { width: 0.0, height: 0.0 }	new=d:Size { width: 0.0, height: 0.0 }
S	35	-	effect::run	88000	-	0	file=s:<src>	line=u:0	effect_id=u:5
X	35	-		89000	458	0
E	-	-	signal::set	90000	-	0	file=s:<src>	line=u:0	signal=u:5	prev=d:None	new=d:Some(Instant { tv_sec: 93761, tv_nsec: 560834500 })
S	36	-	effect::run	91000	-	0	file=s:<src>	line=u:0	effect_id=u:6
X	36	-		92000	666	0
S	37	-	effect::run	93000	-	0	file=s:<src>	line=u:0	effect_id=u:7
X	37	-		94000	458	0
S	38	-	effect::run	95000	-	0	file=s:<src>	line=u:0	effect_id=u:8
X	38	-		96000	291	0
S	39	-	effect::run	97000	-	0	file=s:<src>	line=u:0	effect_id=u:9
X	39	-		98000	500	0
S	40	-	widget::register_children	99000	-	0	file=s:<src>	line=u:0	type_name=s:SignalBacktracePane
X	40	-		100000	584	0
S	41	-	widget::register_text_model	101000	-	0	file=s:<src>	line=u:0	type_name=s:SignalBacktracePane
X	41	-		102000	209	0
S	42	-	widget::bind_widget_id	103000	-	0	file=s:<src>	line=u:0	type_name=s:SignalBacktracePane
X	42	-		104000	208	0
S	43	-	widget::mount	105000	-	0	file=s:<src>	line=u:0	type_name=s:SignalBacktracePane
X	43	-		106000	3417	0
S	44	-	signal::flush	107000	-	0	file=s:<src>	line=u:0
E	-	44	signal::flush.counts	108000	-	0	file=s:<src>	line=u:0	n_signals=u:2	n_subscribers=u:0
X	44	-		109000	958	0
E	-	-	signal::set	110000	-	1	file=s:<src>	line=u:0	signal=u:6	prev=d:Size { width: 0.0, height: 0.0 }	new=d:Size { width: 800.0, height: 600.0 }
S	45	-	window_size::sync	111000	-	1	file=s:<src>	line=u:0
E	-	45	signal::set	112000	-	1	file=s:<src>	line=u:0	signal=u:7	prev=d:Size { width: 0.0, height: 0.0 }	new=d:Size { width: 800.0, height: 600.0 }
X	45	-		113000	4458	1
S	46	-	frame	114000	-	1	file=s:<src>	line=u:0	frame_no=u:1	window_id=u:1
S	47	46	signal::flush	115000	-	1	file=s:<src>	line=u:0
E	-	47	signal::flush.counts	116000	-	1	file=s:<src>	line=u:0	n_signals=u:2	n_subscribers=u:0
X	47	-		117000	625	1
S	48	46	dialog::reconcile	118000	-	1	file=s:<src>	line=u:0
X	48	-		119000	291	1
S	49	46	grid_editor::reconcile	120000	-	1	file=s:<src>	line=u:0
X	49	-		121000	208	1
S	50	46	rebuild::pass	122000	-	1	file=s:<src>	line=u:0
X	50	-		123000	208	1
S	51	46	layout::pass	124000	-	1	file=s:<src>	line=u:0
S	52	51	layout::reconcile	125000	-	1	file=s:<src>	line=u:0	root=u:1	n_nodes=u:1
S	53	52	layout::measure_context	126000	-	1	file=s:<src>	line=u:0	id=u:1	type_name=s:SignalBacktracePane
X	53	-		127000	375	1
X	52	-		128000	4542	1
S	54	51	layout::solve	129000	-	1	file=s:<src>	line=u:0	root=u:1	root_kind=s:window	n_dirty_subtrees=u:1	solve_skipped=b:false
X	54	-		130000	1750	1
S	55	51	layout::commit	131000	-	1	file=s:<src>	line=u:0	widget=u:1	type_name=s:SignalBacktracePane	commit_cache_hit=b:false	width=f:800.0	height=f:600.0	min_width=s:None	min_height=s:None	max_width=s:None	max_height=s:None
X	55	-		132000	875	1
S	56	51	derived::recompute	133000	-	1	file=s:<src>	line=u:0	comp_id=u:12884901891
E	-	56	derived::recompute.cached_hit	134000	-	1	file=s:<src>	line=u:0	cached_hit=b:true
X	56	-		135000	1416	1
E	-	51	signal::set	136000	-	1	file=s:<src>	line=u:0	signal=u:8
S	57	51	derived::recompute	137000	-	1	file=s:<src>	line=u:0	comp_id=u:12884901890
E	-	57	derived::recompute.cached_hit	138000	-	1	file=s:<src>	line=u:0	cached_hit=b:true
X	57	-		139000	625	1
E	-	51	signal::set	140000	-	1	file=s:<src>	line=u:0	signal=u:9
E	-	51	signal::set	141000	-	1	file=s:<src>	line=u:0	signal=u:10	prev=d:Size { width: 0.0, height: 0.0 }	new=d:Size { width: 800.0, height: 562.0 }
X	51	-		142000	55000	1
S	58	46	paint::pass	143000	-	1	file=s:<src>	line=u:0
E	-	58	paint::damage_rect	144000	-	1	file=s:<src>	line=u:0	w=f:800.0	h=f:600.0	full_repaint=u:1	rect_count=u:1
S	59	58	widget::paint	145000	-	1	file=s:<src>	line=u:0	widget=u:1	type_name=s:SignalBacktracePane
E	-	59	widget::paint	146000	-	1	file=s:<src>	line=u:0	widget_id=u:1	glyph_count=u:138	fill_pixel_count=u:500864
X	59	-		147000	2651292	1
S	60	58	widget::paint_over_children	148000	-	1	file=s:<src>	line=u:0	widget=u:1	type_name=s:SignalBacktracePane
X	60	-		149000	500	1
E	-	58	frame::complete	150000	-	1	file=s:<src>	line=u:0	non_blank_pixel_ratio=f:1.0	fill_pixel_count=u:500864	glyph_count=u:138	viewport_pixels=u:480000
X	58	-		151000	2688125	1
E	-	46	accesskit::publish	152000	-	1	file=s:<src>	line=u:0	nodes=u:0	frame_no=u:1
X	46	-		153000	2746875	1
E	-	-	wake::next	154000	-	0	file=s:<src>	line=u:0	reason=s:signal	delay_ms=u:0
E	-	-	signal::set	155000	-	0	file=s:<src>	line=u:0	signal=u:11	prev=d:Size { width: 0.0, height: 0.0 }	new=d:Size { width: 0.0, height: 36.0 }
S	61	-	effect::run	156000	-	0	file=s:<src>	line=u:0	effect_id=u:10
X	61	-		157000	417	0
E	-	-	signal::set	158000	-	0	file=s:<src>	line=u:0	signal=u:12	prev=d:None	new=d:Some(Instant { tv_sec: 93761, tv_nsec: 561375416 })
S	62	-	effect::run	159000	-	0	file=s:<src>	line=u:0	effect_id=u:11
X	62	-		160000	625	0
S	63	-	effect::run	161000	-	0	file=s:<src>	line=u:0	effect_id=u:12
X	63	-		162000	625	0
S	64	-	effect::run	163000	-	0	file=s:<src>	line=u:0	effect_id=u:13
X	64	-		164000	375	0
S	65	-	effect::run	165000	-	0	file=s:<src>	line=u:0	effect_id=u:14
X	65	-		166000	542	0
S	66	-	widget::register_children	167000	-	0	file=s:<src>	line=u:0	type_name=s:SignalBacktracePane
X	66	-		168000	291	0
S	67	-	widget::register_text_model	169000	-	0	file=s:<src>	line=u:0	type_name=s:SignalBacktracePane
X	67	-		170000	292	0
S	68	-	widget::bind_widget_id	171000	-	0	file=s:<src>	line=u:0	type_name=s:SignalBacktracePane
X	68	-		172000	375	0
S	69	-	widget::mount	173000	-	0	file=s:<src>	line=u:0	type_name=s:SignalBacktracePane
X	69	-		174000	1708	0
S	70	-	signal::flush	175000	-	0	file=s:<src>	line=u:0
E	-	70	signal::flush.counts	176000	-	0	file=s:<src>	line=u:0	n_signals=u:3	n_subscribers=u:0
X	70	-		177000	1833	0
E	-	-	signal::set	178000	-	1	file=s:<src>	line=u:0	signal=u:13	prev=d:Size { width: 0.0, height: 0.0 }	new=d:Size { width: 800.0, height: 600.0 }
S	71	-	window_size::sync	179000	-	1	file=s:<src>	line=u:0
E	-	71	signal::set	180000	-	1	file=s:<src>	line=u:0	signal=u:14	prev=d:Size { width: 0.0, height: 0.0 }	new=d:Size { width: 800.0, height: 600.0 }
X	71	-		181000	4500	1
S	72	-	frame	182000	-	1	file=s:<src>	line=u:0	frame_no=u:1	window_id=u:1
S	73	72	signal::flush	183000	-	1	file=s:<src>	line=u:0
E	-	73	signal::flush.counts	184000	-	1	file=s:<src>	line=u:0	n_signals=u:2	n_subscribers=u:0
X	73	-		185000	667	1
S	74	72	dialog::reconcile	186000	-	1	file=s:<src>	line=u:0
X	74	-		187000	666	1
S	75	72	grid_editor::reconcile	188000	-	1	file=s:<src>	line=u:0
X	75	-		189000	291	1
S	76	72	rebuild::pass	190000	-	1	file=s:<src>	line=u:0
X	76	-		191000	333	1
S	77	72	layout::pass	192000	-	1	file=s:<src>	line=u:0
S	78	77	layout::reconcile	193000	-	1	file=s:<src>	line=u:0	root=u:1	n_nodes=u:1
S	79	78	layout::measure_context	194000	-	1	file=s:<src>	line=u:0	id=u:1	type_name=s:SignalBacktracePane
X	79	-		195000	250	1
X	78	-		196000	7083	1
S	80	77	layout::solve	197000	-	1	file=s:<src>	line=u:0	root=u:1	root_kind=s:window	n_dirty_subtrees=u:1	solve_skipped=b:false
X	80	-		198000	3417	1
S	81	77	layout::commit	199000	-	1	file=s:<src>	line=u:0	widget=u:1	type_name=s:SignalBacktracePane	commit_cache_hit=b:false	width=f:800.0	height=f:600.0	min_width=s:None	min_height=s:None	max_width=s:None	max_height=s:None
X	81	-		200000	1375	1
S	82	77	derived::recompute	201000	-	1	file=s:<src>	line=u:0	comp_id=u:12884901896
E	-	82	derived::recompute.cached_hit	202000	-	1	file=s:<src>	line=u:0	cached_hit=b:true
X	82	-		203000	875	1
E	-	77	signal::set	204000	-	1	file=s:<src>	line=u:0	signal=u:15
S	83	77	derived::recompute	205000	-	1	file=s:<src>	line=u:0	comp_id=u:12884901895
E	-	83	derived::recompute.cached_hit	206000	-	1	file=s:<src>	line=u:0	cached_hit=b:true
X	83	-		207000	541	1
E	-	77	signal::set	208000	-	1	file=s:<src>	line=u:0	signal=u:16
E	-	77	signal::set	209000	-	1	file=s:<src>	line=u:0	signal=u:17	prev=d:Size { width: 0.0, height: 0.0 }	new=d:Size { width: 800.0, height: 562.0 }
X	77	-		210000	42250	1
S	84	72	paint::pass	211000	-	1	file=s:<src>	line=u:0
E	-	84	paint::damage_rect	212000	-	1	file=s:<src>	line=u:0	w=f:800.0	h=f:600.0	full_repaint=u:1	rect_count=u:1
S	85	84	widget::paint	213000	-	1	file=s:<src>	line=u:0	widget=u:1	type_name=s:SignalBacktracePane
E	-	85	widget::paint	214000	-	1	file=s:<src>	line=u:0	widget_id=u:1	glyph_count=u:227	fill_pixel_count=u:509468
X	85	-		215000	29626959	1
S	86	84	widget::paint_over_children	216000	-	1	file=s:<src>	line=u:0	widget=u:1	type_name=s:SignalBacktracePane
X	86	-		217000	500	1
E	-	84	frame::complete	218000	-	1	file=s:<src>	line=u:0	non_blank_pixel_ratio=f:1.0	fill_pixel_count=u:509468	glyph_count=u:227	viewport_pixels=u:480000
X	84	-		219000	29670750	1
E	-	72	accesskit::publish	220000	-	1	file=s:<src>	line=u:0	nodes=u:0	frame_no=u:1
X	72	-		221000	29719709	1
E	-	-	wake::next	222000	-	0	file=s:<src>	line=u:0	reason=s:signal	delay_ms=u:0
