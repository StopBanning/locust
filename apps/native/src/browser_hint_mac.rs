//! App-owned mirror of FileViewer's Rune status label. A child WKWebView sits above the Rune layer, so the
//! label has to be a sibling of that view to cover it. It is not a child of the untrusted document.
use crate::file_view_page::PointHint;
use objc2::{AnyThread, MainThreadMarker, MainThreadOnly, define_class, msg_send, rc::Retained, runtime::AnyObject};
use objc2_app_kit::{NSMutableParagraphStyle, NSAccessibility, NSColor, NSFont, NSFontAttributeName,
    NSForegroundColorAttributeName, NSLineBreakMode, NSParagraphStyleAttributeName, NSTextField, NSView,
    NSVisualEffectBlendingMode, NSVisualEffectMaterial, NSVisualEffectView, NSWindowOrderingMode};
use objc2_core_foundation::{CFData, CFNumber, CFRetained};
use objc2_core_graphics::{CGDataProvider, CGFont};
use objc2_core_text::CTFont;
use objc2_foundation::{NSAttributedString, NSDictionary, NSPoint, NSRect, NSSize, NSString};

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "LocustFileViewerPassThroughHint"]
    struct PointerTransparent;
    impl PointerTransparent {
        // shell.css:21229: pointer-events:none. Returning nil for the whole subtree (including the label)
        // lets NSView continue hit testing siblings, so every coordinate stays pointable in WKWebView.
        #[unsafe(method_id(hitTest:))]
        fn hit_test(&self, _point: NSPoint) -> Option<Retained<NSView>> { None }
    }
);

pub(super) struct Overlay {
    view: Retained<PointerTransparent>,
    label: Retained<NSTextField>,
    frost: Retained<NSVisualEffectView>,
    tint: Retained<NSView>,
    attached_to: u64,
    last: Option<(PointHint, NSRect)>,
}

impl Overlay {
    pub(super) fn new(mtm: MainThreadMarker) -> Self {
        // SAFETY: allocate and initialize the NSView subclass on the main AppKit thread.
        let view: Retained<PointerTransparent> = unsafe { msg_send![PointerTransparent::alloc(mtm), initWithFrame: NSRect::ZERO] };
        let label = NSTextField::labelWithString(&NSString::new(), mtm);
        label.setMaximumNumberOfLines(0);
        label.setLineBreakMode(NSLineBreakMode::ByWordWrapping);
        // The Rune status underneath continues to own the accessible text.
        label.setAccessibilityElement(false);
        view.setAccessibilityElement(false);
        view.setWantsLayer(true);
        // WebKit is a sibling above Rune's renderer. Sample the window behind this native hint.
        let frost = NSVisualEffectView::initWithFrame(NSVisualEffectView::alloc(mtm), NSRect::ZERO);
        frost.setBlendingMode(NSVisualEffectBlendingMode::WithinWindow);
        frost.setMaterial(NSVisualEffectMaterial::Popover);
        frost.setWantsLayer(true);
        let tint = NSView::initWithFrame(NSView::alloc(mtm), NSRect::ZERO);
        tint.setWantsLayer(true);
        frost.addSubview(&tint);
        view.addSubview(&frost);
        view.addSubview(&label);
        Self { view, label, frost, tint, attached_to: 0, last: None }
    }

    pub(super) fn hide(&self) { self.view.setHidden(true); }
    pub(super) fn unmount(&self) { self.view.removeFromSuperview(); }

    pub(super) fn show(&mut self, parent: &NSView, page: &NSView, page_id: u64, paint: &PointHint) {
        // Position above this page, not above other windows, and redo the order when Reload remounts it.
        // SAFETY: reading the view's own superview on the main thread, which `show` runs on.
        if self.attached_to != page_id || unsafe { self.view.superview() }.is_none() {
            self.view.removeFromSuperview();
            parent.addSubview_positioned_relativeTo(&self.view, NSWindowOrderingMode::Above, Some(page));
            super::over_the_drawing(&self.view, super::HINT_Z);
            self.attached_to = page_id;
        }
        let [x, y, w, h] = paint.rect.map(f64::from);
        let top = if parent.isFlipped() { y } else { parent.bounds().size.height - y - h };
        let rect = NSRect::new(NSPoint::new(x, top), NSSize::new(w, h));
        if self.last.as_ref().is_none_or(|(previous, frame)| previous != paint || *frame != rect) {
            self.view.setFrame(rect);
            let px = f64::from(paint.horizontal) + 1.;
            let py = f64::from(paint.vertical) + 1.;
            self.label.setFrame(NSRect::new(NSPoint::new(px, py), NSSize::new((w - 2. * px).max(0.), (h - 2. * py).max(0.))));
            self.paint_words(paint);
            self.frost.setHidden(!paint.frosted);
            if paint.frosted {
                self.frost.setFrame(self.view.bounds());
                self.tint.setFrame(self.frost.bounds());
                if let Some(layer) = self.frost.layer() {
                    layer.setCornerRadius(paint.radius.into());
                    layer.setMasksToBounds(true);
                }
                if let Some(layer) = self.tint.layer() {
                    layer.setBackgroundColor(Some(&nscolor(paint.fill).CGColor()));
                }
            }
            if let Some(layer) = self.view.layer() {
                layer.setCornerRadius(paint.radius.into());
                layer.setBorderWidth(1.);
                let ground = if paint.frosted { rune::Color::TRANSPARENT } else { paint.fill };
                layer.setBackgroundColor(Some(&nscolor(ground).CGColor()));
                layer.setBorderColor(Some(&nscolor(paint.edge).CGColor()));
                if let Some(shadow) = paint.shadow {
                    layer.setShadowColor(Some(&nscolor(shadow.color).CGColor()));
                    layer.setShadowOpacity(1.);
                    layer.setShadowRadius(f64::from(shadow.blur) / 2.);
                    let dy = if self.view.isFlipped() { shadow.y } else { -shadow.y };
                    layer.setShadowOffset(NSSize::new(shadow.x.into(), dy.into()));
                }
            }
            self.last = Some((paint.clone(), rect));
        }
        self.view.setHidden(false);
    }

    fn paint_words(&self, paint: &PointHint) {
        let line_height = f64::from(paint.size * crate::look::type_::LEADING);
        let leading = NSMutableParagraphStyle::new();
        leading.setMinimumLineHeight(line_height);
        leading.setMaximumLineHeight(line_height);
        leading.setLineBreakMode(NSLineBreakMode::ByWordWrapping);
        let ink = nscolor(paint.ink);
        let font = app_font(paint.size.into());
        // SAFETY: CoreText owns a font for the duration of this call, bridged to NSFont by AppKit.
        // NSDictionary retains each accepted attribute; its keys are AppKit's NSAttributedString keys.
        let said = unsafe {
            let mut keys = vec![NSForegroundColorAttributeName, NSParagraphStyleAttributeName];
            let mut values: Vec<&AnyObject> = vec![&ink, &leading];
            if let Some(font) = &font {
                let font = &*CFRetained::as_ptr(font).as_ptr().cast::<NSFont>();
                keys.push(NSFontAttributeName);
                values.push(font);
            }
            let attrs = NSDictionary::from_slices(&keys, &values);
            NSAttributedString::initWithString_attributes(NSAttributedString::alloc(), &NSString::from_str(&paint.words), Some(&attrs))
        };
        self.label.setAttributedStringValue(&said);
    }

}

fn nscolor(ink: rune::Color) -> Retained<NSColor> {
    NSColor::colorWithSRGBRed_green_blue_alpha(rune::color::srgb_encode(ink.r).into(),
        rune::color::srgb_encode(ink.g).into(), rune::color::srgb_encode(ink.b).into(), ink.a.into())
}

fn app_font(size: f64) -> Option<CFRetained<CTFont>> {
    // The same bundled body face; no registration into the machine or editing of fonts.
    let data = CFData::from_static_bytes(crate::look::FONTS[0]);
    let provider = CGDataProvider::with_cf_data(Some(&data))?;
    let glyphs = CGFont::with_data_provider(&provider)?;
    // SAFETY: all descriptors are from the bundled font; null matrices request the identity.
    Some(unsafe {
        let font = CTFont::with_graphics_font(&glyphs, size, std::ptr::null(), None);
        let axis = CFNumber::new_i32(i32::from_be_bytes(*b"wght"));
        let regular = font.font_descriptor().copy_with_variation(&axis, crate::look::type_::BODY.weight.into());
        font.copy_with_attributes(size, std::ptr::null(), Some(&regular))
    })
}
