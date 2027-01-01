//! The focused field via UI Automation.

use windows::core::Interface;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationElement, IUIAutomationTextPattern,
    IUIAutomationTextRange, IUIAutomationValuePattern, TextPatternRangeEndpoint_End,
    TextPatternRangeEndpoint_Start, TextUnit_Character, UIA_TextPatternId, UIA_ValuePatternId,
};

use super::MAX_CHARS;

/// COM on this thread. Balances `CoInitializeEx` on every exit.
pub struct ComScope;

impl ComScope {
    pub fn enter() -> Option<Self> {
        // SAFETY: paired with the `CoUninitialize` in `drop`.
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
            .is_ok()
            .then_some(Self)
    }
}

impl Drop for ComScope {
    fn drop(&mut self) {
        // SAFETY: only constructed after a successful `CoInitializeEx`.
        unsafe { CoUninitialize() };
    }
}

/// The element with the keyboard's focus. COM must be up on this thread.
pub fn focused_element() -> windows::core::Result<IUIAutomationElement> {
    // SAFETY: plain COM calls; every interface is released when dropped.
    unsafe {
        let automation: IUIAutomation =
            CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
        automation.GetFocusedElement()
    }
}

pub struct Field {
    // Released before COM goes: fields drop in order.
    element: IUIAutomationElement,
    /// Where reading starts in a long text, such as all a terminal has scrolled
    /// by: fixed, so that every read starts at the same word.
    start: Option<IUIAutomationTextRange>,
    _com: ComScope,
}

impl Field {
    /// The first call to a Chromium app only wakes its accessibility and finds
    /// the window instead of the field, so a caller asks again.
    pub fn focused() -> Option<Self> {
        let com = ComScope::enter()?;
        let element = focused_element().ok()?;
        // SAFETY: a plain query on a live element.
        let secret = unsafe { element.CurrentIsPassword() }.ok()?.as_bool();
        if secret {
            return None;
        }
        let start = long_text_start(&element).ok().flatten();
        Some(Self {
            element,
            start,
            _com: com,
        })
    }

    /// Its whole text; `None` once the field is gone.
    pub fn text(&self) -> Option<String> {
        self.document().or_else(|_| self.value()).ok()
    }

    fn document(&self) -> windows::core::Result<String> {
        // SAFETY: plain COM calls; every interface is released when dropped.
        unsafe {
            let text = whole_text(&self.element)?;
            if let Some(start) = &self.start {
                text.MoveEndpointByRange(
                    TextPatternRangeEndpoint_Start,
                    start,
                    TextPatternRangeEndpoint_Start,
                )?;
            }
            Ok(text.GetText(-1)?.to_string())
        }
    }

    fn value(&self) -> windows::core::Result<String> {
        // SAFETY: as in `document`.
        unsafe {
            let pattern: IUIAutomationValuePattern =
                self.element.GetCurrentPattern(UIA_ValuePatternId)?.cast()?;
            Ok(pattern.CurrentValue()?.to_string())
        }
    }
}

fn whole_text(element: &IUIAutomationElement) -> windows::core::Result<IUIAutomationTextRange> {
    // SAFETY: plain COM calls; every interface is released when dropped.
    unsafe {
        let pattern: IUIAutomationTextPattern =
            element.GetCurrentPattern(UIA_TextPatternId)?.cast()?;
        pattern.DocumentRange()
    }
}

/// [`MAX_CHARS`] before the end of a text longer than that.
fn long_text_start(
    element: &IUIAutomationElement,
) -> windows::core::Result<Option<IUIAutomationTextRange>> {
    let text = whole_text(element)?;
    // SAFETY: as in `whole_text`.
    unsafe {
        if text.GetText(MAX_CHARS + 1)?.len() <= MAX_CHARS as usize {
            return Ok(None);
        }
        text.MoveEndpointByRange(
            TextPatternRangeEndpoint_Start,
            &text,
            TextPatternRangeEndpoint_End,
        )?;
        text.MoveEndpointByUnit(
            TextPatternRangeEndpoint_Start,
            TextUnit_Character,
            -MAX_CHARS,
        )?;
    }
    Ok(Some(text))
}
