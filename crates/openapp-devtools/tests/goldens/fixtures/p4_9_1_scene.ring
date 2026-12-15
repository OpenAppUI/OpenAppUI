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
E	-	9	signal::flush.counts	18000	-	0	file=s:<src>	line=u:0	n_signals=u:35	n_subscribers=u:0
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
E	-	32	paint::damage_rect	75000	-	1	file=s:<src>	line=u:0	w=f:800.0	h=f:600.0	full_repaint=u:1	rect_count=u:1
S	33	32	widget::paint	76000	-	1	file=s:<src>	line=u:0	widget=u:1	type_name=s:SignalRoot
E	-	33	signal::set	77000	-	1	file=s:<src>	line=u:0	signal=u:3	prev=d:1	new=d:2
E	-	33	widget::paint	78000	-	1	file=s:<src>	line=u:0	widget_id=u:1	glyph_count=u:0	fill_pixel_count=u:480000
X	33	-		79000	750	1
S	34	32	widget::paint_over_children	80000	-	1	file=s:<src>	line=u:0	widget=u:1	type_name=s:SignalRoot
X	34	-		81000	250	1
E	-	32	frame::complete	82000	-	1	file=s:<src>	line=u:0	non_blank_pixel_ratio=f:1.0	fill_pixel_count=u:480000	glyph_count=u:0	viewport_pixels=u:480000
X	32	-		83000	2250	1
E	-	25	accesskit::publish	84000	-	1	file=s:<src>	line=u:0	nodes=u:0	frame_no=u:2
X	25	-		85000	6250	1
E	-	-	wake::next	86000	-	0	file=s:<src>	line=u:0	reason=s:idle
S	35	-	effect::run	87000	-	0	file=s:<src>	line=u:0	effect_id=u:5
X	35	-		88000	250	0
S	36	-	effect::run	89000	-	0	file=s:<src>	line=u:0	effect_id=u:6
X	36	-		90000	250	0
S	37	-	effect::run	91000	-	0	file=s:<src>	line=u:0	effect_id=u:7
X	37	-		92000	250	0
S	38	-	effect::run	93000	-	0	file=s:<src>	line=u:0	effect_id=u:8
X	38	-		94000	250	0
S	39	-	widget::register_children	95000	-	0	file=s:<src>	line=u:0	type_name=s:HitRoot
X	39	-		96000	250	0
S	40	-	widget::register_text_model	97000	-	0	file=s:<src>	line=u:0	type_name=s:HitRoot
X	40	-		98000	250	0
S	41	-	widget::bind_widget_id	99000	-	0	file=s:<src>	line=u:0	type_name=s:HitRoot
X	41	-		100000	250	0
S	42	-	widget::mount	101000	-	0	file=s:<src>	line=u:0	type_name=s:HitRoot
X	42	-		102000	250	0
S	43	-	signal::flush	103000	-	0	file=s:<src>	line=u:0
E	-	43	signal::flush.counts	104000	-	0	file=s:<src>	line=u:0	n_signals=u:0	n_subscribers=u:0
X	43	-		105000	500	0
E	-	-	signal::set	106000	-	1	file=s:<src>	line=u:0	signal=u:4	prev=d:Size { width: 0.0, height: 0.0 }	new=d:Size { width: 800.0, height: 600.0 }
S	44	-	window_size::sync	107000	-	1	file=s:<src>	line=u:0
E	-	44	signal::set	108000	-	1	file=s:<src>	line=u:0	signal=u:5	prev=d:Size { width: 0.0, height: 0.0 }	new=d:Size { width: 800.0, height: 600.0 }
X	44	-		109000	500	1
S	45	-	frame	110000	-	1	file=s:<src>	line=u:0	frame_no=u:1	window_id=u:1
S	46	45	signal::flush	111000	-	1	file=s:<src>	line=u:0
E	-	46	signal::flush.counts	112000	-	1	file=s:<src>	line=u:0	n_signals=u:2	n_subscribers=u:0
X	46	-		113000	500	1
S	47	45	dialog::reconcile	114000	-	1	file=s:<src>	line=u:0
X	47	-		115000	250	1
S	48	45	grid_editor::reconcile	116000	-	1	file=s:<src>	line=u:0
X	48	-		117000	250	1
S	49	45	rebuild::pass	118000	-	1	file=s:<src>	line=u:0
X	49	-		119000	250	1
S	50	45	layout::pass	120000	-	1	file=s:<src>	line=u:0
S	51	50	layout::reconcile	121000	-	1	file=s:<src>	line=u:0	root=u:1	n_nodes=u:1
S	52	51	layout::measure_context	122000	-	1	file=s:<src>	line=u:0	id=u:1	type_name=s:HitRoot
X	52	-		123000	250	1
X	51	-		124000	750	1
S	53	50	layout::solve	125000	-	1	file=s:<src>	line=u:0	root=u:1	root_kind=s:window	n_dirty_subtrees=u:1	solve_skipped=b:false
X	53	-		126000	250	1
S	54	50	layout::commit	127000	-	1	file=s:<src>	line=u:0	widget=u:1	type_name=s:HitRoot	commit_cache_hit=b:false	width=f:800.0	height=f:600.0	min_width=s:None	min_height=s:None	max_width=s:None	max_height=s:None
X	54	-		128000	250	1
X	50	-		129000	2250	1
S	55	45	paint::pass	130000	-	1	file=s:<src>	line=u:0
E	-	55	paint::damage_rect	131000	-	1	file=s:<src>	line=u:0	w=f:800.0	h=f:600.0	full_repaint=u:1	rect_count=u:1
S	56	55	widget::paint	132000	-	1	file=s:<src>	line=u:0	widget=u:1	type_name=s:HitRoot
E	-	56	widget::paint	133000	-	1	file=s:<src>	line=u:0	widget_id=u:1	glyph_count=u:0	fill_pixel_count=u:480000
X	56	-		134000	500	1
S	57	55	widget::paint_over_children	135000	-	1	file=s:<src>	line=u:0	widget=u:1	type_name=s:HitRoot
X	57	-		136000	250	1
E	-	55	frame::complete	137000	-	1	file=s:<src>	line=u:0	non_blank_pixel_ratio=f:1.0	fill_pixel_count=u:480000	glyph_count=u:0	viewport_pixels=u:480000
X	55	-		138000	2000	1
E	-	45	accesskit::publish	139000	-	1	file=s:<src>	line=u:0	nodes=u:0	frame_no=u:1
X	45	-		140000	7500	1
E	-	-	wake::next	141000	-	0	file=s:<src>	line=u:0	reason=s:idle
S	58	-	frame	142000	-	1	file=s:<src>	line=u:0	frame_no=u:2	window_id=u:1
E	-	58	runtime::dispatch_event	143000	-	1	file=s:<src>	line=u:0	window_id=u:1	event_kind=s:mouse_down
E	-	58	runtime::mark_paint_dirty	144000	-	1	file=s:<src>	line=u:0	widget=u:1
S	59	58	event::dispatch	145000	-	1	file=s:<src>	line=u:0	target=u:1	kind=s:mouse_down	pos_x=f:400.0	pos_y=f:300.0
S	60	59	event::dispatch::capture	146000	-	1	file=s:<src>	line=u:0
X	60	-		147000	250	1
S	61	59	event::dispatch::target	148000	-	1	file=s:<src>	line=u:0
S	62	61	widget::handle	149000	-	1	file=s:<src>	line=u:0	widget=u:1	type_name=s:HitRoot	phase=s:target
E	-	62	widget::handle.result	150000	-	1	file=s:<src>	line=u:0	result=s:Handled
X	62	-		151000	500	1
X	61	-		152000	1000	1
E	-	59	event::dispatch.handled_by	153000	-	1	file=s:<src>	line=u:0	handled_by=u:62
X	59	-		154000	2250	1
S	63	58	signal::flush	155000	-	1	file=s:<src>	line=u:0
E	-	63	signal::flush.counts	156000	-	1	file=s:<src>	line=u:0	n_signals=u:0	n_subscribers=u:0
X	63	-		157000	500	1
S	64	58	dialog::reconcile	158000	-	1	file=s:<src>	line=u:0
X	64	-		159000	250	1
S	65	58	grid_editor::reconcile	160000	-	1	file=s:<src>	line=u:0
X	65	-		161000	250	1
S	66	58	rebuild::pass	162000	-	1	file=s:<src>	line=u:0
X	66	-		163000	250	1
S	67	58	layout::pass	164000	-	1	file=s:<src>	line=u:0
S	68	67	layout::solve	165000	-	1	file=s:<src>	line=u:0	root=u:1	root_kind=s:window	n_dirty_subtrees=u:0	solve_skipped=b:true
X	68	-		166000	250	1
X	67	-		167000	750	1
S	69	58	paint::pass	168000	-	1	file=s:<src>	line=u:0
E	-	69	paint::damage_rect	169000	-	1	file=s:<src>	line=u:0	w=f:800.0	h=f:600.0	full_repaint=u:1	rect_count=u:1
S	70	69	widget::paint	170000	-	1	file=s:<src>	line=u:0	widget=u:1	type_name=s:HitRoot
E	-	70	widget::paint	171000	-	1	file=s:<src>	line=u:0	widget_id=u:1	glyph_count=u:0	fill_pixel_count=u:480000
X	70	-		172000	500	1
S	71	69	widget::paint_over_children	173000	-	1	file=s:<src>	line=u:0	widget=u:1	type_name=s:HitRoot
X	71	-		174000	250	1
E	-	69	frame::complete	175000	-	1	file=s:<src>	line=u:0	non_blank_pixel_ratio=f:1.0	fill_pixel_count=u:480000	glyph_count=u:0	viewport_pixels=u:480000
X	69	-		176000	2000	1
E	-	58	accesskit::publish	177000	-	1	file=s:<src>	line=u:0	nodes=u:0	frame_no=u:2
X	58	-		178000	9000	1
E	-	-	wake::next	179000	-	0	file=s:<src>	line=u:0	reason=s:idle
E	-	-	runtime::dropped	180000	-	0	file=s:<src>	line=u:0	window_id=u:1	runtime_lifetime_frames=u:2
S	72	-	window_size::unregister	181000	-	0	file=s:<src>	line=u:0
E	-	72	signal::set	182000	-	0	file=s:<src>	line=u:0	signal=u:5	prev=d:Size { width: 800.0, height: 600.0 }	new=d:Size { width: 0.0, height: 0.0 }
X	72	-		183000	500	0
E	-	-	runtime::dropped	184000	-	0	file=s:<src>	line=u:0	window_id=u:1	runtime_lifetime_frames=u:2
S	73	-	window_size::unregister	185000	-	0	file=s:<src>	line=u:0
X	73	-		186000	250	0
E	-	-	signal::set	187000	-	0	file=s:<src>	line=u:0	signal=u:6	prev=d:Size { width: 0.0, height: 0.0 }	new=d:Size { width: 0.0, height: 36.0 }
S	74	-	effect::run	188000	-	0	file=s:<src>	line=u:0	effect_id=u:9
X	74	-		189000	875	0
E	-	-	signal::set	190000	-	0	file=s:<src>	line=u:0	signal=u:7	prev=d:None	new=d:Some(Instant { tv_sec: 93761, tv_nsec: 664685916 })
S	75	-	widget::register_children	191000	-	0	file=s:<src>	line=u:0	type_name=s:SignalBacktracePane
X	75	-		192000	708	0
S	76	-	widget::register_text_model	193000	-	0	file=s:<src>	line=u:0	type_name=s:SignalBacktracePane
X	76	-		194000	375	0
S	77	-	widget::bind_widget_id	195000	-	0	file=s:<src>	line=u:0	type_name=s:SignalBacktracePane
X	77	-		196000	250	0
S	78	-	widget::mount	197000	-	0	file=s:<src>	line=u:0	type_name=s:SignalBacktracePane
X	78	-		198000	2417	0
E	-	-	signal::set	199000	-	0	file=s:<src>	line=u:0	signal=u:8	prev=d:Size { width: 0.0, height: 0.0 }	new=d:Size { width: 0.0, height: 36.0 }
S	79	-	effect::run	200000	-	0	file=s:<src>	line=u:0	effect_id=u:10
X	79	-		201000	625	0
E	-	-	signal::set	202000	-	0	file=s:<src>	line=u:0	signal=u:9	prev=d:None	new=d:Some(Instant { tv_sec: 93761, tv_nsec: 668248000 })
S	80	-	widget::register_children	203000	-	0	file=s:<src>	line=u:0	type_name=s:SignalBacktracePane
X	80	-		204000	541	0
S	81	-	widget::register_text_model	205000	-	0	file=s:<src>	line=u:0	type_name=s:SignalBacktracePane
X	81	-		206000	333	0
S	82	-	widget::bind_widget_id	207000	-	0	file=s:<src>	line=u:0	type_name=s:SignalBacktracePane
X	82	-		208000	292	0
S	83	-	widget::mount	209000	-	0	file=s:<src>	line=u:0	type_name=s:SignalBacktracePane
X	83	-		210000	2125	0
S	84	-	effect::run	211000	-	0	file=s:<src>	line=u:0	effect_id=u:11
X	84	-		212000	1417	0
E	-	-	signal::set	213000	-	0	file=s:<src>	line=u:0	signal=u:10	prev=d:None	new=d:Some(Instant { tv_sec: 93761, tv_nsec: 672742916 })
S	85	-	widget::register_children	214000	-	0	file=s:<src>	line=u:0	type_name=s:SignalGraphPaneWidget
X	85	-		215000	625	0
S	86	-	widget::register_text_model	216000	-	0	file=s:<src>	line=u:0	type_name=s:SignalGraphPaneWidget
X	86	-		217000	292	0
S	87	-	widget::bind_widget_id	218000	-	0	file=s:<src>	line=u:0	type_name=s:SignalGraphPaneWidget
X	87	-		219000	416	0
S	88	-	widget::mount	220000	-	0	file=s:<src>	line=u:0	type_name=s:SignalGraphPaneWidget
X	88	-		221000	1083	0
E	-	-	signal::set	222000	-	0	file=s:<src>	line=u:0	signal=u:11	prev=d:Size { width: 0.0, height: 0.0 }	new=d:Size { width: 800.0, height: 570.0 }
E	-	-	signal::set	223000	-	0	file=s:<src>	line=u:0	signal=u:12	prev=d:Size { width: 0.0, height: 0.0 }	new=d:Size { width: 800.0, height: 570.0 }
S	89	-	effect::run	224000	-	0	file=s:<src>	line=u:0	effect_id=u:12
X	89	-		225000	1416	0
E	-	-	signal::set	226000	-	0	file=s:<src>	line=u:0	signal=u:13	prev=d:None	new=d:Some(Instant { tv_sec: 93761, tv_nsec: 676735875 })
S	90	-	widget::register_children	227000	-	0	file=s:<src>	line=u:0	type_name=s:SignalGraphPaneWidget
X	90	-		228000	292	0
S	91	-	widget::register_text_model	229000	-	0	file=s:<src>	line=u:0	type_name=s:SignalGraphPaneWidget
X	91	-		230000	291	0
S	92	-	widget::bind_widget_id	231000	-	0	file=s:<src>	line=u:0	type_name=s:SignalGraphPaneWidget
X	92	-		232000	291	0
S	93	-	widget::mount	233000	-	0	file=s:<src>	line=u:0	type_name=s:SignalGraphPaneWidget
X	93	-		234000	1625	0
E	-	-	signal::set	235000	-	0	file=s:<src>	line=u:0	signal=u:14	prev=d:Size { width: 0.0, height: 0.0 }	new=d:Size { width: 800.0, height: 570.0 }
E	-	-	signal::set	236000	-	0	file=s:<src>	line=u:0	signal=u:15	prev=d:Size { width: 0.0, height: 0.0 }	new=d:Size { width: 800.0, height: 570.0 }
S	94	-	widget::register_children	237000	-	0	file=s:<src>	line=u:0	type_name=s:DirtyDiffPaneWidget
X	94	-		238000	1166	0
S	95	-	widget::register_text_model	239000	-	0	file=s:<src>	line=u:0	type_name=s:DirtyDiffPaneWidget
X	95	-		240000	208	0
S	96	-	widget::bind_widget_id	241000	-	0	file=s:<src>	line=u:0	type_name=s:DirtyDiffPaneWidget
X	96	-		242000	209	0
S	97	-	widget::mount	243000	-	0	file=s:<src>	line=u:0	type_name=s:DirtyDiffPaneWidget
X	97	-		244000	458	0
S	98	-	widget::register_children	245000	-	0	file=s:<src>	line=u:0	type_name=s:DirtyDiffPaneWidget
X	98	-		246000	750	0
S	99	-	widget::register_text_model	247000	-	0	file=s:<src>	line=u:0	type_name=s:DirtyDiffPaneWidget
X	99	-		248000	292	0
S	100	-	widget::bind_widget_id	249000	-	0	file=s:<src>	line=u:0	type_name=s:DirtyDiffPaneWidget
X	100	-		250000	250	0
S	101	-	widget::mount	251000	-	0	file=s:<src>	line=u:0	type_name=s:DirtyDiffPaneWidget
X	101	-		252000	292	0
S	102	-	widget::register_children	253000	-	0	file=s:<src>	line=u:0	type_name=s:RepaintChainPaneWidget
X	102	-		254000	666	0
S	103	-	widget::register_text_model	255000	-	0	file=s:<src>	line=u:0	type_name=s:RepaintChainPaneWidget
X	103	-		256000	208	0
S	104	-	widget::bind_widget_id	257000	-	0	file=s:<src>	line=u:0	type_name=s:RepaintChainPaneWidget
X	104	-		258000	250	0
S	105	-	widget::mount	259000	-	0	file=s:<src>	line=u:0	type_name=s:RepaintChainPaneWidget
X	105	-		260000	292	0
S	106	-	widget::register_children	261000	-	0	file=s:<src>	line=u:0	type_name=s:RepaintChainPaneWidget
X	106	-		262000	417	0
S	107	-	widget::register_text_model	263000	-	0	file=s:<src>	line=u:0	type_name=s:RepaintChainPaneWidget
X	107	-		264000	209	0
S	108	-	widget::bind_widget_id	265000	-	0	file=s:<src>	line=u:0	type_name=s:RepaintChainPaneWidget
X	108	-		266000	250	0
S	109	-	widget::mount	267000	-	0	file=s:<src>	line=u:0	type_name=s:RepaintChainPaneWidget
X	109	-		268000	166	0
S	110	-	widget::register_children	269000	-	0	file=s:<src>	line=u:0	type_name=s:HitTestPaneWidget
X	110	-		270000	4375	0
S	111	-	widget::register_text_model	271000	-	0	file=s:<src>	line=u:0	type_name=s:HitTestPaneWidget
X	111	-		272000	208	0
S	112	-	widget::bind_widget_id	273000	-	0	file=s:<src>	line=u:0	type_name=s:HitTestPaneWidget
X	112	-		274000	167	0
S	113	-	widget::mount	275000	-	0	file=s:<src>	line=u:0	type_name=s:HitTestPaneWidget
X	113	-		276000	292	0
S	114	-	widget::register_children	277000	-	0	file=s:<src>	line=u:0	type_name=s:HitTestPaneWidget
X	114	-		278000	209	0
S	115	-	widget::register_text_model	279000	-	0	file=s:<src>	line=u:0	type_name=s:HitTestPaneWidget
X	115	-		280000	208	0
S	116	-	widget::bind_widget_id	281000	-	0	file=s:<src>	line=u:0	type_name=s:HitTestPaneWidget
X	116	-		282000	167	0
S	117	-	widget::mount	283000	-	0	file=s:<src>	line=u:0	type_name=s:HitTestPaneWidget
X	117	-		284000	208	0
S	118	-	widget::register_children	285000	-	0	file=s:<src>	line=u:0	type_name=s:HitTestReplayPaneWidget
X	118	-		286000	500	0
S	119	-	widget::register_text_model	287000	-	0	file=s:<src>	line=u:0	type_name=s:HitTestReplayPaneWidget
X	119	-		288000	250	0
S	120	-	widget::bind_widget_id	289000	-	0	file=s:<src>	line=u:0	type_name=s:HitTestReplayPaneWidget
X	120	-		290000	250	0
S	121	-	widget::mount	291000	-	0	file=s:<src>	line=u:0	type_name=s:HitTestReplayPaneWidget
X	121	-		292000	375	0
S	122	-	widget::register_children	293000	-	0	file=s:<src>	line=u:0	type_name=s:HitTestReplayPaneWidget
X	122	-		294000	958	0
S	123	-	widget::register_text_model	295000	-	0	file=s:<src>	line=u:0	type_name=s:HitTestReplayPaneWidget
X	123	-		296000	292	0
S	124	-	widget::bind_widget_id	297000	-	0	file=s:<src>	line=u:0	type_name=s:HitTestReplayPaneWidget
X	124	-		298000	208	0
S	125	-	widget::mount	299000	-	0	file=s:<src>	line=u:0	type_name=s:HitTestReplayPaneWidget
X	125	-		300000	542	0
