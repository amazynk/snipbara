//! AppKit only works on the main thread, and cargo runs tests on other ones.
//! Such a test starts this program again, which runs it before anything else.
//! Nothing in it comes on the screen.
use objc2::MainThreadMarker;
use objc2_app_kit::NSApplication;
use std::{env, process};

type Test = fn(MainThreadMarker);

const TEST: &str = "SNIPBARA_TEST_ON_MAIN";

pub fn on_main(test: Test) {
    // A program starts at another address every time, but the distance
    // between two of its functions stays.
    let far = (test as *const ()).addr().wrapping_sub(here());
    let me = env::current_exe().unwrap();
    let run = process::Command::new(me)
        .env(TEST, far.to_string())
        .output();
    let run = run.unwrap();
    assert!(
        run.status.success(),
        "{}\n{}",
        run.status,
        String::from_utf8_lossy(&run.stderr)
    );
}

fn here() -> usize {
    (on_main as *const ()).addr()
}

// SAFETY: dyld calls what is in this section once, on the main thread and
// with every library ready.
#[used]
#[unsafe(link_section = "__DATA,__mod_init_func")]
static START: extern "C" fn() = start;

extern "C" fn start() {
    let far = env::var(TEST).ok().and_then(|far| far.parse().ok());
    let Some(far) = far else { return };
    let test = std::ptr::with_exposed_provenance::<()>(here().wrapping_add(far));
    // SAFETY: `on_main` measured this distance to a function of this type.
    let test: Test = unsafe { std::mem::transmute(test) };
    let passed = std::panic::catch_unwind(|| {
        let mtm = MainThreadMarker::new().unwrap();
        NSApplication::sharedApplication(mtm);
        test(mtm);
    });
    process::exit(i32::from(passed.is_err()));
}
