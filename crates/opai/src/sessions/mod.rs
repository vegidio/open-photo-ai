//! Turning a named model artifact into a loaded, runnable ONNX session, and deciding how long it lives.
//!
//! The seam where `models/`, which names a model and owns no resource, and `providers/`, which decides what a model
//! should run on without a runtime present, both meet a live ONNX Runtime. One place turns a model name into
//! something that can run it, so a caching, fallback or installation decision cannot differ between two callers.
//!
//! # A session is freed when nothing is using it, and that is not a rule anything has to follow
//!
//! The reference implementation's sharpest edge is that an ONNX session can be freed while another goroutine is
//! running inference on it — a native use-after-free that terminates the process — and it holds that off with a
//! refcount, an `evicted` flag, a rule that `Destroy` is never called under the lock, and a wait-for-drained on
//! teardown. None of that exists here. The cache holds one [`Arc`] and each user holds another, so the session is
//! dropped when the last one goes and **not before**. Eviction is a map removal, which drops the cache's `Arc` and
//! nothing else: a user holding one keeps a fully usable session, and a request arriving after the removal builds a
//! fresh one rather than resurrecting a dying one.
//!
//! "In use" is therefore [`Arc::strong_count`] rather than a counter something has to maintain, and the failure it
//! cannot have is the dangerous one — a miscount can at worst keep a session resident a sweep longer, never free one
//! that is in use, because freeing is `Drop` and not a decision.
//!
//! The [`Mutex`](std::sync::Mutex) around each session is not a tax this design pays:
//! `ort::session::Session::run` takes `&mut self`, so some exclusion is required whatever else is true, and
//! serializing two runs of one model against one GPU is not a throughput loss. Two *different* models still run
//! concurrently, which is the case that matters.
//!
//! # Two cache directories on disk, and two invalidations
//!
//! Separately from the sessions held in memory, what a provider *compiles* from a model — a TensorRT engine, a CoreML
//! MLProgram — is kept on disk under `engines/`, and there are two of those directories because they have two
//! lifetimes. `engines/<artifact-id>/` belongs to one model, so what was compiled from one model's weights can never
//! be reused against another's; `engines/.timing/` is the TensorRT timing cache, shared by **every** model, because
//! measured kernel timings carry between graphs and a per-model one costs up to 60% of a cold engine build.
//!
//! Each is discarded by the thing that knows it is stale, and neither check is inferred from the other:
//!
//! - **Per model, at install.** Replacing a model's published files empties that model's engine directory, on the
//!   same path that removes the previous version's files and before any new byte is written — so an interruption
//!   cannot leave new weights beside an engine built from the old ones. An install that is already current discards
//!   nothing.
//! - **Wholesale, at initialization.** `engines/.version` records the ONNX Runtime release the tree was compiled
//!   under, and a launch that finds a different tag — or none — empties the tree, timing cache included, before
//!   writing the new one. What a provider compiles is valid only for the runtime that built it. A durable stamp
//!   rather than "the runtime was just replaced", because a process that died between the two would find a matching
//!   runtime on its next start and never discard them.
//!
//! See [`caches`] for the layout and both checks.
//!
//! # A provider that cannot open a model is a downgrade, not a failure
//!
//! A request walks a **ladder** of rungs (see `rust_sak::ai::ladder`) until one builds. Under `Auto` that is the
//! machine's accelerators one at a time, best first — each rung keeping every accelerator below it attached, so an
//! operation one declines is still delegated down the list — and the CPU last. Any other request is its provider,
//! then the CPU. The handle carries what it was actually built on, which is what the chain folds a run's
//! [`ProviderReport`](crate::ProviderReport) out of, so a downgrade reaches a caller of
//! [`Opai::process`](crate::Opai::process) as data rather than only as a log line.
//!
//! Under `Auto`, a provider that throws an error for a model — building it here, or running it in the drivers, which
//! report it through [`Sessions::decline`] — is **declined** for that model: its sessions are let go of and the ladder
//! skips it until the sessions are released. That is what keeps a TensorRT engine build that fails after minutes from
//! being paid again on every run. An explicit request is not remembered: it attempts the provider it asks for every
//! time, and each fallback re-enters the cache, so a repeated request pays one failed attach rather than a rebuild.
//!
//! One failure is tried again on the same rung first: a build that ran the device out of memory, after the sessions
//! nothing is using have been released — see [`Sessions::build_releasing`]. What a run holds is never released, so a
//! build beside a chain's own sessions that are still too large falls back as before.
//!
//! Only a failure about *building* the session moves down the ladder. A model file that is missing or unreadable fails
//! the same way on every provider, and is reported as a model that could not be put on disk.
//!
//! # What this module writes to the log
//!
//! The four the reference writes, at the points that were left standing for them and without any of them moving:
//!
//! - a **build** starting and the session it produced, at `info`, with the artifact, the provider and what it cost —
//!   inside the single flight, so ten concurrent requests for one model produce one pair rather than ten;
//! - a **resident hit**, at `debug`, since a chain takes a handle per pass;
//! - the **downgrade**, at `warn`, naming the artifact, the provider that would not open or run it and the `next` one
//!   tried, with the build after it carrying `requested` beside `provider` so the two read as one event;
//! - an **eviction**, at `info`, naming which artifacts were released and how many, and whether it was the idle sweep
//!   or an explicit release. A sweep that found nothing writes nothing: it runs every few minutes for the life of the
//!   process.
//!
//! Each of those facts is *also* still carried as data, and that is not redundancy. The handle reports the
//! [`provider`](SessionHandle::provider) it was built on, the run's [`ProviderReport`](crate::ProviderReport) pairs it
//! with what was requested, and residency is observable through [`SessionCache::resident`], because the log answers a
//! bug report after the fact and a front end has to be able to tell a user something while it is happening.
//!
//! What has **no** record is the memory budget: `internal/budget.go` and `internal/registry.go` emit twelve about
//! per-pool budgets, leases and admission, and this project has not built that mechanism. They arrive with it.

pub(crate) mod build;
pub(crate) mod caches;
mod flight;
#[cfg(test)]
mod live;
mod resident;

pub(crate) use flight::{Install, Interest};
#[cfg(test)]
pub(crate) use resident::InUse;
use resident::spawn_sweeper;
pub(crate) use resident::{SessionCache, SessionHandle};
use rust_sak::ai::ort;

use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;

use crate::deps::ModelTrust;
use crate::deps::model::{self, ModelFolder};
use crate::error::{InitError, SessionError};
use crate::models::ArtifactId;
use crate::providers::{ExecutionProvider, SupportedProviders};
use crate::sessions::build::{BuildRequest, provider_of};
use crate::storage::Usage;
use crate::task::{Carried, spawn_blocking};
use crate::telemetry::metrics;
use crate::telemetry::unit::{self, Outcome, unit_span};
use rust_sak::ai::Tuning;
use tracing::Instrument as _;

/// Where a model's files and the hashes they are verified against come from.
///
/// The one thing a test has to redirect in order to drive a real install: the published listing is read at most once
/// per *process*, so a suite that let it be read here would hand every test whatever the first one read.
enum ModelSource {
    /// The project's published models, with the listing read lazily and once per process.
    Published,
    /// A models folder of its own, with its own listing, which is what points a real install at a local server.
    #[cfg(test)]
    At { folder: ModelFolder },
}

/// How a rung and a model file become a session.
///
/// A boxed closure rather than a generic parameter or a `fn` pointer: the production builder is
/// [`build::build`], and a test's has to capture what it is recording.
type Builder<S> = Arc<dyn Fn(BuildRequest) -> Result<S, SessionError> + Send + Sync>;

/// One flight's build: the install, the listing it resolves, and the open.
///
/// A trait object rather than the `async` block's own type, so that proving a run's future `Send` stops here instead
/// of walking the whole transfer stack beneath it. With the unit spans wrapped around each layer, that walk overran
/// the compiler's default recursion limit in a consumer holding an enhancement's future, as `tests/public_api.rs`
/// does.
type BuildFuture<'a, S> = Pin<Box<dyn Future<Output = Result<Option<S>, SessionError>> + Send + 'a>>;

/// Everything one application's session requests share.
///
/// Generic in the session type for the same reason [`SessionCache`] is — the whole of the installation, fallback and
/// caching decision is then drivable against a fake on a runner with no runtime.
pub(crate) struct Sessions<S = ort::session::Session> {
    /// The sessions held in memory.
    cache: Arc<SessionCache<S>>,
    /// The application's configuration directory.
    app_dir: PathBuf,
    /// The application name every directory is resolved from.
    name: String,
    /// What this machine can be asked to run on, as decided during initialization.
    supported: SupportedProviders,
    /// What this process does with a model whose files are already on disk, as its initialization declared.
    ///
    /// Here because this is what owns the one path that installs a model, so the rule is read off the thing that
    /// performs the install rather than fetched from the application handle at each call.
    trust: ModelTrust,
    /// Where the model files come from.
    models: ModelSource,
    /// How a rung and a file become a session.
    build: Builder<S>,
    /// When each artifact was last used, which every successful acquisition records. Shared with the application
    /// handle, which reads it to list the installed models.
    usage: Arc<Usage>,
}

impl<S> std::fmt::Debug for Sessions<S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Sessions")
            .field("cache", &self.cache)
            .field("app_dir", &self.app_dir)
            .field("supported", &self.supported)
            .finish_non_exhaustive()
    }
}

impl Sessions {
    /// The sessions of an application installed at `app_dir` under `name`, on a machine reporting `supported`,
    /// installing models under `trust` and recording each use in `usage`.
    ///
    /// Starts the background sweep, which is why this is only ever called from inside an asynchronous runtime.
    pub(crate) fn new(
        app_dir: PathBuf,
        name: String,
        supported: SupportedProviders,
        trust: ModelTrust,
        usage: Arc<Usage>,
    ) -> Self {
        Self::with(app_dir, name, supported, trust, ModelSource::Published, Arc::new(build::build), usage)
    }
}

impl<S: Send + 'static> Sessions<S> {
    /// The body of [`Sessions::new`], against an explicit model source and builder.
    fn with(
        app_dir: PathBuf,
        name: String,
        supported: SupportedProviders,
        trust: ModelTrust,
        models: ModelSource,
        build: Builder<S>,
        usage: Arc<Usage>,
    ) -> Self {
        let cache = Arc::new(SessionCache::default());
        spawn_sweeper(&cache);

        Self { cache, app_dir, name, supported, trust, models, build, usage }
    }

    /// Replaces what this machine offers with `supported`, read again once the runtime has loaded — which is after
    /// these sessions were built from the install plan, and is what decides whether WebGPU is offered.
    pub(crate) const fn set_supported(&mut self, supported: SupportedProviders) {
        self.supported = supported;
    }

    /// What this machine can be asked to run on, as decided during initialization — the one copy of it.
    pub(crate) const fn supported(&self) -> SupportedProviders {
        self.supported
    }

    /// Sessions installing from the models folder at `folder` and building through `build`, for a suite above this
    /// layer that needs the real request, flight and install around a fake session.
    #[cfg(test)]
    pub(crate) fn serving(
        app_dir: PathBuf,
        supported: SupportedProviders,
        folder: rust_sak::ai::Folder,
        build: Builder<S>,
    ) -> Self {
        let models = ModelSource::At { folder: ModelFolder::at(folder) };
        let usage = Arc::new(Usage::new(&app_dir));

        Self::with(app_dir, "opai-test".to_string(), supported, ModelTrust::Published, models, build, usage)
    }

    /// The sessions held in memory, for whoever has to release them or report on them.
    pub(crate) fn cache(&self) -> &SessionCache<S> {
        &self.cache
    }

    /// The last-used record every acquisition writes to.
    #[cfg(test)]
    pub(crate) fn usage(&self) -> &Arc<Usage> {
        &self.usage
    }

    /// The session for `artifact`, installing its files first if they are not on disk.
    ///
    /// One entry point, so "a model that is named is a model that can be run" is true at one call site rather than at
    /// every caller. The install happens **inside** the single-flighted build, so ten concurrent requests for a model
    /// that is not on disk perform one install rather than ten — and a request served from the cache does no
    /// filesystem work at all, which matters because the already-current check is one `symlink_metadata` per recorded
    /// file.
    ///
    /// `interest` is what this request brings to that install: where its progress goes, and how long it wants the
    /// install at all. It is told about the transfer whether it started one or merely joined one — a transfer of
    /// gigabytes is the longest part of a first run, and a request handed one already in flight would otherwise sit
    /// through it in silence — and its cancellation withdraws it, which stops the transfer where it was the last
    /// request waiting. See [`SessionCache::get_or_build`].
    ///
    /// `profile` is a parameter rather than looked up from `artifact`, because it is the operation that declares one
    /// and the caller is what holds the operation. That one artifact implies one profile is what the cache key rests
    /// on, and is checked by a test below rather than left to a comment.
    ///
    /// Where the resolved providers cannot open the model, it is built on the next rung of the request's
    /// ladder — the CPU last — and the handle reports what it was built on. A missing or
    /// unreadable model file is not retried: it fails the same way on every provider.
    ///
    /// # Errors
    ///
    /// Returns [`SessionError::Install`] where the model's files could not be put on disk or read back, and
    /// [`SessionError::Build`] where the model is on disk and no rung of the ladder, the CPU included, could open
    /// it. A build stopped because nothing was left waiting for it is reported as [`InitError::Stopped`], which the
    /// run layer folds into its own cancellation rather than into a failed install — nothing broke, and nobody was
    /// asking any more.
    pub(crate) async fn session(
        &self,
        artifact: &ArtifactId,
        profile: &Tuning,
        requested: ExecutionProvider,
        interest: &Interest,
    ) -> Result<SessionHandle<S>, SessionError> {
        // One per request, around the fallback too. It has no record of its own, so it ends with what it returns;
        // `resident` is recorded by the cache, which is what knows.
        let span = unit_span!(
            "session_request",
            artifact = %artifact,
            requested = %requested,
            resident = tracing::field::Empty
        );
        let outcome = self.request(artifact, profile, requested, interest).instrument(span.clone()).await;

        let ending = match &outcome {
            Ok(_) => {
                self.record_use(artifact);
                Outcome::Finished
            }
            Err(SessionError::Install(install)) if install.stop_reason().is_some() => Outcome::Stopped,
            Err(error) => Outcome::Failed { kind: error.kind(), error },
        };
        unit::mark(&span, &ending);

        outcome
    }

    /// Records `artifact` as used now, on a blocking thread the run does not wait for.
    ///
    /// Here, at the one point every run, Autopilot analysis and face detection gets its sessions through, so every
    /// front end's use is recorded without any code of its own — including a resident hit, which is a use. Only a
    /// successful acquisition counts: a failed or stopped one used nothing.
    ///
    /// The record writes at most once an hour per artifact, and [`Usage::wants_touch`] answers that from memory, so the
    /// dozens of acquisitions a minute a slider drag makes cost no thread hop. A write that fails is the record's to
    /// log, and never the run's to fail.
    fn record_use(&self, artifact: &ArtifactId) {
        if !self.usage.wants_touch(artifact.as_str()) {
            return;
        }

        let usage = Arc::clone(&self.usage);
        let artifact = artifact.to_string();
        let carried = Carried::current();
        // Detached: the handle is dropped, so the run never awaits the write.
        drop(tokio::task::spawn_blocking(move || carried.in_scope(|| usage.touch(&artifact))));
    }

    /// [`session`](Self::session)'s body, inside the request's span.
    ///
    /// Walks the request's ladder (`rust_sak::ai::ladder`), trying each rung until one builds. Under `Auto` a rung that
    /// already threw an error for this artifact is skipped, and one that throws now is remembered as declined.
    async fn request(
        &self,
        artifact: &ArtifactId,
        profile: &Tuning,
        requested: ExecutionProvider,
        interest: &Interest,
    ) -> Result<SessionHandle<S>, SessionError> {
        let auto = requested == ExecutionProvider::Auto;
        let rungs: Vec<_> = rust_sak::ai::ladder(&[requested], self.supported)
            .into_iter()
            .filter(|rung| !(auto && self.cache.is_declined(artifact, provider_of(rung))))
            .collect();

        for (index, rung) in rungs.iter().enumerate() {
            match self.build_releasing(artifact, profile, requested, rung, interest).await {
                // A stop, which is not a failure and not a downgrade: the transfer this request was waiting on ended
                // because nothing was left waiting for it, and attempting the next rung would be starting the same
                // install again on behalf of a request that has already gone away.
                Ok(None) => return Err(SessionError::from(InitError::Stopped)),
                Ok(Some(handle)) => return Ok(handle),
                // The downgrade, and it re-enters the cache rather than building directly, so a rung that is already
                // resident is served rather than rebuilt.
                //
                // Only a failure about building the session. A model file that is missing or unreadable reports
                // `Install`, fails the same way on every rung, and retrying it would multiply the wait before
                // reporting what was already known.
                //
                // Matched on the provider the failure *carries*, which `sessions::build` sets from the rung it
                // attached, so the fallback is decided by what was actually tried.
                Err(SessionError::Build { provider, .. }) if provider != ExecutionProvider::Cpu => {
                    let next = rungs.get(index + 1).map_or(ExecutionProvider::Cpu, |rung| provider_of(rung));

                    // **The record this whole instrumentation sweep is most for.** A downgrade is invisible to a user
                    // — the enhancement still completes, several times slower — so a bug report about speed has
                    // nothing to carry unless this line is in the file. `warn`: the application is continuing, and
                    // the user is paying for something they did not ask for.
                    tracing::warn!(
                        %artifact,
                        provider = %provider,
                        next = %next,
                        "the execution provider could not open this model; falling back to the next provider"
                    );
                    self.fall_back(artifact, provider, auto);
                }
                Err(other) => return Err(other),
            }
        }

        // The ladder always ends on the CPU, which is never declined, and a CPU failure returns above.
        unreachable!("the provider ladder ended without reaching the CPU")
    }

    /// [`build_on`](Self::build_on), attempted a second time where the first ran the device out of memory and
    /// releasing the sessions nothing is using freed some.
    ///
    /// Once, because a second out-of-memory failure says the memory is held by what a run is using — a chain keeps
    /// every session it opened until it returns, so a diffusion upscaler's decoder is built beside its encoder, its
    /// denoiser and every earlier operation's model — and only the next rung can answer that. Nothing released means
    /// the same, without paying for the attempt.
    async fn build_releasing(
        &self,
        artifact: &ArtifactId,
        profile: &Tuning,
        requested: ExecutionProvider,
        rung: &[ExecutionProvider],
        interest: &Interest,
    ) -> Result<Option<SessionHandle<S>>, SessionError> {
        let outcome = self.build_on(artifact, profile, requested, rung, interest).await;

        match outcome {
            Err(error) if error.is_out_of_memory() && self.cache.release_unused(artifact) > 0 => {
                // `info` rather than `warn`: nothing has been lost yet, and the downgrade it may still end in has its
                // own record.
                tracing::info!(%artifact, provider = %provider_of(rung), "retrying the build after releasing memory");
                self.build_on(artifact, profile, requested, rung, interest).await
            }
            outcome => outcome,
        }
    }

    /// The session for `artifact` on `rung`, one rung of the ladder for `requested`.
    ///
    /// The build's records name what the *caller* asked for beside what it was built on.
    async fn build_on(
        &self,
        artifact: &ArtifactId,
        profile: &Tuning,
        requested: ExecutionProvider,
        rung: &[ExecutionProvider],
        interest: &Interest,
    ) -> Result<Option<SessionHandle<S>>, SessionError> {
        // Keyed on what the machine will actually serve, not on what was asked for: filing a CPU session under a GPU
        // key would make an explicit switch to the CPU build a second identical copy of it.
        let resolved = provider_of(rung);

        self.cache
            .get_or_build(artifact, requested, resolved, interest, |installing| -> BuildFuture<'_, S> {
                Box::pin(async move {
                    // The flight's install rather than this request's: it is performed inside the single flight, so what
                    // it reports goes to every request waiting on that flight, and what stops it is all of them leaving
                    // rather than any one of them.
                    let Some(dir) = self.install(artifact, &installing).await? else {
                        return Ok(None);
                    };

                    let cache = caches::resolve(&self.app_dir, &self.name, artifact)?;

                    // The graph is the artifact's own name, the same rule the descriptor composes a model's version from;
                    // a model too large for the protobuf limit keeps its weights in a sibling the runtime opens itself.
                    let model = dir.join(format!("{artifact}.onnx"));

                    // Not stopped once it is under way, and that is deliberate: opening a model is a compile that can run
                    // to minutes, it is what a later run would have to pay all over again, and there is nothing to
                    // interrupt it at. What a stop saves is the transfer, which is where the gigabytes and the minutes
                    // of waiting actually are.
                    let request = BuildRequest {
                        artifact: artifact.clone(),
                        requested,
                        supported: self.supported,
                        rung: rung.to_vec(),
                        tuning: profile.clone(),
                        cache,
                        model,
                    };
                    self.open(request).await.map(Some)
                })
            })
            .await
    }

    /// Records that the session built on `provider` threw an error running `artifact`, so an `Auto` request for it
    /// falls back to the next rung from now on, and lets go of the session that failed.
    ///
    /// Returns whether it was newly declined. The CPU is never declined: it is the ladder's last rung.
    pub(crate) fn decline(&self, artifact: &ArtifactId, provider: ExecutionProvider) -> bool {
        if provider == ExecutionProvider::Cpu {
            return false;
        }

        tracing::warn!(
            %artifact,
            provider = %provider,
            "the execution provider failed running this model; falling back to the next provider"
        );
        self.fall_back(artifact, provider, true)
    }

    /// Counts a fallback away from `provider` for `artifact`, and declines it for good where `decline` is set. Returns
    /// whether it was newly declined.
    ///
    /// The half both fallbacks share — one from a session that would not open, one from a session that failed running
    /// — so they are counted the same way; each writes its own record, because what went wrong differs.
    fn fall_back(&self, artifact: &ArtifactId, provider: ExecutionProvider, decline: bool) -> bool {
        // By the provider that was attempted: an `Auto` request counted as `Auto` would not say which accelerator
        // declined.
        metrics::PROVIDER_FALLBACKS.add_with_tags(1, &[("requested", provider.as_str())]);

        decline && self.cache.decline(artifact, provider)
    }

    /// Installs `artifact`'s files and returns the directory they landed in, or `None` where the transfer stopped
    /// because nothing was left waiting for it.
    ///
    /// # A stopped transfer is resumed for a request that arrives while it is stopping
    ///
    /// The loop is the whole of that, and it is what keeps "stop it when nobody wants it" from becoming "fail the
    /// next request that does". A stop and a fresh request race by construction — the window's own cleanup and its
    /// next request cross the boundary independently, and the one that displaced the run is exactly the one about to
    /// ask for the same model — so the attempt that stopped asks whether anyone has joined since, and resumes onto
    /// the partial for them if so. `Install::attempt` hands out the token as it stands *now*, which is the fresh one
    /// that request re-armed as it joined.
    ///
    /// Only the transfer is repeated. The bookkeeping either side of it is milliseconds, and a resumed attempt
    /// continues from the bytes already on disk rather than from nothing.
    ///
    /// # Errors
    ///
    /// As [`model::install`], except that [`InitError::Stopped`] is answered as `None` rather than returned: it is
    /// not a failure, and this is the layer that knows it was asked for.
    async fn install(&self, artifact: &ArtifactId, install: &Install) -> Result<Option<PathBuf>, InitError> {
        loop {
            let installing = install.attempt();

            let folder = match &self.models {
                ModelSource::Published => ModelFolder::published(),
                #[cfg(test)]
                ModelSource::At { folder } => folder,
            };
            let outcome = model::install(folder, &self.app_dir, &self.name, artifact, self.trust, &installing).await;

            return match outcome {
                Err(InitError::Stopped) if install.wanted() => {
                    // `debug`: it is the ordinary consequence of a user changing a setting mid-download, and it costs
                    // one range request rather than anything a reader needs warning about.
                    tracing::debug!(%artifact, "a stopped transfer is being resumed for a request that joined since");
                    continue;
                }
                Err(InitError::Stopped) => Ok(None),
                other => other.map(Some),
            };
        }
    }

    /// Runs one build off the asynchronous runtime.
    ///
    /// Opening a graph is anything from a fifth of a second to several minutes of engine compilation, and in a Tauri
    /// process the asynchronous runtime is shared with the window and the IPC plumbing — so this goes to a blocking
    /// thread, as the archive expansion and the runtime load already do.
    ///
    /// # Errors
    ///
    /// As the builder, plus [`SessionError::Install`] carrying [`InitError::Cancelled`] where the runtime shut down
    /// before the build could run.
    async fn open(&self, request: BuildRequest) -> Result<S, SessionError> {
        let build = Arc::clone(&self.build);

        spawn_blocking::<_, SessionError, _>(move || build(request)).await?
    }
}

#[cfg(test)]
mod tests;
