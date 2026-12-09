//! Where the audio visualizers compiled into the catalog (`catalog.rs`,
//! `VISUALIZERS`) are read from.
//!
//! In the repository they live in `widgets/visualizers/` and the crate sees
//! them through the symlink `catalog/visualizers` (which is also how the
//! published package holds them: as files of its own). A checkout that
//! cannot make symlinks (Windows without Developer Mode, or with
//! `core.symlinks false`) writes the link as a plain file holding its
//! target. That checkout still builds: the visualizers are then read from
//! `../../widgets/visualizers/`, where the link points. When neither is
//! there, the build stops with what to do, not with a file-not-found from
//! an `include_str!`.
//!
//! The directory reaches `catalog.rs` as the environment variable
//! `PSANIM_VISUALIZERS_DIR`.

use std::path::{Path, PathBuf};

/// A file every visualizer directory has, to tell a directory of them from
/// a plain file standing in for the link.
const MARK: &str = "bars.ps";

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=catalog/visualizers");
    let here = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let through_link = here.join("catalog/visualizers");
    let in_repo = here.join("../../widgets/visualizers");
    // Only a directory that is there: a path that is missing counts as
    // changed on every build, and would rebuild the crate each time.
    if in_repo.exists() {
        println!("cargo:rerun-if-changed={}", in_repo.display());
    }
    let dir = if through_link.join(MARK).is_file() {
        through_link
    } else if in_repo.join(MARK).is_file() {
        in_repo
    } else {
        fail(&here, &through_link)
    };
    println!("cargo:rustc-env=PSANIM_VISUALIZERS_DIR={}", dir.display());
}

fn fail(here: &Path, through_link: &Path) -> ! {
    let what = if through_link.is_file() {
        "a plain file, not a symbolic link"
    } else if through_link.exists() {
        "a directory without the visualizers in it"
    } else {
        "missing"
    };
    panic!(
        "\n\npsanim: the audio visualizers were not found.\n\
         \x20 {} is {what},\n\
         \x20 and {} is not there either.\n\
         \x20 The first is a symbolic link to widgets/visualizers/ in the repository.\n\
         \x20 If this checkout cannot make symlinks (Windows without Developer Mode, or\n\
         \x20 core.symlinks false), build from the whole repository checkout, or turn them on\n\
         \x20 (git config core.symlinks true, then check the files out again).\n\n",
        through_link.display(),
        here.join("../../widgets/visualizers").display(),
    );
}
