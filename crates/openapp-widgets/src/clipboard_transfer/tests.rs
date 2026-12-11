use super::*;
use openapp_text::{BytePos, DocCaret, RichDocModel, RichStyle};
use std::cell::Cell;

#[derive(Default)]
struct MemoryTransport {
    text: RefCell<Option<String>>,
    html: RefCell<Option<String>>,
    fail_write: Cell<bool>,
    text_reads: Cell<usize>,
    html_reads: Cell<usize>,
}
impl MemoryTransport {
    fn with(plain: Option<&str>, html: Option<&str>) -> Self {
        Self {
            text: RefCell::new(plain.map(str::to_owned)),
            html: RefCell::new(html.map(str::to_owned)),
            ..Self::default()
        }
    }
}
impl Transport for MemoryTransport {
    fn text(&self) -> Option<String> {
        self.text_reads.set(self.text_reads.get() + 1);
        self.text.borrow().clone()
    }
    fn html(&self) -> Option<String> {
        self.html_reads.set(self.html_reads.get() + 1);
        self.html.borrow().clone()
    }
    fn write(&self, transfer: &TextTransfer) -> Result<(), PlatformError> {
        if self.fail_write.get() {
            return Err(PlatformError::ClipboardAccess {
                message: "injected transport failure".into(),
            });
        }
        *self.text.borrow_mut() = Some(transfer.plain.clone());
        *self.html.borrow_mut() = transfer.html.clone();
        Ok(())
    }
}

fn rich_slice(payload: Rc<dyn Any>) -> DocClipSlice {
    let mut doc = RichDocModel::new();
    doc.push_paragraph("A", RichStyle::plain().with_bold(true));
    doc.insert_object(
        DocCaret {
            block: 0,
            pos: BytePos(1),
        },
        payload,
    );
    doc.push_page_break();
    doc.push_paragraph("B", RichStyle::plain());
    doc.slice_in_range(
        DocCaret {
            block: 0,
            pos: BytePos(0),
        },
        DocCaret {
            block: 2,
            pos: BytePos(1),
        },
    )
}
fn transfer(slice: &DocClipSlice) -> TextTransfer {
    TextTransfer::from_doc_slice(slice, |_| "image".to_owned())
}
fn rich(content: Option<PasteContent>) -> DocClipSlice {
    match content {
        Some(PasteContent::Rich(slice)) => *slice,
        _ => panic!("expected rich document import"),
    }
}

#[test]
fn plain_policy_ignores_html_and_preserves_editor_owned_newline_rules() {
    let transport = MemoryTransport::with(Some("café\r\n🦀\rnext"), Some("<b>other</b>"));
    assert_eq!(
        read_plain_from(&transport).as_deref(),
        Some("café\r\n🦀\rnext")
    );
    assert_eq!(transport.text_reads.get(), 1);
    assert_eq!(transport.html_reads.get(), 0);
    let html_only = MemoryTransport::with(None, Some("<b>rich</b>"));
    assert_eq!(read_plain_from(&html_only), None);
}

#[test]
fn styled_snapshot_reads_formats_once_and_uses_existing_rich_codec() {
    let transport = MemoryTransport::with(Some("fallback"), Some("<b>café 🦀</b>"));
    let snapshot = read_transfer(&transport).unwrap();
    let imported = snapshot.to_styled_string();
    assert_eq!(imported.as_str(), "café 🦀");
    let exported = TextTransfer::from_styled_string(&imported);
    assert!(exported.to_doc_slice().has_styling());
    assert_eq!(transport.text_reads.get(), 1);
    assert_eq!(transport.html_reads.get(), 1);
}

#[test]
fn empty_html_uses_codec_plain_fallback() {
    let transport = MemoryTransport::with(Some("Unicode 🦀"), Some(""));
    let snapshot = read_transfer(&transport).unwrap();
    assert_eq!(snapshot.to_styled_string().as_str(), "Unicode 🦀");
    assert_eq!(read_transfer(&MemoryTransport::default()), None);
}

#[test]
fn document_plain_fallback_normalizes_crlf_and_bare_cr() {
    let transport = MemoryTransport::with(Some("café\r\n🦀\rnext"), None);
    match read_document_from(&transport, &RefCell::new(None)) {
        Some(PasteContent::Plain(text)) => assert_eq!(text, "café\n🦀\nnext"),
        _ => panic!("expected normalized plain document fallback"),
    }
}

#[test]
fn exact_document_carrier_preserves_object_identity_styles_and_breaks() {
    let transport = MemoryTransport::default();
    let carrier = RefCell::new(None);
    let payload: Rc<dyn Any> = Rc::new(42_u32);
    let slice = rich_slice(payload.clone());
    assert!(slice.has_breaks());
    write_to(&transport, &carrier, &transfer(&slice), Some(slice)).unwrap();
    let imported = rich(read_document_from(&transport, &carrier));
    assert!(Rc::ptr_eq(imported.payloads().next().unwrap(), &payload));
    assert!(imported.has_styling());
    assert!(imported.has_breaks());
}

#[test]
fn same_plain_text_with_changed_html_cannot_revive_document_objects() {
    let transport = MemoryTransport::default();
    let carrier = RefCell::new(None);
    let slice = rich_slice(Rc::new(1_u32));
    write_to(&transport, &carrier, &transfer(&slice), Some(slice)).unwrap();
    *transport.html.borrow_mut() = Some("<i>external</i>".to_owned());
    let imported = rich(read_document_from(&transport, &carrier));
    assert_eq!(imported.text(), "external");
    assert!(!imported.has_objects());
}

#[test]
fn changed_plain_text_with_same_html_cannot_revive_document_objects() {
    let transport = MemoryTransport::default();
    let carrier = RefCell::new(None);
    let slice = rich_slice(Rc::new(1_u32));
    write_to(&transport, &carrier, &transfer(&slice), Some(slice)).unwrap();
    *transport.text.borrow_mut() = Some("external".to_owned());
    assert!(!rich(read_document_from(&transport, &carrier)).has_objects());
}

#[test]
fn failed_write_returns_error_and_cannot_publish_replacement_identity() {
    let transport = MemoryTransport::default();
    let carrier = RefCell::new(None);
    let original: Rc<dyn Any> = Rc::new(1_u32);
    let slice = rich_slice(original.clone());
    write_to(&transport, &carrier, &transfer(&slice), Some(slice)).unwrap();
    let replacement: Rc<dyn Any> = Rc::new(2_u32);
    let slice = rich_slice(replacement.clone());
    transport.fail_write.set(true);
    assert!(write_to(&transport, &carrier, &transfer(&slice), Some(slice)).is_err());
    let imported = rich(read_document_from(&transport, &carrier));
    assert!(Rc::ptr_eq(imported.payloads().next().unwrap(), &original));
    assert!(!Rc::ptr_eq(
        imported.payloads().next().unwrap(),
        &replacement
    ));
}

#[test]
fn successful_non_document_write_retires_identity_even_for_matching_bytes() {
    let transport = MemoryTransport::default();
    let carrier = RefCell::new(None);
    let slice = rich_slice(Rc::new(1_u32));
    let bytes = transfer(&slice);
    write_to(&transport, &carrier, &bytes, Some(slice)).unwrap();
    write_to(&transport, &carrier, &bytes, None).unwrap();
    assert!(!rich(read_document_from(&transport, &carrier)).has_objects());
    write_to(&transport, &carrier, &TextTransfer::plain("plain"), None).unwrap();
    assert!(
        transport.html.borrow().is_none(),
        "plain copies clear stale HTML"
    );
}

#[test]
fn document_empty_html_falls_through_to_advertised_plain_text() {
    for html in ["", "<span></span>"] {
        let transport = MemoryTransport::with(Some("fallback 🦀\r\nnext"), Some(html));
        match read_document_from(&transport, &RefCell::new(None)) {
            Some(PasteContent::Plain(text)) => assert_eq!(text, "fallback 🦀\nnext"),
            other => panic!("empty HTML lost the plain fallback: {other:?}"),
        }
        assert_eq!(transport.text_reads.get(), 1);
        assert_eq!(transport.html_reads.get(), 1);
    }
}

#[test]
fn document_atomic_range_keeps_table_content_and_embed_payload() {
    let transport = MemoryTransport::default();
    let carrier = RefCell::new(None);
    let mut source = RichDocModel::new();
    source.push_paragraph("lead", RichStyle::plain());
    source.push_table(1, 1);
    let addr = openapp_model::CellAddr::new(0, 0);
    assert!(source.set_table_cell(
        1,
        addr,
        openapp_text::StyledParagraphCell::with_text("cell 🦀", RichStyle::plain().with_bold(true))
    ));
    let payload: Rc<dyn Any> = Rc::new(91_u32);
    source.push_embed(payload.clone());
    source.push_paragraph("tail", RichStyle::plain());
    let slice = source.slice_in_range(
        DocCaret::start(),
        DocCaret {
            block: 3,
            pos: BytePos(4),
        },
    );
    let transfer = transfer(&slice);
    write_to(&transport, &carrier, &transfer, Some(slice)).unwrap();
    let imported = rich(read_document_from(&transport, &carrier));
    let mut target = RichDocModel::new();
    target.insert_slice(DocCaret::start(), &imported);
    let table = (0..target.block_count())
        .find_map(|i| target.block(i).as_table())
        .expect("table structure survives paste");
    assert_eq!(table.cell(addr).unwrap().flat_text(), "cell 🦀");
    let embed = (0..target.block_count())
        .find_map(|i| target.block(i).as_embed())
        .expect("embed survives paste");
    assert!(
        Rc::ptr_eq(embed.payload(), &payload),
        "opaque payload identity survives the matching carrier"
    );
    assert_eq!(target.full_text(), source.full_text());
    assert!(source.set_table_cell(
        1,
        addr,
        openapp_text::StyledParagraphCell::with_text("changed", RichStyle::plain())
    ));
    let table = (0..target.block_count())
        .find_map(|i| target.block(i).as_table())
        .unwrap();
    assert_eq!(
        table.cell(addr).unwrap().flat_text(),
        "cell 🦀",
        "pasted grid owns an independent content snapshot"
    );
}

#[test]
fn paste_of_a_terminal_atomic_returns_the_editable_caret_after_it() {
    let mut source = RichDocModel::new();
    source.push_paragraph("lead", RichStyle::plain());
    source.push_embed(Rc::new(7_u32));
    let slice = source.slice_in_range(
        DocCaret::start(),
        DocCaret {
            block: source.block_count(),
            pos: BytePos(0),
        },
    );
    let mut target = RichDocModel::new();
    let after = target.insert_slice(DocCaret::start(), &slice);
    assert!(
        target.block(after.block).as_paragraph().is_some(),
        "paste returns an editable position"
    );
    assert!(
        target.block(after.block - 1).as_embed().is_some(),
        "position follows the native atomic payload"
    );
    target.insert_text(after, "after");
    assert_eq!(
        target.full_text(),
        "lead\n\nafter",
        "typing must not jump backward before the pasted atomic"
    );
}
