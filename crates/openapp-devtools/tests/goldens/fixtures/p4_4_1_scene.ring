# openapp-devtools ring fixture v1 — one TraceRecord per line (see tests/common/ring_fixture.rs)
S	1	-	effect::run	1000	-	0	file=s:<src>	line=u:0	effect_id=u:1
X	1	-		2000	10042	0
E	-	-	signal::set	3000	-	0	file=s:<src>	line=u:0	signal=u:1	prev=d:None	new=d:Some(Instant { tv_sec: 93761, tv_nsec: 516067208 })
S	2	-	effect::run	4000	-	0	file=s:<src>	line=u:0	effect_id=u:2
X	2	-		5000	958	0
S	3	-	effect::run	6000	-	0	file=s:<src>	line=u:0	effect_id=u:3
X	3	-		7000	1375	0
S	4	-	effect::run	8000	-	0	file=s:<src>	line=u:0	effect_id=u:4
X	4	-		9000	417	0
S	5	-	effect::run	10000	-	0	file=s:<src>	line=u:0	effect_id=u:5
X	5	-		11000	667	0
S	6	-	widget::register_children	12000	-	0	file=s:<src>	line=u:0	type_name=s:FrameFlameGraphPane
X	6	-		13000	1417	0
S	7	-	widget::register_text_model	14000	-	0	file=s:<src>	line=u:0	type_name=s:FrameFlameGraphPane
X	7	-		15000	250	0
S	8	-	widget::bind_widget_id	16000	-	0	file=s:<src>	line=u:0	type_name=s:FrameFlameGraphPane
X	8	-		17000	209	0
S	9	-	widget::mount	18000	-	0	file=s:<src>	line=u:0	type_name=s:FrameFlameGraphPane
X	9	-		19000	4958	0
S	10	-	signal::flush	20000	-	0	file=s:<src>	line=u:0
E	-	10	signal::flush.counts	21000	-	0	file=s:<src>	line=u:0	n_signals=u:1	n_subscribers=u:0
X	10	-		22000	2250	0
E	-	-	signal::set	23000	-	1	file=s:<src>	line=u:0	signal=u:2	prev=d:Size { width: 0.0, height: 0.0 }	new=d:Size { width: 800.0, height: 600.0 }
S	11	-	window_size::sync	24000	-	1	file=s:<src>	line=u:0
E	-	11	signal::set	25000	-	1	file=s:<src>	line=u:0	signal=u:3	prev=d:Size { width: 0.0, height: 0.0 }	new=d:Size { width: 800.0, height: 600.0 }
X	11	-		26000	6291	1
S	12	-	frame	27000	-	1	file=s:<src>	line=u:0	frame_no=u:1	window_id=u:1
S	13	12	signal::flush	28000	-	1	file=s:<src>	line=u:0
E	-	13	signal::flush.counts	29000	-	1	file=s:<src>	line=u:0	n_signals=u:2	n_subscribers=u:0
X	13	-		30000	834	1
S	14	12	dialog::reconcile	31000	-	1	file=s:<src>	line=u:0
X	14	-		32000	2125	1
S	15	12	grid_editor::reconcile	33000	-	1	file=s:<src>	line=u:0
X	15	-		34000	458	1
S	16	12	rebuild::pass	35000	-	1	file=s:<src>	line=u:0
X	16	-		36000	1458	1
S	17	12	layout::pass	37000	-	1	file=s:<src>	line=u:0
S	18	17	layout::reconcile	38000	-	1	file=s:<src>	line=u:0	root=u:1	n_nodes=u:1
S	19	18	layout::measure_context	39000	-	1	file=s:<src>	line=u:0	id=u:1	type_name=s:FrameFlameGraphPane
X	19	-		40000	292	1
X	18	-		41000	9625	1
S	20	17	layout::solve	42000	-	1	file=s:<src>	line=u:0	root=u:1	root_kind=s:window	n_dirty_subtrees=u:1	solve_skipped=b:false
X	20	-		43000	5000	1
S	21	17	layout::commit	44000	-	1	file=s:<src>	line=u:0	widget=u:1	type_name=s:FrameFlameGraphPane	commit_cache_hit=b:false	width=f:800.0	height=f:600.0	min_width=s:None	min_height=s:None	max_width=s:None	max_height=s:None
X	21	-		45000	1417	1
S	22	17	derived::recompute	46000	-	1	file=s:<src>	line=u:0	comp_id=u:4294967302
E	-	22	derived::recompute.cached_hit	47000	-	1	file=s:<src>	line=u:0	cached_hit=b:true
X	22	-		48000	2166	1
E	-	17	signal::set	49000	-	1	file=s:<src>	line=u:0	signal=u:4
E	-	17	signal::set	50000	-	1	file=s:<src>	line=u:0	signal=u:5	prev=d:Size { width: 0.0, height: 0.0 }	new=d:Size { width: 776.0, height: 530.0 }
X	17	-		51000	54666	1
S	23	12	paint::pass	52000	-	1	file=s:<src>	line=u:0
E	-	23	paint::damage_rect	53000	-	1	file=s:<src>	line=u:0	w=f:800.0	h=f:600.0	full_repaint=u:1	rect_count=u:1
S	24	23	widget::paint	54000	-	1	file=s:<src>	line=u:0	widget=u:1	type_name=s:FrameFlameGraphPane
E	-	24	signal::set	55000	-	1	file=s:<src>	line=u:0	signal=u:6	prev=d:Size { width: 0.0, height: 0.0 }	new=d:Size { width: 776.0, height: 530.0 }
E	-	24	widget::paint	56000	-	1	file=s:<src>	line=u:0	widget_id=u:1	glyph_count=u:125	fill_pixel_count=u:512824
X	24	-		57000	1954291	1
S	25	23	widget::paint_over_children	58000	-	1	file=s:<src>	line=u:0	widget=u:1	type_name=s:FrameFlameGraphPane
X	25	-		59000	542	1
E	-	23	frame::complete	60000	-	1	file=s:<src>	line=u:0	non_blank_pixel_ratio=f:1.0	fill_pixel_count=u:512824	glyph_count=u:125	viewport_pixels=u:480000
X	23	-		61000	1998334	1
E	-	12	accesskit::publish	62000	-	1	file=s:<src>	line=u:0	nodes=u:0	frame_no=u:1
X	12	-		63000	2070125	1
E	-	-	wake::next	64000	-	0	file=s:<src>	line=u:0	reason=s:timer	delay_ms=u:1999
S	26	-	signal::flush	65000	-	0	file=s:<src>	line=u:0
E	-	26	signal::flush.counts	66000	-	0	file=s:<src>	line=u:0	n_signals=u:0	n_subscribers=u:0
X	26	-		67000	1292	0
S	27	-	frame	68000	-	1	file=s:<src>	line=u:0	frame_no=u:2	window_id=u:1
S	28	27	signal::flush	69000	-	1	file=s:<src>	line=u:0
E	-	28	signal::flush.counts	70000	-	1	file=s:<src>	line=u:0	n_signals=u:0	n_subscribers=u:0
X	28	-		71000	500	1
S	29	27	dialog::reconcile	72000	-	1	file=s:<src>	line=u:0
X	29	-		73000	417	1
S	30	27	grid_editor::reconcile	74000	-	1	file=s:<src>	line=u:0
X	30	-		75000	416	1
S	31	27	rebuild::pass	76000	-	1	file=s:<src>	line=u:0
X	31	-		77000	292	1
S	32	27	layout::pass	78000	-	1	file=s:<src>	line=u:0
S	33	32	layout::solve	79000	-	1	file=s:<src>	line=u:0	root=u:1	root_kind=s:window	n_dirty_subtrees=u:0	solve_skipped=b:true
X	33	-		80000	417	1
X	32	-		81000	3709	1
S	34	27	paint::pass	82000	-	1	file=s:<src>	line=u:0
S	35	34	widget::paint	83000	-	1	file=s:<src>	line=u:0	widget=u:1	type_name=s:FrameFlameGraphPane
E	-	35	widget::paint	84000	-	1	file=s:<src>	line=u:0	widget_id=u:1	glyph_count=u:130	fill_pixel_count=u:660824
X	35	-		85000	244500	1
S	36	34	widget::paint_over_children	86000	-	1	file=s:<src>	line=u:0	widget=u:1	type_name=s:FrameFlameGraphPane
X	36	-		87000	291	1
E	-	34	frame::complete	88000	-	1	file=s:<src>	line=u:0	non_blank_pixel_ratio=f:1.0	fill_pixel_count=u:660824	glyph_count=u:130	viewport_pixels=u:480000
X	34	-		89000	279292	1
E	-	27	accesskit::publish	90000	-	1	file=s:<src>	line=u:0	nodes=u:0	frame_no=u:2
X	27	-		91000	287209	1
E	-	-	wake::next	92000	-	0	file=s:<src>	line=u:0	reason=s:timer	delay_ms=u:1999
S	37	-	signal::flush	93000	-	0	file=s:<src>	line=u:0
E	-	37	signal::flush.counts	94000	-	0	file=s:<src>	line=u:0	n_signals=u:0	n_subscribers=u:0
X	37	-		95000	625	0
S	38	-	frame	96000	-	1	file=s:<src>	line=u:0	frame_no=u:3	window_id=u:1
S	39	38	signal::flush	97000	-	1	file=s:<src>	line=u:0
E	-	39	signal::flush.counts	98000	-	1	file=s:<src>	line=u:0	n_signals=u:0	n_subscribers=u:0
X	39	-		99000	458	1
S	40	38	dialog::reconcile	100000	-	1	file=s:<src>	line=u:0
X	40	-		101000	250	1
S	41	38	grid_editor::reconcile	102000	-	1	file=s:<src>	line=u:0
X	41	-		103000	250	1
S	42	38	rebuild::pass	104000	-	1	file=s:<src>	line=u:0
X	42	-		105000	250	1
S	43	38	layout::pass	106000	-	1	file=s:<src>	line=u:0
S	44	43	layout::solve	107000	-	1	file=s:<src>	line=u:0	root=u:1	root_kind=s:window	n_dirty_subtrees=u:0	solve_skipped=b:true
X	44	-		108000	333	1
X	43	-		109000	2042	1
S	45	38	paint::pass	110000	-	1	file=s:<src>	line=u:0
S	46	45	widget::paint	111000	-	1	file=s:<src>	line=u:0	widget=u:1	type_name=s:FrameFlameGraphPane
E	-	46	widget::paint	112000	-	1	file=s:<src>	line=u:0	widget_id=u:1	glyph_count=u:130	fill_pixel_count=u:655000
X	46	-		113000	165000	1
S	47	45	widget::paint_over_children	114000	-	1	file=s:<src>	line=u:0	widget=u:1	type_name=s:FrameFlameGraphPane
X	47	-		115000	291	1
E	-	45	frame::complete	116000	-	1	file=s:<src>	line=u:0	non_blank_pixel_ratio=f:1.0	fill_pixel_count=u:655000	glyph_count=u:130	viewport_pixels=u:480000
X	45	-		117000	196417	1
E	-	38	accesskit::publish	118000	-	1	file=s:<src>	line=u:0	nodes=u:0	frame_no=u:3
X	38	-		119000	201042	1
E	-	-	wake::next	120000	-	0	file=s:<src>	line=u:0	reason=s:timer	delay_ms=u:1999
S	48	-	signal::flush	121000	-	0	file=s:<src>	line=u:0
E	-	48	signal::flush.counts	122000	-	0	file=s:<src>	line=u:0	n_signals=u:0	n_subscribers=u:0
X	48	-		123000	458	0
S	49	-	frame	124000	-	1	file=s:<src>	line=u:0	frame_no=u:4	window_id=u:1
S	50	49	signal::flush	125000	-	1	file=s:<src>	line=u:0
E	-	50	signal::flush.counts	126000	-	1	file=s:<src>	line=u:0	n_signals=u:0	n_subscribers=u:0
X	50	-		127000	375	1
S	51	49	dialog::reconcile	128000	-	1	file=s:<src>	line=u:0
X	51	-		129000	250	1
S	52	49	grid_editor::reconcile	130000	-	1	file=s:<src>	line=u:0
X	52	-		131000	166	1
S	53	49	rebuild::pass	132000	-	1	file=s:<src>	line=u:0
X	53	-		133000	208	1
S	54	49	layout::pass	134000	-	1	file=s:<src>	line=u:0
S	55	54	layout::solve	135000	-	1	file=s:<src>	line=u:0	root=u:1	root_kind=s:window	n_dirty_subtrees=u:0	solve_skipped=b:true
X	55	-		136000	291	1
X	54	-		137000	1708	1
S	56	49	paint::pass	138000	-	1	file=s:<src>	line=u:0
S	57	56	widget::paint	139000	-	1	file=s:<src>	line=u:0	widget=u:1	type_name=s:FrameFlameGraphPane
E	-	57	widget::paint	140000	-	1	file=s:<src>	line=u:0	widget_id=u:1	glyph_count=u:130	fill_pixel_count=u:653528
X	57	-		141000	139125	1
S	58	56	widget::paint_over_children	142000	-	1	file=s:<src>	line=u:0	widget=u:1	type_name=s:FrameFlameGraphPane
X	58	-		143000	250	1
E	-	56	frame::complete	144000	-	1	file=s:<src>	line=u:0	non_blank_pixel_ratio=f:1.0	fill_pixel_count=u:653528	glyph_count=u:130	viewport_pixels=u:480000
X	56	-		145000	169709	1
E	-	49	accesskit::publish	146000	-	1	file=s:<src>	line=u:0	nodes=u:0	frame_no=u:4
X	49	-		147000	173583	1
E	-	-	wake::next	148000	-	0	file=s:<src>	line=u:0	reason=s:timer	delay_ms=u:1999
