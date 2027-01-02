//! The setup dialog's model and the rules it is drawn by, free of GPUI.
//!
//! The rules: the size-weighted overall figure, the installed count, a row's settled state and the hand-off that keeps
//! a finished row in its working label until the next one starts.

/// What a row of the setup dialog says about its component, including the one state no component reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowState {
    /// It was already on disk, or this launch finished installing it.
    Installed,
    /// Bytes are arriving over the network.
    Downloading,
    /// The archive is being expanded.
    Extracting,
    /// The plan named it and nothing has reported about it yet. Never reported: it is the state of a row before its
    /// first report.
    Queued,
}

impl RowState {
    /// The state for `phase`, and [`RowState::Downloading`] for a phase this crate does not know: `Phase` is
    /// `#[non_exhaustive]`, and a new phase is a new kind of work, so drawing it as work is the safe direction.
    pub fn of(phase: opai::Phase) -> Self {
        match phase {
            opai::Phase::AlreadyInstalled => Self::Installed,
            opai::Phase::Downloading => Self::Downloading,
            opai::Phase::Extracting => Self::Extracting,
            _ => Self::Downloading,
        }
    }
}

/// One component the dialog draws: its name, its published size and where it has got to.
#[derive(Debug, Clone, PartialEq)]
pub struct SetupRow {
    /// `Dependency::as_str()`: both the row's key and its label, untranslated.
    pub name: String,
    /// The published size in bytes, from the plan.
    pub size: u64,
    /// The state it last reported, or [`RowState::Queued`] before its first report.
    pub state: RowState,
    /// `0..=1`. Zero for a row that has reported nothing.
    pub fraction: f64,
}

impl SetupRow {
    /// A plan row before it has reported anything.
    pub fn queued(name: impl Into<String>, size: u64) -> Self {
        Self { name: name.into(), size, state: RowState::Queued, fraction: 0.0 }
    }
}

/// Where the application's start-up has got to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Status {
    /// Nothing has reported work yet: no initialization, or one with nothing to install so far.
    #[default]
    Idle,
    /// The user is being asked where to keep the files. The location screen is up.
    Choosing,
    /// A component has reported work. The dialog is up.
    Running,
    /// Initialization succeeded. Final for the life of the process.
    Ready,
    /// The last attempt failed. The dialog stays up.
    Failed,
}

impl Status {
    /// Whether the setup dialog, or the location screen before it, is drawn.
    pub fn shows_dialog(self) -> bool {
        matches!(self, Self::Choosing | Self::Running | Self::Failed)
    }
}

/// `Σ(sizeᵢ × fractionᵢ) / Σ(sizeᵢ)` over every row, and 0 for no rows (or rows with no size).
///
/// Weighted by size rather than by count, because the components differ in size by more than an order of magnitude: a
/// count-driven bar would sit still through a large download and then jump.
pub fn overall(rows: &[SetupRow]) -> f64 {
    let total: u64 = rows.iter().map(|row| row.size).sum();
    if total == 0 {
        return 0.0;
    }

    rows.iter().map(|row| row.size as f64 * row.fraction).sum::<f64>() / total as f64
}

/// How many components are finished, out of every component the plan named - including those already on disk.
pub fn installed_count(rows: &[SetupRow]) -> usize {
    rows.iter().filter(|row| is_finished(row)).count()
}

/// Whether this state has work in flight, and so a track of its own.
pub fn is_working(state: RowState) -> bool {
    matches!(state, RowState::Downloading | RowState::Extracting)
}

/// Whether this row finished, whatever it was doing when it did.
///
/// The fraction rather than the state: a component that installs never reports `Installed` - that is
/// `Phase::AlreadyInstalled`, sent only for one already on disk. One that downloads comes to rest on `Extracting` at a
/// fraction of exactly 1.
fn is_finished(row: &SetupRow) -> bool {
    row.fraction >= 1.0
}

/// What a component **ended up in**: [`RowState::Installed`] once it finished, its reported state otherwise.
pub fn settled(row: &SetupRow) -> RowState {
    if is_finished(row) { RowState::Installed } else { row.state }
}

/// The state a row is drawn in **while the install is running**.
///
/// [`settled`], except that a finished row keeps its reported working state while every row after it is still queued,
/// which is the gap in which the core library is between components. Both rows then change in the same report: this
/// one becomes `Installed` as the next becomes `Downloading`. The last row has nothing to hand over to, so it is settled as
/// soon as it finishes.
///
/// `index` is the row's position in `rows`.
pub fn live(rows: &[SetupRow], index: usize) -> RowState {
    let row = &rows[index];
    let after = &rows[index + 1..];
    let handing_over = !after.is_empty() && after.iter().all(|next| next.state == RowState::Queued);

    if is_finished(row) && handing_over { row.state } else { settled(row) }
}

/// The row that was working when the failure arrived, if any: the first whose **settled** state is a working one.
///
/// Settled rather than reported, because a component that downloaded comes to rest on `Extracting` at fraction 1, and
/// reading the report would blame the first component that succeeded. Settled rather than live, because a failure that
/// arrives during a hand-off must not land on the component that had just finished. Derivable at all because `opai`
/// installs one component at a time.
///
/// `None` is a real answer: a failure raised before anything was planned, during a hand-off, or after every component
/// was installed belongs to no component.
pub fn stopped_row(rows: &[SetupRow]) -> Option<usize> {
    rows.iter().position(|row| is_working(settled(row)))
}

/// Which sentence the failure dialog's header adds about how far the attempt got.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    /// A one-row plan: "the first one" would imply others.
    Only,
    /// Nothing had finished; a count of zero would only repeat the bar.
    First,
    /// Everything before the stopped row finished and nothing is behind it.
    Last,
    /// Rows behind the stopped one were never reached, and need accounting for.
    Rest,
}

/// The [`Shape`] of a failed attempt, given its [`stopped_row`], or `None` where there is none and so nothing to add.
pub fn stopped_shape(rows: &[SetupRow], stopped: Option<usize>) -> Option<Shape> {
    stopped?;

    Some(if rows.len() == 1 {
        Shape::Only
    } else if !rows.iter().any(is_finished) {
        Shape::First
    } else if rows.iter().any(|row| row.state == RowState::Queued) {
        Shape::Rest
    } else {
        Shape::Last
    })
}

/// What a row says once the attempt has failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// It finished, in this launch or an earlier one.
    Installed,
    /// The [`stopped_row`].
    Stopped,
    /// It was never reached.
    Skipped,
}

/// The outcome of the row at `index`, given the [`stopped_row`] of `rows`. A working row that is not the stopped one -
/// impossible while installs are sequential - is drawn as never reached rather than as work.
pub fn outcome(rows: &[SetupRow], index: usize, stopped: Option<usize>) -> Outcome {
    if stopped == Some(index) {
        Outcome::Stopped
    } else if settled(&rows[index]) == RowState::Installed {
        Outcome::Installed
    } else {
        Outcome::Skipped
    }
}

/// A published size as the design draws it: decimal units, one decimal for GB, whole MB, whole KB. Untranslated.
///
/// Whole units round halves up: `f64::round` rounds them away from zero, which is the same for the non-negative sizes
/// this takes. GB keeps one decimal through `{:.1}`.
pub fn format_size(bytes: u64) -> String {
    let bytes = bytes as f64;
    if bytes >= 1e9 {
        format!("{:.1} GB", bytes / 1e9)
    } else if bytes >= 1e6 {
        format!("{} MB", (bytes / 1e6).round())
    } else {
        format!("{} KB", (bytes / 1e3).round())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::setup::fixtures::plan_rows as plan;

    fn report(rows: &mut [SetupRow], index: usize, state: RowState, fraction: f64) {
        rows[index].state = state;
        rows[index].fraction = fraction;
    }

    fn live_states(rows: &[SetupRow]) -> Vec<RowState> {
        (0..rows.len()).map(|i| live(rows, i)).collect()
    }

    #[test]
    fn the_overall_figure_is_weighted_by_size() {
        let mut rows = plan();
        report(&mut rows, 0, RowState::Installed, 1.0);
        report(&mut rows, 1, RowState::Downloading, 0.41);

        // 184 MB done plus 41% of 612 MB, over 1209 MB: 36%, not the 25% a count would give.
        let expected = (184.0 + 0.41 * 612.0) / 1209.0;
        assert!((overall(&rows) - expected).abs() < 1e-12);
        assert_eq!((overall(&rows) * 100.0).round(), 36.0);
    }

    #[test]
    fn the_overall_figure_of_nothing_is_zero() {
        assert_eq!(overall(&[]), 0.0);
    }

    #[test]
    fn the_count_includes_rows_already_installed() {
        let mut rows = plan();
        report(&mut rows, 0, RowState::Installed, 1.0);
        assert_eq!(installed_count(&rows), 1);

        report(&mut rows, 1, RowState::Extracting, 1.0);
        assert_eq!(installed_count(&rows), 2);
    }

    #[test]
    fn a_finished_row_is_held_until_the_next_one_starts() {
        let mut rows = plan();
        report(&mut rows, 0, RowState::Installed, 1.0);
        report(&mut rows, 1, RowState::Extracting, 1.0);

        // The gap between two components: CUDA keeps saying it is extracting.
        assert_eq!(
            live_states(&rows),
            [RowState::Installed, RowState::Extracting, RowState::Queued, RowState::Queued]
        );

        // cuDNN's first report: both rows change in the same moment.
        report(&mut rows, 2, RowState::Downloading, 0.0);
        assert_eq!(
            live_states(&rows),
            [RowState::Installed, RowState::Installed, RowState::Downloading, RowState::Queued]
        );
    }

    #[test]
    fn the_last_row_is_not_held() {
        let mut rows = plan();
        for index in 0..3 {
            report(&mut rows, index, RowState::Extracting, 1.0);
        }
        report(&mut rows, 3, RowState::Extracting, 1.0);

        assert_eq!(live_states(&rows), [RowState::Installed; 4]);
    }

    #[test]
    fn repeated_reports_leave_the_row_where_the_last_put_it() {
        let mut rows = plan();
        report(&mut rows, 0, RowState::Downloading, 0.2);
        report(&mut rows, 0, RowState::Downloading, 0.5);
        report(&mut rows, 0, RowState::Extracting, 0.9);

        assert_eq!(live(&rows, 0), RowState::Extracting);
        assert_eq!(rows[0].fraction, 0.9);
    }

    #[test]
    fn settled_marks_a_finished_row_installed_whatever_it_last_reported() {
        let mut row = SetupRow::queued("NVIDIA CUDA", 612_000_000);
        for state in [RowState::Downloading, RowState::Extracting, RowState::Installed] {
            row.state = state;
            row.fraction = 1.0;
            assert_eq!(settled(&row), RowState::Installed);
        }

        row.state = RowState::Extracting;
        row.fraction = 0.99;
        assert_eq!(settled(&row), RowState::Extracting);
    }

    #[test]
    fn only_the_working_states_have_a_track() {
        assert!(is_working(RowState::Downloading));
        assert!(is_working(RowState::Extracting));
        assert!(!is_working(RowState::Installed));
        assert!(!is_working(RowState::Queued));
    }

    #[test]
    fn phases_map_to_row_states() {
        assert_eq!(RowState::of(opai::Phase::AlreadyInstalled), RowState::Installed);
        assert_eq!(RowState::of(opai::Phase::Downloading), RowState::Downloading);
        assert_eq!(RowState::of(opai::Phase::Extracting), RowState::Extracting);
    }

    #[test]
    fn sizes_format_as_size_ts_does() {
        assert_eq!(format_size(184_000_000), "184 MB");
        assert_eq!(format_size(612_400_000), "612 MB");
        assert_eq!(format_size(612_500_000), "613 MB");
        assert_eq!(format_size(1_000_000), "1 MB");
        assert_eq!(format_size(999_999), "1000 KB");
        assert_eq!(format_size(1_500), "2 KB");
        assert_eq!(format_size(0), "0 KB");
        assert_eq!(format_size(1_000_000_000), "1.0 GB");
        assert_eq!(format_size(2_345_000_000), "2.3 GB");
    }

    #[test]
    fn only_choosing_running_and_failed_show_the_dialog() {
        assert!(!Status::Idle.shows_dialog());
        assert!(Status::Choosing.shows_dialog());
        assert!(Status::Running.shows_dialog());
        assert!(!Status::Ready.shows_dialog());
        assert!(Status::Failed.shows_dialog());
    }

    fn outcomes(rows: &[SetupRow]) -> Vec<Outcome> {
        let stopped = stopped_row(rows);
        (0..rows.len()).map(|i| outcome(rows, i, stopped)).collect()
    }

    #[test]
    fn a_failure_on_the_first_row_has_the_first_shape() {
        let mut rows = plan();
        report(&mut rows, 0, RowState::Downloading, 0.3);

        assert_eq!(stopped_row(&rows), Some(0));
        assert_eq!(stopped_shape(&rows, stopped_row(&rows)), Some(Shape::First));
        assert_eq!(outcomes(&rows), [Outcome::Stopped, Outcome::Skipped, Outcome::Skipped, Outcome::Skipped]);
    }

    #[test]
    fn a_failure_with_rows_behind_it_has_the_rest_shape() {
        let mut rows = plan();
        report(&mut rows, 0, RowState::Installed, 1.0);
        report(&mut rows, 1, RowState::Downloading, 0.45);

        assert_eq!(stopped_row(&rows), Some(1));
        assert_eq!(stopped_shape(&rows, stopped_row(&rows)), Some(Shape::Rest));
        assert_eq!(outcomes(&rows), [Outcome::Installed, Outcome::Stopped, Outcome::Skipped, Outcome::Skipped]);
    }

    #[test]
    fn a_failure_on_the_last_row_has_the_last_shape() {
        let mut rows = plan();
        report(&mut rows, 0, RowState::Installed, 1.0);
        report(&mut rows, 1, RowState::Extracting, 1.0);
        report(&mut rows, 2, RowState::Extracting, 1.0);
        report(&mut rows, 3, RowState::Downloading, 0.5);

        assert_eq!(stopped_row(&rows), Some(3));
        assert_eq!(stopped_shape(&rows, stopped_row(&rows)), Some(Shape::Last));
        assert_eq!(outcomes(&rows), [Outcome::Installed, Outcome::Installed, Outcome::Installed, Outcome::Stopped]);
    }

    #[test]
    fn a_one_row_plan_that_fails_while_it_downloads_has_the_only_shape() {
        let mut rows = vec![SetupRow::queued("ONNX Runtime", 184_000_000)];
        report(&mut rows, 0, RowState::Downloading, 0.2);

        assert_eq!(stopped_row(&rows), Some(0));
        assert_eq!(stopped_shape(&rows, stopped_row(&rows)), Some(Shape::Only));
    }

    #[test]
    fn a_failure_during_a_hand_off_has_no_stopped_row() {
        let mut rows = plan();
        report(&mut rows, 0, RowState::Installed, 1.0);
        // CUDA finished and rests on `Extracting` at 1.0; cuDNN has not reported.
        report(&mut rows, 1, RowState::Extracting, 1.0);

        assert_eq!(stopped_row(&rows), None);
        assert_eq!(stopped_shape(&rows, stopped_row(&rows)), None);
        assert_eq!(outcomes(&rows), [Outcome::Installed, Outcome::Installed, Outcome::Skipped, Outcome::Skipped]);
    }

    #[test]
    fn a_row_resting_on_extracting_at_one_is_installed_and_not_stopped() {
        let mut rows = plan();
        report(&mut rows, 0, RowState::Extracting, 1.0);
        report(&mut rows, 1, RowState::Downloading, 0.1);

        assert_eq!(outcome(&rows, 0, stopped_row(&rows)), Outcome::Installed);
        assert_eq!(stopped_row(&rows), Some(1));
    }

    #[test]
    fn every_row_installed_has_no_stopped_row_and_no_shape() {
        let mut rows = plan();
        for index in 0..rows.len() {
            report(&mut rows, index, RowState::Installed, 1.0);
        }

        assert_eq!(stopped_row(&rows), None);
        assert_eq!(stopped_shape(&rows, stopped_row(&rows)), None);
        assert_eq!(outcomes(&rows), [Outcome::Installed; 4]);
    }

    #[test]
    fn an_empty_plan_has_no_stopped_row_and_no_shape() {
        assert_eq!(stopped_row(&[]), None);
        assert_eq!(stopped_shape(&[], None), None);
    }
}
