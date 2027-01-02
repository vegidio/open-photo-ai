//! The settings column: the filename, where to save, overwriting, the format, the quality, and the metadata and its
//! location, over the buttons.

use super::*;

impl ExportDialog {
    /// The right column: the filename, where to save, overwriting, the format, the quality and the metadata, over the
    /// buttons.
    pub(super) fn settings_column(
        &self,
        rows: &[(usize, PathBuf, RowFacts)],
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let choices = settings::export_choices(cx);
        let border = cx.theme().border;

        let body = div()
            .id("export-settings-body")
            .track_scroll(&self.settings_scroll)
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .size_full()
            .gap(px(14.0))
            .child(self.filename_card(cx))
            .child(self.save_to_card(&choices, cx))
            .child(self.format_card(&choices, rows, cx))
            .child(self.metadata_card(&choices, cx));

        div()
            .debug_selector(|| "export-settings".into())
            .flex()
            .flex_col()
            .flex_none()
            .w(COLUMN)
            .gap(px(14.0))
            .p_4()
            .border_l_1()
            .border_color(border)
            .bg(rgb(COLUMN_SURFACE))
            .child(
                div()
                    .text_size(TEXT_13)
                    .line_height(LINE_13)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t!("export.settings.title").to_string()),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(body)
                    .child(div().absolute().inset_0().child(Scrollbar::vertical(&self.settings_scroll))),
            )
            .child(self.footer(cx))
    }

    /// The prefix and suffix boxes.
    fn filename_card(&self, cx: &App) -> Div {
        let running = self.is_running();
        card(cx).child(caption(t!("export.settings.filename.title").to_string(), cx)).child(
            div()
                .flex()
                .gap_2()
                .child(
                    div().flex_1().min_w_0().debug_selector(|| "export-prefix".into()).child(
                        Input::new("export-prefix", &self.prefix)
                            .disabled(running)
                            .field()
                            .label(t!("export.settings.filename.prefix").to_string()),
                    ),
                )
                .child(
                    div().flex_1().min_w_0().debug_selector(|| "export-suffix".into()).child(
                        Input::new("export-suffix", &self.suffix)
                            .disabled(running)
                            .field()
                            .label(t!("export.settings.filename.suffix").to_string()),
                    ),
                ),
        )
    }

    /// Where to save, whether an export may replace a file, and the note saying what happens to a name that is taken.
    fn save_to_card(&self, choices: &ExportChoices, cx: &mut Context<Self>) -> Div {
        let this = cx.entity().downgrade();
        let running = self.is_running();
        let theme = cx.theme();
        let (warning, dim, primary) = (theme.warning, cx.app_theme().foreground_dim, theme.primary);

        let location_items = vec![
            SelectItem {
                value: Location::Original,
                label: t!("export.settings.location.original").to_string().into(),
                separator_before: false,
            },
            SelectItem {
                value: Location::Browse,
                label: t!("export.settings.location.browse").to_string().into(),
                separator_before: false,
            },
        ];
        let location = Select::new("export-location", location_items)
            .disabled(running)
            .size(size(CARD_INNER, SELECT_HEIGHT))
            .padding_x(FIELD_PADDING)
            .popper()
            .selected(Some(Location::Original))
            .shown(choices.folder.as_ref().map(|folder| folder.to_string_lossy().into_owned()))
            .label(t!("export.settings.location.title").to_string())
            .on_change(move |location, _, cx| {
                let _ = this.update(cx, |this, cx| this.choose_location(*location, cx));
            });

        let overwrite = choices.overwrite;
        let (note, note_color, note_selector) = if overwrite {
            (t!("export.settings.filename.sameLocationOverwrite"), warning, "export-note-overwrite")
        } else {
            (t!("export.settings.filename.sameLocationRename"), dim, "export-note-rename")
        };
        card(cx)
            .child(caption(t!("export.settings.location.title").to_string(), cx))
            .child(location)
            // The words are part of the switch's hit area.
            .child(
                div()
                    .id("export-overwrite-row")
                    .debug_selector(|| "export-overwrite-row".into())
                    .mt(px(2.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .when(!running, |row| {
                        row.on_click(move |_, _, cx| {
                            settings::update_export(cx, |choices| choices.overwrite = !overwrite)
                        })
                    })
                    .child(
                        div()
                            .text_size(TEXT_13)
                            .line_height(LINE_13)
                            .child(t!("export.settings.filename.allowOverwrite").to_string()),
                    )
                    .child(
                        div().debug_selector(|| "export-overwrite".into()).child(
                            Switch::new("export-overwrite")
                                .disabled(running)
                                .checked(overwrite)
                                .on_color(primary)
                                .label(t!("export.settings.filename.allowOverwrite").to_string())
                                .on_change(|on, _, cx| settings::update_export(cx, |choices| choices.overwrite = *on)),
                        ),
                    ),
            )
            .child(
                div()
                    .debug_selector(move || note_selector.into())
                    .text_xs()
                    .line_height(px(18.0))
                    .text_color(note_color)
                    .child(note.to_string()),
            )
    }

    /// The format, and the quality where one lossy format stands for the whole queue.
    fn format_card(&self, choices: &ExportChoices, rows: &[(usize, PathBuf, RowFacts)], cx: &App) -> Div {
        let running = self.is_running();
        let theme = cx.theme();
        let (muted, input, mono) = (theme.muted_foreground, theme.input, theme.mono_font_family.clone());

        let formats = std::iter::once(FormatChoice::Preserve)
            .chain(ExportFormat::ALL.into_iter().map(FormatChoice::Format))
            .map(|choice| SelectItem { value: choice, label: format_label(choice).into(), separator_before: false })
            .collect();
        let format = Select::new("export-format", formats)
            .disabled(running)
            .size(size(FORMAT_WIDTH, SELECT_HEIGHT))
            .padding_x(FIELD_PADDING)
            .popper()
            .selected(Some(choices.format))
            .label(t!("export.settings.format.title").to_string())
            .on_change(|choice, _, cx| {
                let choice = *choice;
                settings::update_export(cx, |choices| choices.format = choice);
            });

        let quality = queue::queue_quality(rows.iter().map(|(_, _, facts)| facts.format)).and_then(|format| {
            let slider = self.sliders.get(&format)?;
            // The draft's, or the format's published starting value. The slider agrees with it without being told: it
            // was seeded from the same value, and only it writes that format's draft. Nothing is set on it here, since
            // updating another entity while drawing would schedule a second draw.
            let value = settings::export::quality_for(&self.draft, format)?;
            Some(
                div()
                    .debug_selector(|| "export-quality".into())
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(caption(t!("export.settings.quality.title").to_string(), cx))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .w(FORMAT_WIDTH)
                            .gap(px(10.0))
                            .child(
                                div().flex_1().child(
                                    Slider::new(&slider.state)
                                        .disabled(running)
                                        .track(input)
                                        .focus(&slider.focus)
                                        .label(t!("export.settings.quality.title").to_string()),
                                ),
                            )
                            .child(
                                div()
                                    .w(px(24.0))
                                    .text_right()
                                    .font_family(mono)
                                    .text_size(TEXT_13)
                                    .line_height(LINE_13)
                                    .text_color(muted)
                                    .child(value.to_string()),
                            ),
                    ),
            )
        });

        card(cx)
            .debug_selector(|| "export-format-card".into())
            .gap(px(10.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(caption(t!("export.settings.format.title").to_string(), cx))
                    .child(format),
            )
            .children(quality)
    }

    /// Whether each file keeps its source's metadata, and, below, whether what it keeps leaves out the location: the
    /// shape of Lightroom Classic's export. The colour profile is kept either way, so neither offers it. The checkbox
    /// is unavailable, and shown unchecked, while nothing is kept; its own choice is remembered for when something is.
    fn metadata_card(&self, choices: &ExportChoices, cx: &App) -> Div {
        let running = self.is_running();
        let items = MetadataChoice::ALL
            .into_iter()
            .map(|choice| SelectItem { value: choice, label: metadata_label(choice).into(), separator_before: false })
            .collect();
        let metadata = Select::new("export-metadata", items)
            .disabled(running)
            .size(size(CARD_INNER, SELECT_HEIGHT))
            .padding_x(FIELD_PADDING)
            .popper()
            .selected(Some(choices.metadata))
            .label(t!("export.settings.metadata.title").to_string())
            .on_change(|choice, _, cx| {
                let choice = *choice;
                settings::update_export(cx, |choices| choices.metadata = choice);
            });

        let keeping = choices.metadata == MetadataChoice::Keep;
        let removing = keeping && choices.remove_location;
        // The label is the checkbox's own, so a press on it operates the checkbox, as the drawer's Select all does.
        let location = Checkbox::new("export-remove-location")
            .debug_selector(|| "export-remove-location".into())
            .state(if removing { CheckboxState::Checked } else { CheckboxState::Unchecked })
            .text(t!("export.settings.metadata.removeLocation").to_string())
            .disabled(running || !keeping)
            .gap_2()
            .h_8()
            .text_size(TEXT_13)
            .on_change(|on, _, cx| {
                let on = *on;
                settings::update_export(cx, |choices| choices.remove_location = on);
            });

        card(cx)
            .debug_selector(|| "export-metadata-card".into())
            .child(caption(t!("export.settings.metadata.title").to_string(), cx))
            .child(metadata)
            .child(location)
    }

    /// The two footer buttons for the batch's phase: Cancel and Save before it, Abort and an unavailable Save while it
    /// runs, Close and Export again once it ended.
    fn footer(&self, cx: &mut Context<Self>) -> Div {
        let this = cx.entity().downgrade();
        // Each footer button: its id, its label, whether it is the secondary one, whether it is unavailable, and what
        // it does.
        let button = |id: &'static str,
                      label: String,
                      secondary: bool,
                      disabled: bool,
                      act: fn(&mut Self, &mut Context<Self>)| {
            let this = this.clone();
            div().flex_1().debug_selector(move || id.into()).child(
                Button::new(id)
                    .when(secondary, |button| button.variant(ButtonVariant::Secondary))
                    .disabled(disabled)
                    .h_9()
                    .w_full()
                    .label(label)
                    .on_click(move |_, _, cx| {
                        let _ = this.update(cx, act);
                    }),
            )
        };
        let (left, right) = match self.batch.phase() {
            Phase::Idle => (
                button("export-cancel", t!("common.cancel").to_string(), true, false, Self::dismiss),
                button("export-save", t!("common.save").to_string(), false, false, Self::save),
            ),
            Phase::Running => (
                button("export-abort", t!("export.settings.abort").to_string(), true, false, Self::abort),
                button("export-save", t!("common.save").to_string(), false, true, Self::save),
            ),
            Phase::Ended => (
                button("export-close-button", t!("common.close").to_string(), true, false, Self::dismiss),
                button("export-again", t!("export.settings.exportAgain").to_string(), true, false, Self::export_again),
            ),
        };
        div().flex().flex_none().gap(px(10.0)).child(left).child(right)
    }
}

/// A card of the column: its controls stacked, inside a 1px border at the large radius.
fn card(cx: &App) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_2()
        .p_3()
        .rounded(RADIUS_LG)
        .border_1()
        .border_color(cx.theme().border)
}

/// A card's caption, in the dim foreground at the extra-small size.
fn caption(text: String, cx: &App) -> Div {
    div().text_xs().line_height(LINE_XS).text_color(cx.app_theme().foreground_dim).child(text)
}

/// What a metadata choice reads as in the metadata select.
fn metadata_label(choice: MetadataChoice) -> String {
    match choice {
        MetadataChoice::Keep => t!("export.settings.metadata.keep").to_string(),
        MetadataChoice::None => t!("export.settings.metadata.none").to_string(),
    }
}

/// What a format choice reads as in the format select: JPEG is `JPG`, as the design spells it, every other format its
/// name in upper case, and Preserve its translation.
fn format_label(choice: FormatChoice) -> String {
    match choice {
        FormatChoice::Preserve => t!("export.settings.format.preserve").to_string(),
        FormatChoice::Format(ExportFormat::Jpeg) => "JPG".to_owned(),
        FormatChoice::Format(format) => format.name().to_uppercase(),
    }
}
