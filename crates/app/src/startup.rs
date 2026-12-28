//! Start with Windows: one value in the per-user `Run` registry key. What to do with it at start is
//! decided here without a registry; the registry itself sits behind `Startup`.

use std::io;
use std::path::Path;

use journal_store::state::StateDb;
use serde::Serialize;

use crate::applog;

/// The name of the `Run` value, and what Task Manager's Startup tab shows.
pub const APP_NAME: &str = "JournalKO";
/// The argument Windows starts the app with at sign-in: stay in the tray.
pub const TRAY_ARG: &str = "--tray";

/// Set once the app turned the switch on by itself (or found it on): it never does so again.
const OFFERED: &str = "startup_offered";
const NOTICE_DISMISSED: &str = "startup_notice_dismissed";

/// The `Run` value, reached only through this trait so tests never touch the real registry.
pub trait Startup {
    /// The command line the value holds now, `None` when there is no value.
    fn registered_path(&self) -> io::Result<Option<String>>;
    /// Whether the player turned the value off in Task Manager's Startup tab.
    fn disabled_by_user(&self) -> io::Result<bool>;
    /// Writes the value so Windows starts `exe` with `--tray` at sign-in, and clears a Task Manager
    /// "Disable".
    fn register(&self, exe: &str) -> io::Result<()>;
    /// Removes the value and its Task Manager entry.
    fn unregister(&self) -> io::Result<()>;
}

pub struct Facts {
    /// The switch was already turned on once by the app, or set by the player.
    pub offered: bool,
    pub registered: Option<String>,
    /// Turned off in Task Manager: the player's choice, never undone at start.
    pub disabled: bool,
    pub exe: String,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Action {
    Nothing,
    /// The first start of a placed copy: turn the switch on, once.
    TurnOnFirstTime,
    /// The switch is on but the value points at another exe: point it at this one.
    RepairPath,
}

/// Only for a placed copy (see `is_placed`): the caller checks.
pub fn decide(f: &Facts) -> Action {
    if f.disabled {
        return Action::Nothing;
    }
    match &f.registered {
        Some(value) if !is_this_exe(value, &f.exe) => Action::RepairPath,
        Some(_) => Action::Nothing,
        None if f.offered => Action::Nothing,
        None => Action::TurnOnFirstTime,
    }
}

/// Whether a `Run` value starts `exe`: Windows paths ignore case, and the value may hold the path
/// in quotes and followed by `--tray`.
pub fn is_this_exe(value: &str, exe: &str) -> bool {
    let mut path = value.trim();
    if let Some(rest) = path.strip_suffix("--tray") {
        path = rest.trim_end();
    }
    path.trim_matches('"').to_lowercase() == exe.to_lowercase()
}

/// Task Manager's mark for a `Run` value (`StartupApproved\Run`): the first byte is even while
/// enabled (02, 06) and odd once disabled (03, 07). No mark, or no data, means enabled.
pub fn approved_enabled(data: Option<&[u8]>) -> bool {
    data.and_then(|bytes| bytes.first()).is_none_or(|first| first % 2 == 0)
}

/// The data of the `Run` value: the exe path in quotes (it has spaces), then `--tray`.
pub fn command_line(exe: &str) -> String {
    format!("\"{}\" {TRAY_ARG}", exe.trim_matches('"'))
}

/// A copy is placed when none of the test-folder variables is set and it does not run from a build
/// folder: no folder on its path is named `target`. Only a placed copy touches the registry.
pub fn is_placed(exe: &Path, env_overridden: bool) -> bool {
    let in_build_folder = exe
        .parent()
        .is_some_and(|dir| dir.components().any(|c| c.as_os_str().eq_ignore_ascii_case("target")));
    !env_overridden && !in_build_folder
}

/// What the tray and the window show. `available` is false for a copy that is not placed: it has no
/// switch and no notice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StartupView {
    pub available: bool,
    pub on: bool,
    pub notice: bool,
}

pub const UNAVAILABLE: StartupView = StartupView { available: false, on: false, notice: false };

/// Runs once at start. A registry or `state.db` that fails is logged and the app goes on; the
/// next start tries again.
pub fn apply_at_start(startup: &dyn Startup, state: &mut StateDb, exe: &Path, env_overridden: bool) -> StartupView {
    apply_logged(startup, state, exe, env_overridden, &mut |m| applog::warn(m))
}

fn apply_logged(
    startup: &dyn Startup,
    state: &mut StateDb,
    exe: &Path,
    env_overridden: bool,
    warn: &mut dyn FnMut(&str),
) -> StartupView {
    if !is_placed(exe, env_overridden) {
        return UNAVAILABLE;
    }
    let Some((registered, disabled)) = read(startup, warn) else {
        return StartupView { available: true, on: false, notice: false };
    };
    let facts = Facts { offered: flag(state, OFFERED, warn), registered, disabled, exe: exe.to_string_lossy().into_owned() };
    let on = match decide(&facts) {
        // Its own path (`decide` repairs any other), unless Task Manager turned it off.
        Action::Nothing => facts.registered.is_some() && !disabled,
        Action::TurnOnFirstTime | Action::RepairPath => match startup.register(&facts.exe) {
            Ok(()) => true,
            Err(e) => {
                warn(&format!("start with Windows: the switch cannot be written ({})", describe(&e)));
                false
            }
        },
    };
    // Found (on, or turned off in Task Manager), or turned on now: either way the offer has been
    // made. A failed write leaves it unmade, so the next start tries again.
    if (on || facts.registered.is_some()) && !facts.offered {
        save_flag(state, OFFERED, warn);
    }
    StartupView { available: true, on, notice: on && !flag(state, NOTICE_DISMISSED, warn) }
}

/// The tray switch and the notice's `Turn off`. A choice of the player's also counts as the offer.
pub fn set(
    startup: &dyn Startup,
    state: &mut StateDb,
    exe: &Path,
    env_overridden: bool,
    on: bool,
    warn: &mut dyn FnMut(&str),
) -> StartupView {
    if !is_placed(exe, env_overridden) {
        return UNAVAILABLE;
    }
    let written = if on { startup.register(&exe.to_string_lossy()) } else { startup.unregister() };
    match written {
        Ok(()) => save_flag(state, OFFERED, warn),
        Err(e) => warn(&format!("start with Windows: the switch cannot be written ({})", describe(&e))),
    }
    view(startup, state, exe, env_overridden, warn)
}

pub fn dismiss_notice(
    startup: &dyn Startup,
    state: &mut StateDb,
    exe: &Path,
    env_overridden: bool,
    warn: &mut dyn FnMut(&str),
) -> StartupView {
    if !is_placed(exe, env_overridden) {
        return UNAVAILABLE;
    }
    save_flag(state, NOTICE_DISMISSED, warn);
    view(startup, state, exe, env_overridden, warn)
}

pub fn view(
    startup: &dyn Startup,
    state: &StateDb,
    exe: &Path,
    env_overridden: bool,
    warn: &mut dyn FnMut(&str),
) -> StartupView {
    if !is_placed(exe, env_overridden) {
        return UNAVAILABLE;
    }
    let on = read(startup, warn).is_some_and(|(registered, disabled)| {
        !disabled && registered.is_some_and(|value| is_this_exe(&value, &exe.to_string_lossy()))
    });
    StartupView { available: true, on, notice: on && !flag(state, NOTICE_DISMISSED, warn) }
}

/// The Win32 error inside an HRESULT of the Win32 facility (7), which `io::Error` understands.
fn win32_of(hresult: i32) -> Option<i32> {
    (hresult as u32 & 0xFFFF_0000 == 0x8007_0000).then_some(hresult & 0xFFFF)
}

/// An error for the log: its code in hex and the system's text for it. No path is ever in it.
fn describe(e: &io::Error) -> String {
    match e.raw_os_error() {
        Some(code) => format!("code {code:#x}: {e}"),
        None => e.to_string(),
    }
}

/// A registry error as an `io::Error` that keeps its code.
fn registry_error(hresult: i32, message: String) -> io::Error {
    match win32_of(hresult) {
        Some(code) => io::Error::from_raw_os_error(code),
        None => io::Error::other(format!("HRESULT {:#010x}: {message}", hresult as u32)),
    }
}

/// The `Run` value and Task Manager's "Disable". `None`, after one warning, when either cannot be read.
fn read(startup: &dyn Startup, warn: &mut dyn FnMut(&str)) -> Option<(Option<String>, bool)> {
    match startup.registered_path().and_then(|registered| Ok((registered, startup.disabled_by_user()?))) {
        Ok(found) => Some(found),
        Err(e) => {
            warn(&format!("start with Windows: the switch cannot be read ({})", describe(&e)));
            None
        }
    }
}

/// A setting that is either set or not. One that cannot be read counts as set: no offer is
/// repeated and no notice shown on a guess.
fn flag(state: &StateDb, key: &str, warn: &mut dyn FnMut(&str)) -> bool {
    match state.setting(key) {
        Ok(value) => value.is_some(),
        Err(_) => {
            warn(&format!("start with Windows: {key} cannot be read"));
            true
        }
    }
}

fn save_flag(state: &mut StateDb, key: &str, warn: &mut dyn FnMut(&str)) {
    if state.set_setting(key, "1").is_err() {
        warn(&format!("start with Windows: {key} cannot be saved"));
    }
}

/// The real `Run` value, per user only (`HKCU`): no admin rights, and it shows in Task Manager's
/// Startup tab. Task Manager keeps its "Disable" for it under `StartupApproved\Run`, same name.
pub struct RunKey;

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";

/// The HRESULT for "file not found": no key or no value.
const NOT_FOUND: i32 = 0x8007_0002_u32 as i32;

/// Deletes the app's value under `path` in `HKCU`. A missing key or value counts as deleted.
fn remove_value(path: &str) -> io::Result<()> {
    match windows_registry::CURRENT_USER.options().write().open(path).and_then(|key| key.remove_value(APP_NAME)) {
        Ok(()) => Ok(()),
        Err(e) if e.code().0 == NOT_FOUND => Ok(()),
        Err(e) => Err(registry_error(e.code().0, e.message())),
    }
}

impl Startup for RunKey {
    fn registered_path(&self) -> io::Result<Option<String>> {
        match windows_registry::CURRENT_USER.open(RUN).and_then(|key| key.get_string(APP_NAME)) {
            Ok(value) => Ok(Some(value)),
            Err(e) if e.code().0 == NOT_FOUND => Ok(None),
            Err(e) => Err(registry_error(e.code().0, e.message())),
        }
    }

    fn disabled_by_user(&self) -> io::Result<bool> {
        match windows_registry::CURRENT_USER.open(APPROVED).and_then(|key| key.get_value(APP_NAME)) {
            Ok(data) => Ok(!approved_enabled(Some(&data))),
            Err(e) if e.code().0 == NOT_FOUND => Ok(!approved_enabled(None)),
            Err(e) => Err(registry_error(e.code().0, e.message())),
        }
    }

    fn register(&self, exe: &str) -> io::Result<()> {
        windows_registry::CURRENT_USER
            .create(RUN)
            .and_then(|key| key.set_string(APP_NAME, command_line(exe)))
            .map_err(|e| registry_error(e.code().0, e.message()))?;
        remove_value(APPROVED)
    }

    fn unregister(&self) -> io::Result<()> {
        remove_value(RUN)?;
        remove_value(APPROVED)
    }
}

#[cfg(test)]
pub use fake::{Call, FakeStartup};

#[cfg(test)]
mod fake {
    use std::cell::{Cell, RefCell};
    use std::io;

    use super::Startup;

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum Call {
        Read,
        ReadDisabled,
        Register(String),
        Unregister,
    }

    /// A registry in memory. Records every call; with `fail` set, every call fails.
    #[derive(Default)]
    pub struct FakeStartup {
        pub value: RefCell<Option<String>>,
        /// Task Manager's "Disable".
        pub disabled: Cell<bool>,
        pub fail: Cell<bool>,
        /// Only writing the value fails.
        pub fail_register: Cell<bool>,
        pub calls: RefCell<Vec<Call>>,
    }

    impl FakeStartup {
        fn check(&self, call: Call) -> io::Result<()> {
            self.calls.borrow_mut().push(call);
            if self.fail.get() {
                return Err(io::Error::new(io::ErrorKind::PermissionDenied, "denied"));
            }
            Ok(())
        }
    }

    impl Startup for FakeStartup {
        fn registered_path(&self) -> io::Result<Option<String>> {
            self.check(Call::Read)?;
            Ok(self.value.borrow().clone())
        }

        fn disabled_by_user(&self) -> io::Result<bool> {
            self.check(Call::ReadDisabled)?;
            Ok(self.disabled.get())
        }

        fn register(&self, exe: &str) -> io::Result<()> {
            self.check(Call::Register(exe.to_string()))?;
            if self.fail_register.get() {
                return Err(io::Error::new(io::ErrorKind::PermissionDenied, "denied"));
            }
            *self.value.borrow_mut() = Some(super::command_line(exe));
            self.disabled.set(false);
            Ok(())
        }

        fn unregister(&self) -> io::Result<()> {
            self.check(Call::Unregister)?;
            *self.value.borrow_mut() = None;
            self.disabled.set(false);
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXE: &str = r"C:\Users\x\AppData\Local\Programs\JournalKO\journalko.exe";
    /// Another copy's path, with spaces: a value pointing at it is repaired to `EXE`.
    const OLD: &str = r"C:\Users\x\AppData\Local\Programs\Journal for 2XKO\journal2xko.exe";

    fn facts(offered: bool, registered: Option<&str>) -> Facts {
        Facts { offered, registered: registered.map(str::to_string), disabled: false, exe: EXE.to_string() }
    }

    #[test]
    fn a_disable_from_task_manager_is_never_undone_at_start() {
        let own = command_line(EXE);
        for offered in [false, true] {
            for registered in [None, Some(own.as_str()), Some(OLD)] {
                let f = Facts { disabled: true, ..facts(offered, registered) };
                assert_eq!(decide(&f), Action::Nothing, "{offered} {registered:?}");
            }
        }
    }

    #[test]
    fn task_managers_mark_reads_by_its_first_byte() {
        assert!(approved_enabled(None));
        assert!(approved_enabled(Some(&[])));
        assert!(approved_enabled(Some(&[0x02, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0])));
        assert!(approved_enabled(Some(&[0x06, 0, 0, 0])));
        assert!(!approved_enabled(Some(&[0x03, 0, 0, 0, 0x1c, 0x8a, 0, 0, 0, 0, 0, 0])));
        assert!(!approved_enabled(Some(&[0x07])));
    }

    #[test]
    fn registry_errors_keep_their_code() {
        // Access denied as an HRESULT is the Win32 code 5; other facilities stay whole.
        assert_eq!(win32_of(0x8007_0005_u32 as i32), Some(5));
        assert_eq!(win32_of(0x8000_4005_u32 as i32), None);
        let denied = describe(&io::Error::from_raw_os_error(5));
        assert!(denied.starts_with("code 0x5: "), "{denied}");
        assert_eq!(describe(&io::Error::other("HRESULT 0x80004005")), "HRESULT 0x80004005");
    }

    #[test]
    fn the_first_placed_run_turns_it_on() {
        assert_eq!(decide(&facts(false, None)), Action::TurnOnFirstTime);
    }

    #[test]
    fn an_offer_already_made_is_never_repeated() {
        assert_eq!(decide(&facts(true, None)), Action::Nothing);
    }

    #[test]
    fn a_stale_path_is_repaired_only_when_on() {
        assert_eq!(decide(&facts(true, Some(OLD))), Action::RepairPath);
        assert_eq!(decide(&facts(true, Some(&format!("\"{OLD}\" --tray")))), Action::RepairPath);
        // Its own path, written the ways the value can hold it.
        let lower = EXE.to_lowercase();
        for own in [EXE.to_string(), format!("\"{EXE}\" --tray"), format!("\"{lower}\""), format!("{EXE} --tray")] {
            assert_eq!(decide(&facts(true, Some(&own))), Action::Nothing, "{own}");
        }
        // Someone turned it on for another copy before this one ever ran: that counts as offered.
        assert_eq!(decide(&facts(false, Some(OLD))), Action::RepairPath);
    }

    #[test]
    fn the_command_line_quotes_the_path_once() {
        assert_eq!(command_line(EXE), format!("\"{EXE}\" --tray"));
        assert_eq!(command_line(&format!("\"{EXE}\"")), format!("\"{EXE}\" --tray"));
        assert_eq!(command_line(r"C:\Tools\journalko.exe"), r#""C:\Tools\journalko.exe" --tray"#);
        // What it writes is recognised as its own path, and so is the unquoted form.
        assert!(is_this_exe(&command_line(EXE), EXE));
        assert!(is_this_exe(&format!("{EXE} --tray"), EXE));
        assert!(!is_this_exe(&command_line(OLD), EXE));
    }

    #[test]
    fn placed_means_no_override_and_no_target_folder() {
        assert!(!is_placed(Path::new(r"C:\Development\2xko-journal\target\release\journalko.exe"), false));
        assert!(!is_placed(Path::new(r"C:\Development\2xko-journal\Target\debug\journalko.exe"), false));
        assert!(is_placed(Path::new(EXE), false));
        assert!(!is_placed(Path::new(EXE), true));
        assert!(is_placed(Path::new(r"C:\Development\targets\journalko.exe"), false));
        assert!(is_placed(Path::new(r"C:\Tools\target.exe"), false));
    }

    #[test]
    fn the_fake_records_calls_and_fails_on_demand() {
        let fake = FakeStartup::default();
        fake.register(EXE).unwrap();
        assert_eq!(fake.registered_path().unwrap(), Some(format!("\"{EXE}\" --tray")));
        fake.fail.set(true);
        assert!(fake.unregister().is_err());
        assert_eq!(*fake.calls.borrow(), [Call::Register(EXE.into()), Call::Read, Call::Unregister]);
    }

    /// A `state.db` in a temp folder that can be closed and opened again, as a restart does.
    struct Rig {
        dir: tempfile::TempDir,
        startup: FakeStartup,
        warnings: Vec<String>,
    }

    impl Rig {
        fn new() -> Rig {
            Rig { dir: tempfile::tempdir().unwrap(), startup: FakeStartup::default(), warnings: Vec::new() }
        }

        fn state(&self) -> StateDb {
            StateDb::open(&self.dir.path().join("state.db")).unwrap()
        }

        fn start(&mut self, exe: &str, overridden: bool) -> StartupView {
            let mut state = self.state();
            let warnings = &mut self.warnings;
            apply_logged(&self.startup, &mut state, Path::new(exe), overridden, &mut |m| warnings.push(m.to_string()))
        }

        fn set(&mut self, on: bool) -> StartupView {
            let mut state = self.state();
            let warnings = &mut self.warnings;
            set(&self.startup, &mut state, Path::new(EXE), false, on, &mut |m| warnings.push(m.to_string()))
        }

        fn dismiss(&mut self) -> StartupView {
            let mut state = self.state();
            let warnings = &mut self.warnings;
            dismiss_notice(&self.startup, &mut state, Path::new(EXE), false, &mut |m| warnings.push(m.to_string()))
        }

        fn registers(&self) -> usize {
            self.startup.calls.borrow().iter().filter(|c| matches!(c, Call::Register(_))).count()
        }
    }

    fn shown(on: bool, notice: bool) -> StartupView {
        StartupView { available: true, on, notice }
    }

    #[test]
    fn the_first_run_registers_and_shows_the_notice() {
        let mut rig = Rig::new();
        assert_eq!(rig.start(EXE, false), shown(true, true));
        assert_eq!(*rig.startup.calls.borrow(), [Call::Read, Call::ReadDisabled, Call::Register(EXE.into())]);
        assert_eq!(rig.state().setting(OFFERED).unwrap().as_deref(), Some("1"));
        assert_eq!(rig.start(EXE, false), shown(true, true));
        assert_eq!(rig.registers(), 1);
        assert!(rig.warnings.is_empty());
    }

    #[test]
    fn a_dismissed_notice_stays_dismissed() {
        let mut rig = Rig::new();
        rig.start(EXE, false);
        assert_eq!(rig.dismiss(), shown(true, false));
        assert_eq!(rig.start(EXE, false), shown(true, false));
        // Turning it off and on again from the tray does not bring the notice back.
        rig.set(false);
        assert_eq!(rig.set(true), shown(true, false));
    }

    #[test]
    fn turning_it_off_unregisters_and_survives_a_restart() {
        let mut rig = Rig::new();
        rig.start(EXE, false);
        assert_eq!(rig.set(false), shown(false, false));
        assert!(rig.startup.calls.borrow().contains(&Call::Unregister));
        assert_eq!(rig.start(EXE, false), shown(false, false));
        assert_eq!(rig.registers(), 1);
        // A new exe copied over the old one: still off.
        assert_eq!(rig.start(EXE, false), shown(false, false));
        assert_eq!(rig.registers(), 1);
    }

    #[test]
    fn a_value_found_disabled_counts_as_the_offer() {
        let mut rig = Rig::new();
        *rig.startup.value.borrow_mut() = Some(command_line(EXE));
        rig.startup.disabled.set(true);
        assert_eq!(rig.start(EXE, false), shown(false, false));
        assert_eq!(rig.state().setting(OFFERED).unwrap().as_deref(), Some("1"));
        assert_eq!(rig.registers(), 0);
    }

    #[test]
    fn a_choice_made_before_the_offer_went_through_counts_as_the_offer() {
        let mut rig = Rig::new();
        rig.startup.fail_register.set(true);
        rig.start(EXE, false);
        rig.startup.fail_register.set(false);
        assert_eq!(rig.set(false), shown(false, false));
        assert_eq!(rig.start(EXE, false), shown(false, false), "the player's off is kept");
    }

    #[test]
    fn a_stale_path_is_rewritten_at_start() {
        let mut rig = Rig::new();
        rig.start(EXE, false);
        rig.dismiss();
        *rig.startup.value.borrow_mut() = Some(format!("{OLD} --tray"));
        assert_eq!(rig.start(EXE, false), shown(true, false));
        assert_eq!(rig.startup.calls.borrow().last(), Some(&Call::Register(EXE.into())));
    }

    #[test]
    fn a_failing_registry_does_not_stop_the_start() {
        let mut rig = Rig::new();
        rig.startup.fail.set(true);
        assert_eq!(rig.start(EXE, false), shown(false, false));
        assert_eq!(rig.warnings.len(), 1, "{:?}", rig.warnings);
        assert_eq!(rig.state().setting(OFFERED).unwrap(), None);
        rig.startup.fail.set(false);
        assert_eq!(rig.start(EXE, false), shown(true, true));
        // Reads work but writes fail: still one warning, still not offered, and the next start tries again.
        let mut rig = Rig::new();
        rig.startup.fail_register.set(true);
        assert_eq!(rig.start(EXE, false), shown(false, false));
        assert_eq!(rig.warnings.len(), 1, "{:?}", rig.warnings);
        assert_eq!(rig.state().setting(OFFERED).unwrap(), None);
        rig.startup.fail_register.set(false);
        assert_eq!(rig.start(EXE, false), shown(true, true));
    }

    #[test]
    fn a_disable_from_task_manager_reads_as_off_until_the_switch_is_used() {
        let mut rig = Rig::new();
        rig.start(EXE, false);
        rig.startup.disabled.set(true);
        assert_eq!(rig.start(EXE, false), shown(false, false));
        assert_eq!(rig.start(EXE, false), shown(false, false));
        assert_eq!(rig.registers(), 1);
        // A stale path under a disable stays as it is, too.
        *rig.startup.value.borrow_mut() = Some(command_line(OLD));
        assert_eq!(rig.start(EXE, false), shown(false, false));
        assert_eq!(rig.registers(), 1);
        // The player turns it on from the tray or the window: the disable is cleared.
        assert_eq!(rig.set(true), shown(true, true));
        assert!(!rig.startup.disabled.get());
    }

    #[test]
    fn a_disabled_switch_reads_as_off_in_every_answer() {
        let mut rig = Rig::new();
        rig.start(EXE, false);
        rig.startup.disabled.set(true);
        assert_eq!(rig.dismiss(), shown(false, false));
        let state = rig.state();
        assert_eq!(view(&rig.startup, &state, Path::new(EXE), false, &mut |_| {}), shown(false, false));
    }

    #[test]
    fn turning_it_off_also_clears_a_disable() {
        let mut rig = Rig::new();
        rig.start(EXE, false);
        rig.startup.disabled.set(true);
        assert_eq!(rig.set(false), shown(false, false));
        assert!(!rig.startup.disabled.get());
        assert_eq!(*rig.startup.value.borrow(), None);
    }

    #[test]
    fn a_copy_that_is_not_placed_makes_no_call() {
        let build = r"C:\Development\2xko-journal\target\release\journalko.exe";
        for (exe, overridden) in [(build, false), (EXE, true)] {
            let mut rig = Rig::new();
            assert_eq!(rig.start(exe, overridden), UNAVAILABLE);
            let mut state = rig.state();
            let mut ignore = |_: &str| {};
            let exe = Path::new(exe);
            assert_eq!(set(&rig.startup, &mut state, exe, overridden, true, &mut ignore), UNAVAILABLE);
            assert_eq!(dismiss_notice(&rig.startup, &mut state, exe, overridden, &mut ignore), UNAVAILABLE);
            assert_eq!(view(&rig.startup, &state, exe, overridden, &mut ignore), UNAVAILABLE);
            assert!(rig.startup.calls.borrow().is_empty());
            assert_eq!(state.setting(OFFERED).unwrap(), None);
            assert_eq!(state.setting(NOTICE_DISMISSED).unwrap(), None);
        }
    }

    #[test]
    fn the_view_reaches_the_ui_in_camel_case() {
        let json = serde_json::to_string(&shown(true, false)).unwrap();
        assert_eq!(json, r#"{"available":true,"on":true,"notice":false}"#);
    }
}
