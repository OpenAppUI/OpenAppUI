//! svc-11: platform-injected launch classification and both native entry points.
use openapp_geo::Platform;
use openapp_platform::launch_routes::scan_launch_args_for_platform;
use std::path::PathBuf;

#[test]
fn windows_drive_and_unc_paths_cannot_become_links() {
    let (links, documents) = scan_launch_args_for_platform(
        Platform::Windows,
        [
            "app",
            r"C:\document 空.txt",
            r"\\server\share\file.txt",
            "C:missing-relative.txt",
            "myapp://allowed",
            "other://delivered",
        ],
    );
    assert_eq!(
        links,
        [
            url::Url::parse("myapp://allowed").unwrap(),
            url::Url::parse("other://delivered").unwrap()
        ],
        "every URL is delivered; drive and UNC paths never become links"
    );
    assert_eq!(
        documents,
        [
            PathBuf::from(r"C:\document 空.txt"),
            PathBuf::from(r"\\server\share\file.txt")
        ]
    );
    let (links, _) =
        scan_launch_args_for_platform(Platform::Linux, ["app", "c:missing-relative.txt"]);
    assert_eq!(links, [url::Url::parse("c:missing-relative.txt").unwrap()]);
}

#[test]
fn startup_argv_is_scanned_in_both_event_loop_entry_points() {
    let source = include_str!("../../src/app.rs");
    for name in ["pub fn run_app<A: App>", "pub fn run_app_pumped<A: App>"] {
        let body = &source[source.find(name).unwrap()..];
        let before_loop = &body[..body.find("let mut event_loop").unwrap()];
        assert!(
            before_loop.contains("crate::launch_routes::push_launch_args(std::env::args_os())"),
            "{name} loses cold-launch argv"
        );
    }
}

#[test]
fn forwarded_files_use_secondary_cwd_without_rewriting_flags_or_urls() {
    let current = std::env::current_dir().unwrap();
    let file = tempfile::Builder::new()
        .prefix("openapp-launch 空-")
        .suffix(".txt")
        .tempfile_in(&current)
        .unwrap();
    let flag_file = tempfile::Builder::new()
        .prefix("-openapp-launch-")
        .suffix(".txt")
        .tempfile_in(&current)
        .unwrap();
    let relative = file
        .path()
        .file_name()
        .unwrap()
        .to_str()
        .unwrap()
        .to_owned();
    let flag = flag_file
        .path()
        .file_name()
        .unwrap()
        .to_str()
        .unwrap()
        .to_owned();
    let args = vec![
        "app".into(),
        flag.clone(),
        relative,
        "myapp://host/path".into(),
        "--".into(),
        flag.clone(),
    ];
    let result = openapp_platform::launch_routes::normalize_launch_args(Platform::current(), &args);
    assert!(result.is_ok());
    let normalized = result.unwrap();
    assert_eq!(
        normalized,
        vec![
            "app".to_owned(),
            flag,
            file.path().to_str().unwrap().to_owned(),
            "myapp://host/path".into(),
            "--".into(),
            flag_file.path().to_str().unwrap().to_owned()
        ]
    );
    let (links, documents) = openapp_platform::launch_routes::scan_launch_args(&normalized);
    assert_eq!(links, [url::Url::parse("myapp://host/path").unwrap()]);
    assert_eq!(
        documents,
        [file.path().to_owned(), flag_file.path().to_owned()]
    );
}

#[cfg(windows)]
#[test]
fn existing_drive_relative_file_is_a_document_never_a_link() {
    let current = std::env::current_dir().unwrap();
    let drive = match current.components().next().unwrap() {
        std::path::Component::Prefix(prefix) => match prefix.kind() {
            std::path::Prefix::Disk(drive) | std::path::Prefix::VerbatimDisk(drive) => {
                drive as char
            }
            _ => panic!("this native drive-cwd witness needs a drive-based workspace"),
        },
        _ => panic!("Windows cwd must carry its native prefix"),
    };
    let file = tempfile::Builder::new()
        .prefix("openapp-drive 空-")
        .tempfile_in(&current)
        .unwrap();
    let arg = format!(
        "{drive}:{}",
        file.path().file_name().unwrap().to_str().unwrap()
    );
    let args = ["app".to_owned(), arg];
    let (links, documents) = scan_launch_args_for_platform(Platform::Windows, &args);
    assert!(links.is_empty());
    assert_eq!(documents, [file.path().to_owned()]);
    let forwarded =
        openapp_platform::launch_routes::normalize_launch_args(Platform::Windows, &args).unwrap();
    assert_eq!(forwarded[1], file.path().to_str().unwrap());
}
