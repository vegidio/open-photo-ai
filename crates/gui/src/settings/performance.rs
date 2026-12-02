//! Screen 17b, the Performance page: which processor the AI models run on, one card per processor this machine offers.
//! `gui_tauri`'s `features/settings/PerformancePage.tsx`.
//!
//! **Which** processors exist is the providers report's answer, the one setup produced; what this file adds is their
//! order, names, badges and descriptions, which are presentation. Choosing a card records the choice in the draft and
//! nothing more: nothing in this crate runs a model yet, and the run port reads the processor through [`shown`].

use gpui_kit::component::ActiveTheme;
use gpui_kit::*;
use opai::{ExecutionProvider, SupportedProviders};
use rust_i18n::t;

use super::Settings;
use super::dialog::SettingsDialog;
use crate::ui::{RadioGroup, RadioOption};

/// Every processor this page has a name for, in the order it offers them: the automatic choice, then fastest to
/// slowest, with the CPU last. `gui_tauri`'s `PROCESSORS`.
///
/// Walked rather than [`ExecutionProvider::ALL`], which is what fixes this order without a sort. A provider `rust-sak`
/// adds later is not offered until it is named here, which is the reference's rule too.
const ORDER: [ExecutionProvider; 6] = [
    ExecutionProvider::Auto,
    ExecutionProvider::TensorRt,
    ExecutionProvider::Cuda,
    ExecutionProvider::CoreMl,
    ExecutionProvider::WebGpu,
    ExecutionProvider::Cpu,
];

/// The Recommended badge's text, `#7cc7ff`: the design's own and without a token, a lighter step of the accent that
/// stays legible on the accent's own 14% tint.
const RECOMMENDED_TEXT: u32 = 0x7cc7ff;

/// What this machine is offered: the automatic choice and the CPU always, and between them every accelerator
/// `providers` says it has, in [`ORDER`].
///
/// The CPU is offered whatever the report says: it is what every automatic choice falls back to, so a machine without
/// it could run nothing. With no report at all, only those two are offered. The dialog cannot open before setup has
/// reported, so that case is not reached today, but it is the honest answer for a machine nothing is known about.
pub fn offered(providers: Option<&SupportedProviders>) -> Vec<ExecutionProvider> {
    ORDER
        .into_iter()
        .filter(|processor| match providers {
            _ if matches!(processor, ExecutionProvider::Auto | ExecutionProvider::Cpu) => true,
            Some(providers) => providers.supports(*processor),
            None => false,
        })
        .collect()
}

/// The processor shown, and used, for `stored`: itself while this machine offers it, the automatic choice otherwise.
///
/// Resolved where it is read rather than repaired in the file: a driver missing today may be back tomorrow, and the
/// user's choice comes back with it. Every reader of [`Settings::processor`] goes through this.
pub fn shown(stored: ExecutionProvider, offered: &[ExecutionProvider]) -> ExecutionProvider {
    if offered.contains(&stored) { stored } else { ExecutionProvider::Auto }
}

/// The lowercase id the catalogues key a processor's description by, `gui_tauri`'s spelling.
fn key(processor: ExecutionProvider) -> &'static str {
    match processor {
        ExecutionProvider::Auto => "auto",
        ExecutionProvider::TensorRt => "tensorrt",
        ExecutionProvider::Cuda => "cuda",
        ExecutionProvider::CoreMl => "coreml",
        ExecutionProvider::WebGpu => "webgpu",
        ExecutionProvider::Cpu => "cpu",
    }
}

/// A processor's name: the automatic choice is translated; the others are product names, `PROCESSOR_LABELS`.
fn name(processor: ExecutionProvider) -> String {
    match processor {
        ExecutionProvider::Auto => t!("settings.performance.aiProcessor.auto").to_string(),
        ExecutionProvider::TensorRt => "TensorRT".into(),
        ExecutionProvider::Cuda => "CUDA".into(),
        ExecutionProvider::CoreMl => "CoreML".into(),
        ExecutionProvider::WebGpu => "WebGPU".into(),
        ExecutionProvider::Cpu => "CPU".into(),
    }
}

/// A pill after a card's name, `flex h-5 items-center rounded-full px-1.75 text-[11px] font-medium`.
fn pill(text: String, color: Hsla, fill: Hsla) -> AnyElement {
    div()
        .flex()
        .flex_none()
        .h(px(20.0))
        .items_center()
        .rounded_full()
        .bg(fill)
        .px(px(7.0))
        .text_size(px(11.0))
        .line_height(px(16.5))
        .font_weight(FontWeight::MEDIUM)
        .text_color(color)
        .child(text)
        .into_any_element()
}

/// Recommended on the automatic choice, Experimental on WebGPU, nothing on the rest.
fn badge(processor: ExecutionProvider, cx: &App) -> Option<AnyElement> {
    let theme = cx.theme();
    match processor {
        ExecutionProvider::Auto => Some(pill(
            t!("settings.performance.recommended").to_string(),
            rgb(RECOMMENDED_TEXT).into(),
            theme.primary.opacity(0.14),
        )),
        ExecutionProvider::WebGpu => Some(pill(
            t!("settings.performance.experimental").to_string(),
            theme.warning,
            theme.warning.opacity(0.14),
        )),
        _ => None,
    }
}

/// The page: one card per processor `providers` offers, the one [`shown`] for the draft chosen.
pub fn body(
    draft: &Settings,
    providers: Option<&SupportedProviders>,
    dialog: &WeakEntity<SettingsDialog>,
    cx: &App,
) -> impl IntoElement {
    let offered = offered(providers);
    let options = offered
        .iter()
        .map(|&processor| RadioOption {
            description: Some(
                t!(format!("settings.performance.processor.{}.description", key(processor))).to_string().into(),
            ),
            badge: badge(processor, cx),
            ..RadioOption::new(processor, name(processor))
        })
        .collect();

    // A group announces its options and not what the choice is about, and this page has no row label to borrow.
    RadioGroup::new("settings-processor", options)
        .selected(Some(shown(draft.processor, &offered)))
        .label(t!("settings.performance.aiProcessor.title").to_string())
        .cards()
        .on_change({
            let dialog = dialog.clone();
            move |processor, _, cx| {
                let processor = *processor;
                let _ = dialog.update(cx, |dialog, cx| dialog.edit(|draft| draft.processor = processor, cx));
            }
        })
}

/// A report naming the CPU and the accelerators given.
#[cfg(test)]
pub fn test_report(coreml: bool, cuda: bool, tensorrt: bool, webgpu: bool) -> SupportedProviders {
    SupportedProviders { cpu: true, coreml, cuda, tensorrt, webgpu }
}

#[cfg(test)]
mod tests {
    use opai::ExecutionProvider::{Auto, CoreMl, Cpu, Cuda, TensorRt, WebGpu};

    use super::{ORDER, key, offered, shown};

    use super::test_report as report;

    #[test]
    fn an_rtx_machine_is_offered_auto_tensorrt_cuda_and_the_cpu() {
        assert_eq!(offered(Some(&report(false, true, true, false))), [Auto, TensorRt, Cuda, Cpu]);
    }

    #[test]
    fn a_mac_is_offered_auto_coreml_and_the_cpu_and_webgpu_when_reported() {
        assert_eq!(offered(Some(&report(true, false, false, false))), [Auto, CoreMl, Cpu]);
        assert_eq!(offered(Some(&report(true, false, false, true))), [Auto, CoreMl, WebGpu, Cpu]);
    }

    #[test]
    fn a_cpu_only_machine_and_no_report_are_offered_auto_and_the_cpu() {
        assert_eq!(offered(Some(&report(false, false, false, false))), [Auto, Cpu]);
        assert_eq!(offered(None), [Auto, Cpu]);
    }

    #[test]
    fn the_cpu_is_offered_even_when_the_report_leaves_it_out() {
        let report = opai::SupportedProviders { cpu: false, ..report(true, false, false, false) };
        assert_eq!(offered(Some(&report)), [Auto, CoreMl, Cpu]);
    }

    #[test]
    fn a_stored_processor_the_machine_does_not_offer_is_shown_as_auto() {
        let cpu_only = offered(Some(&report(false, false, false, false)));
        let rtx = offered(Some(&report(false, true, true, false)));

        assert_eq!(shown(Cuda, &cpu_only), Auto);
        assert_eq!(shown(Cuda, &rtx), Cuda);
    }

    #[test]
    fn every_offered_processor_has_a_description_key_in_the_references_spelling() {
        assert_eq!(ORDER.map(key), ["auto", "tensorrt", "cuda", "coreml", "webgpu", "cpu"]);
    }
}
